use super::{RecordingSignals, StorageOperations, StorageReply, StorageRequest as R};
use patina_activity_model::backup::{oversized_snapshot_bytes, MAX_DATABASE_BYTES};
use patina_activity_model::backup_schedule::{
    ScheduledBackupCadence, ScheduledBackupConfigInput, ScheduledBackupTargetInput,
};
use sqlx::Executor;
use std::fs::{self, File};
use std::path::Path;

type Error = Box<dyn std::error::Error>;

async fn profile(dir: &Path) -> Result<StorageOperations, Error> {
    fs::create_dir(dir)?;
    let db = dir.join("patina.db");
    let pool = crate::data::sqlite_pool::open_single_connection_sqlite_pool(&db, true).await?;
    crate::data::sqlite_pool::prepare_pool_schema(&pool, &db).await?;
    Ok(StorageOperations::new(
        dir,
        &db,
        pool,
        RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    ))
}

fn compact_size(path: &Path) -> Result<u64, Error> {
    let mut zip = zip::ZipArchive::new(File::open(path)?)?;
    let size = zip.by_name("database/patina.db")?.size();
    Ok(size)
}

async fn preview(storage: &StorageOperations, path: &Path) -> Result<String, Error> {
    let StorageReply::Restore(result) = storage
        .request(R::PreviewRestore(path.to_string_lossy().into()))
        .await?
    else {
        panic!("expected a restore preview")
    };
    assert!(result.preview.restore_supported);
    Ok(result.preview.hash)
}

#[tokio::test]
#[ignore = "writes and restores a full-size SQLite backup"]
async fn large_snapshot_manual_scheduled_restore_and_capacity_failure() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let source = profile(&dir.path().join("source")).await?;
    source.pool.execute("INSERT INTO sessions(id,app_name,exe_name,start_time,end_time,duration) VALUES(1,'Source','source.exe',1000,2000,1000);
        INSERT INTO session_title_samples(session_id,title,start_time,end_time) VALUES(1,'Page',1000,2000);
        INSERT INTO settings(key,value) VALUES('capacity_fixture','saved');
        INSERT INTO web_activity_segments(id,browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,start_time,end_time,duration,created_at,updated_at) VALUES(1,'client','chromium','chrome.exe','example.com','example.com',1000,2000,1000,1000,2000);
        INSERT INTO web_activity_native_sessions(segment_id,session_id) VALUES(1,1);
        WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<512)
        INSERT INTO icon_cache(exe_name,icon_base64,last_updated) SELECT 'large-'||i||'.exe',hex(zeroblob(524288)),1 FROM n").await?;
    let archive = dir.path().join("manual.zip");
    source.request(R::Backup(archive.clone())).await?;
    let bytes = compact_size(&archive)?;
    assert!((512 * 1024 * 1024 + 1..=MAX_DATABASE_BYTES).contains(&bytes));
    eprintln!(
        "manual compact={bytes} archive={}",
        fs::metadata(&archive)?.len()
    );

    let scheduled = dir.path().join("scheduled");
    source
        .request(R::SaveBackupSchedule(ScheduledBackupConfigInput {
            enabled: true,
            cadence: ScheduledBackupCadence::Daily,
            weekday: None,
            local_time_minutes: 0,
            target: ScheduledBackupTargetInput::Local {
                target_dir: scheduled.to_string_lossy().into(),
            },
        }))
        .await?;
    source
        .pool
        .execute("UPDATE scheduled_backup_config SET schedule_anchor_at_ms=0")
        .await?;
    assert!(crate::data::scheduled_backup::tick(&source.storage.jobs).await?);
    let path: String = sqlx::query_scalar(
        "SELECT target_path FROM scheduled_backup_runs WHERE status='succeeded'",
    )
    .fetch_one(&source.pool)
    .await?;
    assert!(compact_size(Path::new(&path))? > 512 * 1024 * 1024);

    for replace in [false, true] {
        let target = profile(&dir.path().join(if replace { "replace" } else { "merge" })).await?;
        target.pool.execute("INSERT INTO sessions(id,app_name,exe_name,start_time,end_time,duration) VALUES(1,'Target','target.exe',10,20,10)").await?;
        let hash = preview(&target, &archive).await?;
        let request = || R::Restore {
            hash: hash.clone(),
            replace,
        };
        if !replace {
            // SQLite clamps a requested lower limit to the current database page count.
            target.pool.execute("PRAGMA max_page_count=1").await?;
            let error = target
                .request(request())
                .await
                .err()
                .expect("database growth must fail");
            assert!(error.to_string().contains("full"), "{error}");
            let original: String = sqlx::query_scalar("SELECT exe_name FROM sessions")
                .fetch_one(&target.pool)
                .await?;
            assert_eq!(original, "target.exe");
            assert_eq!(
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM icon_cache")
                    .fetch_one(&target.pool)
                    .await?,
                0
            );
            target
                .pool
                .execute("PRAGMA max_page_count=1073741823")
                .await?;
        }
        target.request(request()).await?;
        let summary: (i64,String,i64,String,i64) = sqlx::query_as(
            "SELECT s.duration, t.title, t.end_time-t.start_time, w.normalized_domain, w.duration FROM sessions s
            JOIN session_title_samples t ON t.session_id=s.id JOIN web_activity_native_sessions l ON l.session_id=s.id
            JOIN web_activity_segments w ON w.id=l.segment_id WHERE s.exe_name='source.exe'"
        ).fetch_one(&target.pool).await?;
        assert_eq!(
            summary,
            (1000, "Page".into(), 1000, "example.com".into(), 1000)
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT value FROM settings WHERE key='capacity_fixture'"
            )
            .fetch_one(&target.pool)
            .await?,
            "saved"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT SUM(length(icon_base64)) FROM icon_cache")
                .fetch_one(&target.pool)
                .await?,
            512 * 1024 * 1024
        );
        let originals: i64 =
            sqlx::query_scalar("SELECT count(*) FROM sessions WHERE exe_name='target.exe'")
                .fetch_one(&target.pool)
                .await?;
        assert_eq!(originals, i64::from(!replace));
        target.pool.close().await;
    }
    let original = fs::read(&archive)?;
    source.pool.execute("INSERT INTO icon_cache(exe_name,icon_base64,last_updated) SELECT 'copy-'||exe_name,icon_base64,1 FROM icon_cache").await?;
    let error = source
        .request(R::Backup(archive.clone()))
        .await
        .err()
        .expect("oversized snapshot");
    let actual = oversized_snapshot_bytes(&error.to_string()).expect("actual compact size");
    assert!(actual > MAX_DATABASE_BYTES);
    assert_eq!(fs::read(&archive)?, original);
    let rejected = dir.path().join("scheduled-too-large");
    source
        .request(R::SaveBackupSchedule(ScheduledBackupConfigInput {
            enabled: true,
            cadence: ScheduledBackupCadence::Daily,
            weekday: None,
            local_time_minutes: 0,
            target: ScheduledBackupTargetInput::Local {
                target_dir: rejected.to_string_lossy().into(),
            },
        }))
        .await?;
    source
        .pool
        .execute("UPDATE scheduled_backup_config SET schedule_anchor_at_ms=0")
        .await?;
    assert!(crate::data::scheduled_backup::tick(&source.storage.jobs).await?);
    let (code, message): (String, String) = sqlx::query_as(
        "SELECT error_code,error_message FROM scheduled_backup_runs WHERE status='failed'",
    )
    .fetch_one(&source.pool)
    .await?;
    assert_eq!(code, "backup_too_large");
    assert!(oversized_snapshot_bytes(&message).is_some_and(|n| n > MAX_DATABASE_BYTES));
    assert_eq!(fs::read_dir(&rejected)?.count(), 0);
    source
        .pool
        .execute("DELETE FROM icon_cache; PRAGMA wal_checkpoint(TRUNCATE)")
        .await?;
    let physical = fs::metadata(&source.storage.database)?.len();
    assert!(physical > MAX_DATABASE_BYTES);
    source.request(R::Backup(archive.clone())).await?;
    let compact = compact_size(&archive)?;
    assert!(compact < 512 * 1024 * 1024);
    eprintln!(
        "over-limit compact={actual} deleted physical={physical} reclaimed compact={compact}"
    );
    source.pool.close().await;
    Ok(())
}

use super::{RecordingSignals, StorageOperations, StorageReply, StorageRequest as R};
use crate::data::{repositories::scheduled_backup as backups, scheduled_backup, scheduled_export};
use crate::domain::backup_schedule::{
    ScheduledBackupCadence, ScheduledBackupConfigInput, ScheduledBackupTarget,
    ScheduledBackupTargetInput,
};
use crate::domain::export_schedule::{
    ScheduledExportCadence, ScheduledExportConfigInput, ScheduledExportFormat,
};
use sqlx::Executor;
use std::path::Path;

type Error = Box<dyn std::error::Error>;

async fn open(root: &Path) -> Result<StorageOperations, Error> {
    let path = root.join("activity.db");
    let pool = crate::open_database(&path).await?;
    Ok(StorageOperations::new(
        root,
        &path,
        pool,
        RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    ))
}

fn backup_input(path: &Path) -> ScheduledBackupConfigInput {
    ScheduledBackupConfigInput {
        enabled: true,
        cadence: ScheduledBackupCadence::Daily,
        weekday: None,
        local_time_minutes: 85,
        target: ScheduledBackupTargetInput::Local {
            target_dir: path.to_string_lossy().into_owned(),
        },
    }
}

async fn claim(storage: &StorageOperations, status: &str) -> Result<(), Error> {
    sqlx::query("INSERT INTO scheduled_backup_runs
        (run_key,target_generation,target_kind,logical_date,logical_time_minutes,target_path,
        phase,status,file_state,attempt_count,retry_at_ms,started_at_ms,updated_at_ms)
        SELECT 'pending',target_generation,target_kind,'2026-08-01',local_time_minutes,'existing.zip',
          'claimed',?1,'absent',1,CASE WHEN ?1='retry_wait' THEN 300 END,100,100 FROM scheduled_backup_config")
        .bind(status).execute(&storage.pool).await?;
    Ok(())
}

#[tokio::test]
async fn failed_backup_edits_preserve_the_configuration_and_active_run() -> Result<(), Error> {
    for status in ["running", "retry_wait"] {
        let dir = tempfile::tempdir()?;
        let storage = open(dir.path()).await?;
        let pool = &storage.pool;
        let mut input = backup_input(&dir.path().join("local"));
        storage
            .request(R::SaveBackupSchedule(input.clone()))
            .await?;
        claim(&storage, status).await?;
        let config = backups::load_config(pool).await?.unwrap();
        let run = backups::load_active(pool).await?.unwrap();
        input.enabled = false;
        input.target = ScheduledBackupTargetInput::Local {
            target_dir: config.target.local_target_dir().unwrap().to_owned(),
        };
        for trigger in [
            "CREATE TRIGGER reject_change BEFORE UPDATE ON scheduled_backup_config BEGIN SELECT RAISE(ABORT, 'rejected change'); END",
            "CREATE TRIGGER reject_change BEFORE UPDATE ON scheduled_backup_runs BEGIN SELECT RAISE(ABORT, 'rejected change'); END",
        ] {
            pool.execute(trigger).await?;
            let error = storage.request(R::SaveBackupSchedule(input.clone())).await.err().unwrap();
            assert!(error.to_string().contains("rejected change"), "{error}");
            pool.execute("DROP TRIGGER reject_change").await?;
            assert_eq!(backups::load_config(pool).await?.as_ref(), Some(&config));
            assert_eq!(backups::load_active(pool).await?.as_ref(), Some(&run));
        }
        // Corrupt the returned row only after the configuration and run were
        // both updated. This private single-connection fixture must roll back
        // both writes even when it is the reply decoder that rejects the row.
        pool.execute("PRAGMA ignore_check_constraints = ON").await?;
        pool.execute(
            "CREATE TRIGGER corrupt_reply AFTER UPDATE ON scheduled_backup_config
             BEGIN UPDATE scheduled_backup_runs SET size_bytes = -1 WHERE run_key = 'pending'; END",
        )
        .await?;
        let error = storage
            .request(R::SaveBackupSchedule(input.clone()))
            .await
            .err()
            .unwrap();
        pool.execute("PRAGMA ignore_check_constraints = OFF")
            .await?;
        pool.execute("DROP TRIGGER corrupt_reply").await?;
        assert!(
            error.to_string().contains("invalid scheduled backup size"),
            "{error}"
        );
        assert_eq!(backups::load_config(pool).await?.as_ref(), Some(&config));
        assert_eq!(backups::load_active(pool).await?.as_ref(), Some(&run));
        if status == "retry_wait" {
            assert!(backups::start_retry(pool, "pending", 300).await?);
        }
        let StorageReply::BackupSchedule(saved) =
            storage.request(R::SaveBackupSchedule(input)).await?
        else {
            panic!()
        };
        assert!(!saved.config.enabled);
        assert!(saved.active_run.is_none());
        assert_eq!(
            saved.recent_failure.unwrap().error_code.as_deref(),
            Some("configuration_changed")
        );
        assert!(!scheduled_backup::tick(&storage.storage.jobs).await?);
        pool.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn removed_webdav_target_rolls_back_cancellation_and_can_be_stopped_offline(
) -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let storage = open(dir.path()).await?;
    let jobs = &storage.storage.jobs;
    let pool = &storage.pool;
    let mut config = scheduled_backup::get_snapshot(jobs).await?.config;
    config.enabled = true;
    config.target = ScheduledBackupTarget::WebDav {
        target_identity: "a".repeat(64),
    };
    backups::save_config(pool, &config).await?;
    claim(&storage, "retry_wait").await?;
    pool.execute(
        "CREATE TRIGGER reject_change BEFORE UPDATE ON scheduled_backup_config
        BEGIN SELECT RAISE(ABORT, 'blocked'); END",
    )
    .await?;
    assert!(
        scheduled_backup::refresh_webdav_target_after_settings_change(jobs)
            .await
            .unwrap_err()
            .contains("blocked")
    );
    pool.execute("DROP TRIGGER reject_change").await?;
    assert_eq!(backups::load_config(pool).await?.as_ref(), Some(&config));
    assert_eq!(
        backups::load_active(pool).await?.unwrap().retry_at_ms,
        Some(300)
    );
    let mut input = ScheduledBackupConfigInput {
        enabled: false,
        cadence: config.cadence,
        weekday: config.weekday,
        local_time_minutes: config.local_time_minutes,
        target: ScheduledBackupTargetInput::WebDav,
    };
    let saved = scheduled_backup::save_config(jobs, input.clone()).await?;
    assert!(!saved.config.enabled);
    assert_eq!(saved.config.target, config.target);
    assert!(saved.active_run.is_none());
    assert!(!scheduled_backup::tick(jobs).await?);
    assert_eq!(backups::load_config(pool).await?, Some(saved.config));
    input.enabled = true;
    assert!(scheduled_backup::save_config(jobs, input).await.is_err());
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn unavailable_directories_do_not_block_stopping_schedules() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let storage = open(dir.path()).await?;
    let target = dir.path().join("drive");
    std::fs::create_dir(&target)?;
    let jobs = &storage.storage.jobs;
    let mut backup = backup_input(&target);
    let mut export = ScheduledExportConfigInput {
        enabled: true,
        cadence: ScheduledExportCadence::Daily,
        weekday: None,
        local_time_minutes: 125,
        target_dir: target.to_string_lossy().into_owned(),
        format: ScheduledExportFormat::Csv,
        selected_fields: vec!["app_name".into()],
    };
    scheduled_backup::save_config(jobs, backup.clone()).await?;
    scheduled_export::save_config(jobs, export.clone()).await?;
    let offline = dir.path().join("offline");
    std::fs::rename(&target, &offline)?;
    std::fs::write(&target, b"unavailable")?;
    std::fs::write(&jobs.backups, b"unavailable")?;
    let before = scheduled_backup::get_snapshot(jobs).await?.config;
    backup.target = ScheduledBackupTargetInput::Local {
        target_dir: before.target.local_target_dir().unwrap().into(),
    };
    export.target_dir = scheduled_export::get_snapshot(jobs)
        .await?
        .config
        .target_dir;
    backup.enabled = false;
    export.enabled = false;
    assert!(
        !scheduled_backup::save_config(jobs, backup.clone())
            .await?
            .config
            .enabled
    );
    assert!(
        !scheduled_export::save_config(jobs, export.clone())
            .await?
            .config
            .enabled
    );
    backup.enabled = true;
    export.enabled = true;
    assert!(scheduled_backup::save_config(jobs, backup).await.is_err());
    assert!(scheduled_export::save_config(jobs, export).await.is_err());
    storage.pool.close().await;
    std::fs::remove_file(&target)?;
    std::fs::rename(&offline, &target)?;
    let reopened = open(dir.path()).await?;
    let jobs = &reopened.storage.jobs;
    reopened
        .pool
        .execute(
            "UPDATE scheduled_backup_config SET schedule_anchor_at_ms=0;
        UPDATE scheduled_export_config SET schedule_anchor_at_ms=0",
        )
        .await?;
    assert!(!scheduled_backup::tick(jobs).await?);
    assert!(!scheduled_export::tick(jobs).await?);
    assert!(!scheduled_backup::get_snapshot(jobs).await?.config.enabled);
    assert!(!scheduled_export::get_snapshot(jobs).await?.config.enabled);
    reopened.pool.close().await;
    Ok(())
}

#[tokio::test]
async fn cleanup_uses_a_strict_start_boundary_across_sources() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let storage = open(dir.path()).await?;
    let db = &storage.pool;
    db.execute(
        "INSERT INTO import_batches(id,imported_at,source_name,source_kind,source_fingerprint)
        VALUES ('b',1,'fixture','csv','b')",
    )
    .await?;
    const CUTOFF: i64 = 1_700_000_000_000;
    for start in [CUTOFF - 1, CUTOFF, CUTOFF + 1] {
        let session = sqlx::query(
            "INSERT INTO sessions(app_name,exe_name,window_title,start_time,end_time,duration)
            VALUES ('Test','test.exe','Test',?1,?1+5000,5000)",
        )
        .bind(start)
        .execute(db)
        .await?
        .last_insert_rowid();
        sqlx::query(
            "INSERT INTO session_title_samples(session_id,title,start_time,end_time)
            VALUES (?1,'Test',?2,?2+5000)",
        )
        .bind(session)
        .bind(start)
        .execute(db)
        .await?;
        for statement in [
            "INSERT INTO anonymous_activity(id,start_time,end_time,observed_until,is_web) VALUES (CAST(?1 AS TEXT),?1,?1+5000,?1+5000,0)",
            "INSERT INTO import_exact_sessions(batch_id,fingerprint,app_name,exe_name,start_time,end_time,duration)
             VALUES ('b',CAST(?1 AS TEXT),'Test','test.exe',?1,?1+5000,5000)",
            "INSERT INTO import_time_buckets(batch_id,fingerprint,app_name,exe_name,bucket_start_time,duration)
             VALUES ('b',CAST(?1 AS TEXT),'Test','test.exe',?1,5000)",
            "INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,start_time,end_time,duration,created_at,updated_at)
             VALUES ('fixture','chromium','chrome.exe','example.com','example.com',?1,?1+5000,5000,?1,?1)",
        ] {
            sqlx::query(statement).bind(start).execute(db).await?;
        }
    }
    crate::data::user_data_maintenance::delete_sessions_before_in_pool(db, CUTOFF).await?;
    for query in [
        "SELECT start_time FROM sessions ORDER BY 1",
        "SELECT start_time FROM session_title_samples ORDER BY 1",
        "SELECT start_time FROM anonymous_activity ORDER BY 1",
        "SELECT start_time FROM import_exact_sessions ORDER BY 1",
        "SELECT bucket_start_time FROM import_time_buckets ORDER BY 1",
        "SELECT start_time FROM web_activity_segments ORDER BY 1",
    ] {
        let starts: Vec<i64> = sqlx::query_scalar(query).fetch_all(db).await?;
        assert_eq!(starts, [CUTOFF, CUTOFF + 1], "{query}");
    }
    db.close().await;
    Ok(())
}

use super::*;
use std::error::Error;
type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

#[tokio::test]
async fn insufficient_space_preserves_old_database_before_migration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.db");
    let db = open_single_connection_sqlite_pool(&path, true)
        .await
        .unwrap();
    db.execute("CREATE TABLE sessions(id INTEGER PRIMARY KEY); INSERT INTO sessions VALUES(42)")
        .await
        .unwrap();
    db.close().await;
    let before = std::fs::read(&path).unwrap();
    let error = open_migrated(&path, |_, bytes| {
        assert!(bytes > 0);
        Ok(false)
    })
    .await
    .unwrap_err();
    assert!(error.contains("Insufficient disk space"));
    assert_eq!(std::fs::read(path).unwrap(), before);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

async fn old_database(path: &Path) -> Result<SqlitePool> {
    let db = open_single_connection_sqlite_pool(path, true).await?;
    crate::sqlite_pool::bootstrap::migrate_before_storage_deduplication(&db).await?;
    db.execute("INSERT INTO sessions(id,app_name,exe_name,start_time,end_time) VALUES(1,'One','one',1,20);
        INSERT INTO session_title_samples(id,session_id,title,start_time,end_time) VALUES(2,1,'draft',1,4);
        INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,
        start_time,end_time,created_at,updated_at,favicon_url) VALUES
        ('c','b','e','a.test','a.test',0,1,0,2,'older');").await?;
    Ok(db)
}

fn snapshots(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("pre-storage-upgrade-")
        })
        .map(|e| e.path())
        .collect()
}
async fn scalar(db: &SqlitePool, sql: &'static str) -> Result<i64> {
    Ok(sqlx::query_scalar(sql).fetch_one(db).await?)
}

#[tokio::test]
async fn equal_row_counts_do_not_hide_a_changed_title_on_reopen() -> Result {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    old_database(&path).await?.close().await;
    let db = open_migrated(&path, room_for_vacuum).await?;
    db.execute(
        "CREATE TRIGGER inject_change AFTER DELETE ON storage_compaction
        BEGIN UPDATE session_title_samples SET title='changed' WHERE id=2; END",
    )
    .await?;
    db.close().await;
    let err = open_profile_database(&path).await.unwrap_err();
    assert!(err.contains("differs"), "{err}");
    assert!(open_profile_database(&path)
        .await
        .unwrap_err()
        .contains("mismatch"));
    assert_eq!(snapshots(tmp.path()).len(), 1);
    Ok(())
}

#[test]
fn leave_committed_wal() {
    let Some(path) = std::env::var_os("PATINA_STORAGE_UPGRADE_WAL_FIXTURE") else {
        return;
    };
    tokio::runtime::Runtime::new().unwrap().block_on(async{
        let db=open_single_connection_sqlite_pool(Path::new(&path),false).await.unwrap();
        db.execute("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
            INSERT INTO session_title_samples(session_id,title,start_time) VALUES(1,'wal observation',19);").await.unwrap();
        std::process::exit(0);
    });
}

#[tokio::test]
async fn snapshot_contains_wal_and_interrupted_compaction_retries_once() -> Result {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("old.db");
    let db = old_database(&path).await?;
    db.execute("UPDATE web_activity_segments SET favicon_url=hex(zeroblob(65536))")
        .await?;
    db.close().await;
    let status = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "sqlite_pool::storage_upgrade::tests::leave_committed_wal",
        ])
        .env("PATINA_STORAGE_UPGRADE_WAL_FIXTURE", &path)
        .status()?;
    assert!(status.success() && path.with_extension("db-wal").metadata()?.len() > 0);
    let db = open_migrated(&path, room_for_vacuum).await?;
    let snap = open_single_connection_sqlite_pool(&snapshots(tmp.path())[0], false).await?;
    for copy in [&snap, &db] {
        assert_eq!(
            scalar(
                copy,
                "SELECT count(*) FROM session_title_samples WHERE title='wal observation'"
            )
            .await?,
            1
        );
    }
    snap.close().await;
    db.close().await;
    let status = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "sqlite_pool::storage_upgrade::tests::crash_at_compaction_commit",
        ])
        .env("PATINA_TEST_CRASH_COMPACTION", &path)
        .status()?;
    assert_eq!(status.code(), Some(72));
    assert_eq!(snapshots(tmp.path()).len(), 1);
    let db = open_profile_database(&path).await?;
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM storage_compaction").await?,
        0
    );
    db.execute("INSERT INTO session_title_samples(session_id,title,start_time,end_time) VALUES(1,'after interruption',20,21)").await?;
    assert!(snapshots(tmp.path()).is_empty());
    db.close().await;
    let db = open_profile_database(&path).await?;
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM storage_upgrade_cleanup").await?,
        0
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM session_title_samples WHERE title='after interruption'"
        )
        .await?,
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
            .fetch_one(&db)
            .await?,
        "ok"
    );
    db.close().await;
    Ok(())
}

#[test]
fn crash_at_compaction_commit() {
    let Some(path) = std::env::var_os("PATINA_TEST_CRASH_COMPACTION") else {
        return;
    };
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let path = Path::new(&path);
        let db = open_migrated(path, room_for_vacuum).await.unwrap();
        assert!(scalar(&db, "PRAGMA freelist_count").await.unwrap() > 0);
        let mut conn = db.acquire().await.unwrap();
        // The first write after installing this hook is the VACUUM transaction.
        conn.lock_handle()
            .await
            .unwrap()
            .set_commit_hook(|| std::process::exit(72));
        drop(conn);
        finish_upgrade(&db, path, room_for_vacuum).await.unwrap();
        panic!("VACUUM did not reach commit");
    });
}

#[tokio::test]
async fn same_name_replacement_and_user_backups_survive() -> Result {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    old_database(&path).await?.close().await;
    let db = open_migrated(&path, room_for_vacuum).await?;
    let snap = snapshots(tmp.path()).pop().unwrap();
    let manual = tmp.path().join("my-backup.sqlite");
    let older = tmp.path().join("pre-storage-upgrade-older.sqlite");
    std::fs::rename(&snap, &manual)?;
    std::fs::copy(&manual, &snap)?;
    std::fs::copy(&manual, &older)?;
    let bytes = std::fs::read(&manual)?;
    db.close().await;
    let db = open_profile_database(&path).await?;
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM storage_upgrade_cleanup").await?,
        1
    );
    db.close().await;
    for file in [&snap, &manual, &older] {
        assert_eq!(std::fs::read(file)?, bytes);
    }
    // Put the created file back and keep a separate user backup under the old name.
    std::fs::remove_file(&snap)?;
    std::fs::rename(&manual, &snap)?;
    std::fs::copy(&snap, &manual)?;
    let db = open_profile_database(&path).await?;
    assert!(!snap.exists());
    for file in [&manual, &older] {
        assert_eq!(std::fs::read(file)?, bytes);
    }
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn imported_database_cannot_retire_the_source_snapshot() -> Result {
    let tmp = tempfile::tempdir()?;
    let source = tmp.path().join("source.db");
    old_database(&source).await?.close().await;
    let source_db = open_migrated(&source, room_for_vacuum).await?;
    let copy = tmp.path().join("restored.db");
    let imported = open_profile_database(&copy).await?;
    crate::location::restore_database_in_place(&imported, &source_db).await?;
    imported.close().await;
    open_profile_database(&copy).await?.close().await;
    assert_eq!(snapshots(tmp.path()).len(), 1);
    source_db.close().await;
    open_profile_database(&source).await?.close().await;
    assert!(snapshots(tmp.path()).is_empty());
    Ok(())
}

#[tokio::test]
async fn dangling_history_reference_preserves_recoverable_snapshot() -> Result {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    old_database(&path).await?.close().await;
    let db = open_migrated(&path, room_for_vacuum).await?;
    db.execute("PRAGMA foreign_keys=OFF; UPDATE session_title_intervals SET session_id=-1 WHERE id=2; PRAGMA foreign_keys=ON").await?;
    db.close().await;
    let err = open_profile_database(&path).await.unwrap_err();
    assert!(err.contains("foreign_key_check"), "{err}");
    assert!(open_profile_database(&path)
        .await
        .unwrap_err()
        .contains("foreign_key_check"));
    let snap = snapshots(tmp.path()).pop().unwrap();
    let old = open_single_connection_sqlite_pool(&snap, false).await?;
    assert_eq!(
        scalar(
            &old,
            "SELECT session_id FROM session_title_samples WHERE id=2"
        )
        .await?,
        1
    );
    old.close().await;
    let db = open_single_connection_sqlite_pool(&path, false).await?;
    db.execute("UPDATE session_title_intervals SET session_id=1 WHERE id=2")
        .await?;
    db.close().await;
    open_profile_database(&path).await?.close().await;
    assert!(!snap.exists());
    Ok(())
}

#[tokio::test]
async fn low_space_defers_only_compaction_until_the_next_open() -> Result {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    let db = old_database(&path).await?;
    db.execute("UPDATE web_activity_segments SET favicon_url=hex(zeroblob(65536))")
        .await?;
    db.close().await;
    let db = open_migrated(&path, room_for_vacuum).await?;
    assert!(scalar(&db, "PRAGMA freelist_count").await? > 0);
    finish_upgrade(&db, &path, |_, _| Ok(false)).await?;
    assert_eq!(snapshots(tmp.path()).len(), 1);
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM storage_compaction").await?,
        1
    );
    db.execute("UPDATE session_title_samples SET title='new title' WHERE id=2")
        .await?;
    db.close().await;
    let db = open_profile_database(&path).await?;
    assert!(snapshots(tmp.path()).is_empty());
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM session_title_samples WHERE title='new title'"
        )
        .await?,
        1
    );
    db.close().await;
    Ok(())
}

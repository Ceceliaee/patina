use patina_storage::{
    schema,
    sqlite_pool::{
        expected_migration_metadata, open_single_connection_sqlite_pool,
        storage_upgrade::{compact_after_shutdown, open_profile_database},
    },
};
use sqlx::{Executor, Row, SqlitePool};
use std::{
    error::Error,
    path::{Path, PathBuf},
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;
static SHUTDOWN_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn old_imports_move_to_their_supported_layout_before_history_comparison() -> Result {
    let _test = SHUTDOWN_TESTS.lock().await;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("old.db");
    let db = old_schema(&path, 6).await?;
    db.execute("INSERT INTO sessions(id,app_name,exe_name,window_title,start_time,end_time,duration) VALUES(1,'Editor','editor','draft',1,11,10);
        INSERT INTO import_batches VALUES('batch',1,'source','test','batch-fingerprint',1,0);
        INSERT INTO import_exact_records VALUES('batch',1,'record',NULL,NULL)").await?;
    db.close().await;
    let db = open_profile_database(&path).await?;
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM import_exact_sessions WHERE window_title='draft' AND duration=10"
        )
        .await?,
        1
    );
    assert!(compact_after_shutdown(&db, &path).await?);
    assert!(snapshots(tmp.path()).is_empty());
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn current_profile_never_adopts_an_unregistered_older_snapshot() -> Result {
    let _test = SHUTDOWN_TESTS.lock().await;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("old.db");
    let db = old_schema(&path, 33).await?;
    db.execute("INSERT INTO storage_compaction VALUES(1)")
        .await?;
    db.close().await;
    let previous = tmp.path().join("pre-storage-upgrade-older.sqlite");
    std::fs::copy(&path, &previous)?;
    let original = std::fs::read(&previous)?;
    let db = open_profile_database(&path).await?;
    assert!(compact_after_shutdown(&db, &path).await?);
    assert_eq!(std::fs::read(previous)?, original);
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn equal_row_counts_do_not_hide_a_migration_history_change() -> Result {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    let db = old_database(&path).await?;
    db.execute(
        "CREATE TRIGGER inject_change AFTER UPDATE OF favicon_url ON web_activity_segments
        BEGIN UPDATE sessions SET app_name='changed' WHERE id=1; END",
    )
    .await?;
    db.close().await;
    let err = open_profile_database(&path).await.unwrap_err();
    assert!(err.contains("history changed during migration"), "{err}");
    let snap = snapshots(tmp.path()).pop().unwrap();
    let db = open_single_connection_sqlite_pool(&snap, false).await?;
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM sessions WHERE id=1 AND app_name='One'"
        )
        .await?,
        1
    );
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn equal_row_counts_do_not_hide_a_changed_title_on_reopen() -> Result {
    let _test = SHUTDOWN_TESTS.lock().await;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    old_database(&path).await?.close().await;
    let db = open_profile_database(&path).await?;
    db.execute(
        "CREATE TRIGGER inject_change AFTER DELETE ON storage_compaction
        BEGIN UPDATE session_title_samples SET title='changed' WHERE id=2; END",
    )
    .await?;
    let err = compact_after_shutdown(&db, &path).await.unwrap_err();
    assert!(err.contains("differs"), "{err}");
    db.close().await;
    let db = open_profile_database(&path).await?;
    assert!(compact_after_shutdown(&db, &path)
        .await
        .unwrap_err()
        .contains("mismatch"));
    assert_eq!(snapshots(tmp.path()).len(), 1);
    db.close().await;
    Ok(())
}

async fn old_schema(path: &Path, count: usize) -> Result<SqlitePool> {
    let db = open_single_connection_sqlite_pool(path, true).await?;
    db.execute(
        "CREATE TABLE _sqlx_migrations(version BIGINT PRIMARY KEY, description TEXT NOT NULL,
        installed_on TIMESTAMP DEFAULT CURRENT_TIMESTAMP NOT NULL, success BOOLEAN NOT NULL,
        checksum BLOB NOT NULL, execution_time BIGINT NOT NULL)",
    )
    .await?;
    for (migration, (v, d, checksum)) in schema::tracker_migrations()
        .into_iter()
        .zip(expected_migration_metadata())
        .take(count)
    {
        db.execute(migration.sql).await?;
        sqlx::query(
            "INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time)
            VALUES(?,?,1,?,0)",
        )
        .bind(v)
        .bind(d)
        .bind(checksum)
        .execute(&db)
        .await?;
    }
    Ok(db)
}

async fn old_database(path: &Path) -> Result<SqlitePool> {
    let db = old_schema(path, 31).await?;
    db.execute("INSERT INTO sessions(id,app_name,exe_name,start_time,end_time) VALUES
        (1,'One','one',1,20),(2,'Two','two',2,20);
        INSERT INTO session_title_samples(id,session_id,title,start_time,end_time) VALUES
        (2,1,' title ',1,4),(3,2,' title ',2,7),(4,1,'TITLE',4,6),(5,1,'',6,9),(60,1,'unused',10,11);
        DELETE FROM session_title_samples WHERE id=60;
        INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,
        start_time,end_time,created_at,updated_at,favicon_url) VALUES
        ('c','b','e','a.test','a.test',0,1,0,2,'older'),('c','b','e','a.test','a.test',1,2,0,3,'tie'),
        ('c','b','e','b.a.test','b.a.test',0,1,0,5,'old id'),('c','b','e','b.a.test','b.a.test',0,2,0,5,'new id'),
        ('c','b','e','b.a.test','b.a.test',0,3,0,9,' ');
        INSERT INTO web_favicon_cache VALUES('a.test','cached',3),('b.a.test','earlier',2);").await?;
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
async fn dictionary_keeps_boundaries_identity_and_last_reference() -> Result {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    old_database(&path).await?.close().await;
    let db = open_profile_database(&path).await?;
    let plan = sqlx::query("EXPLAIN QUERY PLAN DELETE FROM title_dictionary WHERE id=1")
        .fetch_all(&db)
        .await?;
    assert!(plan.iter().any(|r| r
        .get::<String, _>("detail")
        .contains("idx_session_title_intervals_title")));
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM session_title_samples").await?,
        4
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM session_title_samples WHERE title=' title '"
        )
        .await?,
        2
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM web_activity_segments WHERE favicon_url IS NOT NULL"
        )
        .await?,
        0
    );
    assert_eq!(scalar(&db,"SELECT count(*) FROM web_activity_with_favicons WHERE
        (normalized_domain='a.test' AND favicon_url='cached') OR (normalized_domain='b.a.test' AND favicon_url='new id')").await?,5);
    db.execute("UPDATE session_title_samples SET title='' WHERE id=2;
        DELETE FROM sessions WHERE id=2; INSERT INTO session_title_samples(session_id,title,start_time) VALUES(1,'Title',15);").await?;
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM title_dictionary WHERE title=' title '"
        )
        .await?,
        0
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT id FROM session_title_samples WHERE title='Title'"
        )
        .await?,
        61
    );
    assert_eq!(scalar(&db,"SELECT count(*) FROM session_title_samples WHERE id=2 AND start_time=1 AND end_time=4 AND title=''").await?,1);
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM pragma_foreign_key_check").await?,
        0
    );
    db.close().await;
    for _ in 0..2 {
        open_profile_database(&path).await?.close().await;
    }
    assert_eq!(snapshots(tmp.path()).len(), 1);
    Ok(())
}

#[tokio::test]
async fn failure_after_favicon_commit_retries_dictionary_and_preserves_original() -> Result {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    let db = old_database(&path).await?;
    db.execute("CREATE TABLE storage_compaction(blocker)")
        .await?;
    db.close().await;
    assert!(open_profile_database(&path)
        .await
        .unwrap_err()
        .contains("migration 33"));
    let snaps = snapshots(tmp.path());
    assert_eq!(snaps.len(), 1);
    let db = open_single_connection_sqlite_pool(&path, false).await?;
    assert_eq!(
        scalar(&db, "SELECT max(version) FROM _sqlx_migrations").await?,
        32
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM session_title_samples WHERE title=' title '"
        )
        .await?,
        2
    );
    db.execute("DROP TABLE storage_compaction").await?;
    db.close().await;
    let db = open_profile_database(&path).await?;
    assert_eq!(
        scalar(&db, "SELECT max(version) FROM _sqlx_migrations").await?,
        schema::UPGRADE_CLEANUP_VERSION
    );
    let dir = tempfile::tempdir()?;
    let restore = dir.path().join("restore.db");
    std::fs::copy(&snaps[0], &restore)?;
    let old = open_single_connection_sqlite_pool(&restore, false).await?;
    assert_eq!(
        scalar(&old, "SELECT max(version) FROM _sqlx_migrations").await?,
        31
    );
    assert_eq!(
        scalar(
            &old,
            "SELECT count(*) FROM web_activity_segments WHERE favicon_url IS NOT NULL"
        )
        .await?,
        5
    );
    old.close().await;
    db.close().await;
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
    let _test = SHUTDOWN_TESTS.lock().await;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("old.db");
    let db = old_database(&path).await?;
    db.execute("UPDATE web_activity_segments SET favicon_url=hex(zeroblob(65536))")
        .await?;
    db.close().await;
    let status = std::process::Command::new(std::env::current_exe()?)
        .args(["--exact", "leave_committed_wal"])
        .env("PATINA_STORAGE_UPGRADE_WAL_FIXTURE", &path)
        .status()?;
    assert!(status.success() && path.with_extension("db-wal").metadata()?.len() > 0);
    let db = open_profile_database(&path).await?;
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
        .args(["--exact", "crash_at_compaction_commit"])
        .env("PATINA_TEST_CRASH_COMPACTION", &path)
        .status()?;
    assert_eq!(status.code(), Some(72));
    assert_eq!(snapshots(tmp.path()).len(), 1);
    let db = open_profile_database(&path).await?;
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM storage_compaction").await?,
        1
    );
    db.execute("INSERT INTO session_title_samples(session_id,title,start_time,end_time) VALUES(1,'after interruption',20,21)").await?;
    assert!(compact_after_shutdown(&db, &path).await?);
    assert!(snapshots(tmp.path()).is_empty());
    db.close().await;
    let db = open_profile_database(&path).await?;
    assert!(!compact_after_shutdown(&db, &path).await?);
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
        let db = open_profile_database(path).await.unwrap();
        assert!(scalar(&db, "PRAGMA freelist_count").await.unwrap() > 0);
        let mut conn = db.acquire().await.unwrap();
        // The first write after installing this hook is the VACUUM transaction.
        conn.lock_handle()
            .await
            .unwrap()
            .set_commit_hook(|| std::process::exit(72));
        drop(conn);
        compact_after_shutdown(&db, path).await.unwrap();
        panic!("VACUUM did not reach commit");
    });
}

#[tokio::test]
async fn same_name_replacement_and_user_backups_survive() -> Result {
    let _test = SHUTDOWN_TESTS.lock().await;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    old_database(&path).await?.close().await;
    let db = open_profile_database(&path).await?;
    let snap = snapshots(tmp.path()).pop().unwrap();
    let manual = tmp.path().join("my-backup.sqlite");
    let older = tmp.path().join("pre-storage-upgrade-older.sqlite");
    std::fs::rename(&snap, &manual)?;
    std::fs::copy(&manual, &snap)?;
    std::fs::copy(&manual, &older)?;
    let bytes = std::fs::read(&manual)?;
    let err = compact_after_shutdown(&db, &path).await.unwrap_err();
    assert!(err.contains("ownership"), "{err}");
    for file in [&snap, &manual, &older] {
        assert_eq!(std::fs::read(file)?, bytes);
    }
    // Put the created file back and keep a separate user backup under the old name.
    std::fs::remove_file(&snap)?;
    std::fs::rename(&manual, &snap)?;
    std::fs::copy(&snap, &manual)?;
    assert!(compact_after_shutdown(&db, &path).await?);
    assert!(!snap.exists());
    for file in [&manual, &older] {
        assert_eq!(std::fs::read(file)?, bytes);
    }
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn imported_database_cannot_retire_the_source_snapshot() -> Result {
    let _test = SHUTDOWN_TESTS.lock().await;
    let tmp = tempfile::tempdir()?;
    let source = tmp.path().join("source.db");
    old_database(&source).await?.close().await;
    open_profile_database(&source).await?.close().await;
    let copy = tmp.path().join("restored.db");
    let imported = open_profile_database(&copy).await?;
    let source_db = open_profile_database(&source).await?;
    patina_storage::location::restore_database_in_place(&imported, &source_db).await?;
    assert!(compact_after_shutdown(&imported, &copy).await?);
    imported.close().await;
    assert_eq!(snapshots(tmp.path()).len(), 1);
    assert!(compact_after_shutdown(&source_db, &source).await?);
    source_db.close().await;
    assert!(snapshots(tmp.path()).is_empty());
    Ok(())
}

#[tokio::test]
async fn dangling_history_reference_preserves_recoverable_snapshot() -> Result {
    let _test = SHUTDOWN_TESTS.lock().await;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    old_database(&path).await?.close().await;
    let db = open_profile_database(&path).await?;
    db.execute("PRAGMA foreign_keys=OFF; UPDATE session_title_intervals SET session_id=-1 WHERE id=2; PRAGMA foreign_keys=ON").await?;
    let err = compact_after_shutdown(&db, &path).await.unwrap_err();
    assert!(err.contains("foreign_key_check"), "{err}");
    db.close().await;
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
    let db = open_profile_database(&path).await?;
    db.execute("UPDATE session_title_intervals SET session_id=1 WHERE id=2")
        .await?;
    assert!(compact_after_shutdown(&db, &path).await?);
    db.close().await;
    assert!(!snap.exists());
    Ok(())
}

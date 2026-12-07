use patina_storage::{
    schema,
    sqlite_pool::{
        expected_migration_metadata, open_single_connection_sqlite_pool,
        storage_upgrade::open_profile_database,
    },
};
use sqlx::{Executor, Row, SqlitePool};
use std::{
    error::Error,
    path::{Path, PathBuf},
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

#[tokio::test]
async fn old_imports_move_to_their_supported_layout_before_history_comparison() -> Result {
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
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM storage_compaction").await?,
        0
    );
    assert!(snapshots(tmp.path()).is_empty());
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn completed_upgrade_does_not_compact_new_free_space_on_every_open() -> Result {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.db");
    old_database(&path).await?.close().await;
    let db = open_profile_database(&path).await?;
    assert!(snapshots(tmp.path()).is_empty());
    db.execute(
        "CREATE TABLE scratch(bytes BLOB);
        INSERT INTO scratch VALUES(zeroblob(262144)); DROP TABLE scratch",
    )
    .await?;
    let free = scalar(&db, "PRAGMA freelist_count").await?;
    assert!(free > 0);
    db.close().await;
    let db = open_profile_database(&path).await?;
    assert_eq!(scalar(&db, "PRAGMA freelist_count").await?, free);
    assert!(snapshots(tmp.path()).is_empty());
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn current_profile_never_adopts_an_unregistered_older_snapshot() -> Result {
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
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM storage_compaction").await?,
        0
    );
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
    assert!(snapshots(tmp.path()).is_empty());
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM storage_upgrade_cleanup").await?,
        0
    );
    assert_eq!(scalar(&db, "PRAGMA freelist_count").await?, 0);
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
    assert!(snapshots(tmp.path()).is_empty());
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

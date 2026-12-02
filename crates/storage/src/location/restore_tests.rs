use super::restore_database_in_place;
use libsqlite3_sys::{sqlite3_file, sqlite3_file_control, SQLITE_FCNTL_FILE_POINTER, SQLITE_OK};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Executor, SqlitePool};
use std::ffi::{c_int, c_void};
use std::path::{Path, PathBuf};

async fn open(path: &Path) -> SqlitePool {
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true)
                .journal_mode(SqliteJournalMode::Delete)
                .synchronous(SqliteSynchronous::Full),
        )
        .await
        .unwrap()
}

// Stop the child at the destination's file sync, after SQLite has written the
// replacement pages and before it can retire the rollback journal.
unsafe extern "C" fn exit_at_database_sync(_: *mut sqlite3_file, _: c_int) -> c_int {
    std::process::exit(41)
}

#[tokio::test]
async fn interrupted_replace_child() {
    let Some(root) = std::env::var_os("PATINA_RESTORE_SYNC_FIXTURE") else {
        return;
    };
    let root = PathBuf::from(root).canonicalize().unwrap();
    assert_eq!(
        root.parent().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert!(root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("patina-restore-test-"));
    assert!(root.join("destination.db").is_file() && root.join("backup.db").is_file());
    let target = open(&root.join("destination.db")).await;
    let source = open(&root.join("backup.db")).await;
    let mut connection = target.acquire().await.unwrap();
    let mut locked = connection.lock_handle().await.unwrap();
    let mut file: *mut sqlite3_file = std::ptr::null_mut();
    // The child owns the only connection and keeps its method table alive until
    // process exit. All operations except the targeted sync use the original VFS.
    unsafe {
        let status = sqlite3_file_control(
            locked.as_raw_handle().as_ptr(),
            c"main".as_ptr(),
            SQLITE_FCNTL_FILE_POINTER,
            (&raw mut file).cast::<c_void>(),
        );
        assert_eq!(status, SQLITE_OK);
        assert!(!file.is_null() && !(*file).pMethods.is_null());
        let mut methods = Box::new(*(*file).pMethods);
        methods.xSync = Some(exit_at_database_sync);
        (*file).pMethods = Box::leak(methods);
    }
    drop(locked);
    drop(connection);
    restore_database_in_place(&target, &source).await.unwrap();
    panic!("replacement reached completion without the destination sync");
}

#[tokio::test]
async fn interrupted_database_replacement_rolls_back_then_retries() {
    let root = tempfile::Builder::new()
        .prefix("patina-restore-test-")
        .tempdir()
        .unwrap();
    let target_path = root.path().join("destination.db");
    let source_path = root.path().join("backup.db");
    for (file, label) in [(&target_path, "old"), (&source_path, "restored")] {
        let pool = open(file).await;
        pool.execute("CREATE TABLE facts(id INTEGER PRIMARY KEY, label TEXT, payload BLOB)")
            .await
            .unwrap();
        sqlx::query("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<32) INSERT INTO facts SELECT i, ?, zeroblob(8192) FROM n")
            .bind(label).execute(&pool).await.unwrap();
        pool.close().await;
    }
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "location::restore_tests::interrupted_replace_child",
        ])
        .env("PATINA_RESTORE_SYNC_FIXTURE", root.path())
        .status()
        .unwrap();
    assert_eq!(child.code(), Some(41));
    assert!(
        root.path()
            .join("destination.db-journal")
            .metadata()
            .unwrap()
            .len()
            > 0
    );
    for expected in ["old", "restored"] {
        let pool = open(&target_path).await;
        let facts: Vec<(String, i64)> =
            sqlx::query_as("SELECT label, COUNT(*) FROM facts GROUP BY label")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(facts, [(expected.to_owned(), 32)]);
        if expected == "old" {
            let backup = open(&source_path).await;
            restore_database_in_place(&pool, &backup).await.unwrap();
            backup.close().await;
        }
        pool.close().await;
    }
}

use super::*;
use sqlx::{sqlite::SqliteConnectOptions, Executor};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

// Exit without giving SQLite a chance to close its connection or checkpoint the WAL.
#[test]
fn crash_writer() {
    let Some(profile) = std::env::var_os("PATINA_MIGRATION_CRASH_FIXTURE") else {
        return;
    };
    let fixture = std::env::var("PATINA_MIGRATION_JOURNAL_MODE").unwrap();
    let mode = match fixture.as_str() {
        "WAL" | "committed WAL" | "WAL without index" => "PRAGMA journal_mode=WAL",
        "DELETE" => "PRAGMA journal_mode=DELETE",
        _ => panic!("unexpected test journal mode"),
    };
    let path = PathBuf::from(profile).join("patina.db");
    fs::File::create_new(&path).unwrap();
    runtime().block_on(async {
        let options = SqliteConnectOptions::new().filename(path);
        let mut db = sqlx::SqliteConnection::connect_with(&options).await.unwrap();
        for sql in [
            mode,
            "PRAGMA wal_autocheckpoint=0",
            "PRAGMA synchronous=FULL",
            "PRAGMA cache_size=3",
            "CREATE TABLE facts(id INTEGER PRIMARY KEY, payload BLOB)",
            "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<100)
             INSERT INTO facts SELECT x,zeroblob(4096) FROM n",
        ] {
            db.execute(sql).await.unwrap();
        }
        if std::env::var_os("PATINA_MIGRATION_FUTURE_FIXTURE").is_some() {
            db.execute("CREATE TABLE _sqlx_migrations(version INTEGER); INSERT INTO _sqlx_migrations VALUES(2147483647)").await.unwrap();
        }
        if fixture != "committed WAL" {
            db.execute("BEGIN IMMEDIATE; UPDATE facts SET payload=randomblob(4096)").await.unwrap();
        }
        std::process::exit(0);
    });
}

fn crash(profile: &Path, mode: &str, future: bool) {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .args([
            "--exact",
            "location::recovery_tests::crash_writer",
            "--nocapture",
        ])
        .env("PATINA_MIGRATION_CRASH_FIXTURE", profile)
        .env("PATINA_MIGRATION_JOURNAL_MODE", mode);
    child.env_remove("PATINA_MIGRATION_FUTURE_FIXTURE");
    if future {
        child.env("PATINA_MIGRATION_FUTURE_FIXTURE", "1");
    }
    assert!(child.status().unwrap().success());
}

fn source_files(profile: &Path) -> Vec<(String, Vec<u8>)> {
    [
        "patina.db",
        "patina.db-journal",
        "patina.db-wal",
        "patina.db-shm",
    ]
    .into_iter()
    .filter_map(|name| match fs::read(profile.join(name)) {
        Ok(bytes) => Some((name.into(), bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("{name}: {error}"),
    })
    .collect()
}

#[test]
fn pending_move_recovers_only_committed_rows_and_preserves_crash_files() {
    for mode in ["DELETE", "WAL", "committed WAL", "WAL without index"] {
        for future in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let profile = root.path().join("profile");
            let selected = root.path().join("next");
            fs::create_dir(&profile).unwrap();
            fs::create_dir(&selected).unwrap();
            crash(&profile, mode, future);
            if mode == "WAL without index" {
                fs::remove_file(profile.join("patina.db-shm")).unwrap();
            } else if mode == "committed WAL" {
                assert!(profile.join("patina.db-shm").is_file());
            }
            schedule_storage_move(&profile, Some(&selected)).unwrap();
            let pointer = fs::read(location_file_path(&profile)).unwrap();
            let original = source_files(&profile);
            let name = if mode == "DELETE" {
                "patina.db-journal"
            } else {
                "patina.db-wal"
            };
            assert!(original.iter().any(|(n, b)| n == name && b.len() > 512));
            if mode == "DELETE" {
                let error = runtime().block_on(async {
                    let mut db = sqlx::SqliteConnection::connect_with(
                        &SqliteConnectOptions::new()
                            .filename(profile.join("patina.db"))
                            .read_only(true),
                    )
                    .await
                    .unwrap();
                    sqlx::query_scalar::<_, i64>("SELECT count(*) FROM facts")
                        .fetch_one(&mut db)
                        .await
                        .unwrap_err()
                });
                assert_eq!(error.as_database_error().unwrap().code().unwrap(), "776");
            }
            if future {
                for _ in 0..2 {
                    assert!(prepare_database_for_startup(&profile)
                        .unwrap_err()
                        .contains("newer Patina"));
                    assert_eq!(fs::read(location_file_path(&profile)).unwrap(), pointer);
                    assert_eq!(fs::read_dir(selected.join("Patina")).unwrap().count(), 0);
                }
            } else {
                let dest = prepare_database_for_startup(&profile).unwrap();
                assert_eq!(
                    dest,
                    selected.join("Patina/patina.db").canonicalize().unwrap()
                );
                let rows = runtime().block_on(async {
                    let mut db = sqlx::SqliteConnection::connect_with(
                        &SqliteConnectOptions::new().filename(dest),
                    )
                    .await
                    .unwrap();
                    sqlx::query_as::<_, (i64, i64)>(
                        "SELECT count(*),sum(payload=zeroblob(4096)) FROM facts",
                    )
                    .fetch_one(&mut db)
                    .await
                    .unwrap()
                });
                assert_eq!(rows, (100, 100));
            }
            assert_eq!(source_files(&profile), original);
        }
    }
}

#[cfg(windows)]
#[test]
fn a_live_writer_or_denied_source_leaves_the_move_retryable() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile");
    let selected = root.path().join("next");
    fs::create_dir(&profile).unwrap();
    fs::create_dir(&selected).unwrap();
    let path = profile.join("patina.db");
    let rt = runtime();
    let mut writer = rt
        .block_on(sqlx::SqliteConnection::connect_with(
            &SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true),
        ))
        .unwrap();
    rt.block_on(
        writer.execute(
            "CREATE TABLE facts(id INTEGER); BEGIN IMMEDIATE; INSERT INTO facts VALUES(17)",
        ),
    )
    .unwrap();
    schedule_storage_move(&profile, Some(&selected)).unwrap();
    let pointer = fs::read(location_file_path(&profile)).unwrap();
    assert!(prepare_database_for_startup(&profile).is_err());
    assert_eq!(fs::read(location_file_path(&profile)).unwrap(), pointer);
    assert_eq!(fs::read_dir(selected.join("Patina")).unwrap().count(), 0);
    rt.block_on(writer.execute("COMMIT")).unwrap();
    rt.block_on(writer.close()).unwrap();
    let denied = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert!(prepare_database_for_startup(&profile).is_err());
    assert_eq!(fs::read(location_file_path(&profile)).unwrap(), pointer);
    drop(denied);
    let dest = prepare_database_for_startup(&profile).unwrap();
    let id = rt.block_on(async {
        let mut db =
            sqlx::SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(dest))
                .await
                .unwrap();
        sqlx::query_scalar::<_, i64>("SELECT id FROM facts")
            .fetch_one(&mut db)
            .await
            .unwrap()
    });
    assert_eq!(id, 17);
    assert!(
        !path.exists(),
        "clean retired source permits a later move back"
    );
}

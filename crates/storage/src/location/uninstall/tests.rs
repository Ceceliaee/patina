use super::*;
use crate::sqlite_pool::storage_upgrade::open_profile_database;
use sqlx::Executor;
use std::{fs, path::PathBuf};

fn profile() -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("Patina");
    fs::create_dir(&profile).unwrap();
    (root, profile.canonicalize().unwrap())
}

fn populate(profile: &Path, wal: bool) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let path = profile.join("patina.db");
            let pool = open_profile_database(&path).await.unwrap();
            if wal {
                pool.execute("PRAGMA journal_mode=WAL").await.unwrap();
            }
            pool.execute("INSERT INTO settings(key,value) VALUES ('test','saved')")
                .await
                .unwrap();
            let snapshot = wal.then(|| {
                (
                    fs::read(&path).unwrap(),
                    fs::read(profile.join("patina.db-wal")).unwrap(),
                )
            });
            pool.close().await;
            if let Some((main, log)) = snapshot {
                fs::write(path, main).unwrap();
                fs::write(profile.join("patina.db-wal"), log).unwrap();
                fs::write(profile.join("patina.db-shm"), []).unwrap();
            }
        });
}

#[test]
fn deletes_only_verified_profile_files_and_is_repeatable() {
    for wal in [false, true] {
        let (_root, dir) = profile();
        remove_default_profile_data(&dir).unwrap();
        populate(&dir, wal);
        fs::write(location_file_path(&dir), br#"{"active":"."}"#).unwrap();
        fs::create_dir(dir.join("backups")).unwrap();
        let preserved = [
            "backups/backup.zip",
            "patina.db.bak",
            "instance.lock",
            "notes.txt",
        ];
        for name in preserved {
            fs::write(dir.join(name), b"keep").unwrap();
        }
        remove_default_profile_data(&dir).unwrap();
        for name in [
            "patina.db",
            "patina.db-wal",
            "patina.db-shm",
            "database-location.json",
        ] {
            assert!(!dir.join(name).exists());
        }
        for name in preserved {
            assert_eq!(fs::read(dir.join(name)).unwrap(), b"keep");
        }
        remove_default_profile_data(&dir).unwrap();
    }
}

#[test]
fn refuses_unknown_database_and_incomplete_or_ambiguous_storage() {
    let (root, dir) = profile();
    let path = dir.join("patina.db");
    fs::write(&path, b"someone else's document").unwrap();
    assert!(remove_default_profile_data(&dir).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"someone else's document");
    fs::remove_file(&path).unwrap();
    populate(&dir, false);
    let original = fs::read(&path).unwrap();
    let pointer = location_file_path(&dir);
    for value in [
        "invalid".into(),
        r#"{"active":".","pending":"next"}"#.into(),
        r#"{"active":".","staged":"incomplete"}"#.into(),
        serde_json::json!({"active":root.path()}).to_string(),
    ] {
        fs::write(&pointer, &value).unwrap();
        assert!(remove_default_profile_data(&dir).is_err());
        assert_eq!(fs::read_to_string(&pointer).unwrap(), value);
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    fs::remove_file(&pointer).unwrap();
    for name in ["patina.db-wal", "patina.db-shm", "patina.db-journal"] {
        let sidecar = dir.join(name);
        fs::write(&sidecar, b"unrelated file").unwrap();
        assert!(remove_default_profile_data(&dir).is_err());
        assert_eq!(fs::read(&sidecar).unwrap(), b"unrelated file");
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_file(sidecar).unwrap();
    }
    fs::hard_link(&path, root.path().join("other.db")).unwrap();
    assert!(remove_default_profile_data(&dir).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn locked_database_keeps_pointer_and_wal_intact() {
    let (_root, dir) = profile();
    populate(&dir, true);
    let path = dir.join("patina.db");
    let pointer = location_file_path(&dir);
    let log = dir.join("patina.db-wal");
    fs::write(&pointer, br#"{"active":"."}"#).unwrap();
    let main = fs::read(&path).unwrap();
    let wal = fs::read(&log).unwrap();
    // Allow validation to read the database, but prevent disposal of the last file.
    let reader = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(&path)
        .unwrap();
    assert!(remove_default_profile_data(&dir).is_err());
    assert!(pointer.exists());
    assert_eq!(fs::read(path).unwrap(), main);
    assert_eq!(fs::read(log).unwrap(), wal);
    drop(reader);
    remove_default_profile_data(&dir).unwrap();
}

#[test]
fn renamed_foreign_sqlite_database_is_not_owned() {
    let (_root, dir) = profile();
    let path = dir.join("patina.db");
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let pool = crate::sqlite_pool::open_single_connection_sqlite_pool(&path, true)
                .await
                .unwrap();
            pool.execute("CREATE TABLE settings(key TEXT, value TEXT)")
                .await
                .unwrap();
            pool.close().await;
        });
    let original = fs::read(&path).unwrap();
    assert!(remove_default_profile_data(&dir).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::rename(&path, dir.join("other.db")).unwrap();
}

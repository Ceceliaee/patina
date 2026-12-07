use patina_storage::sqlite_pool::{
    open_single_connection_sqlite_pool, storage_upgrade::open_profile_database,
};
use sqlx::{Executor, SqlitePool};
use std::{fs, io, path::Path};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[cfg(windows)]
fn allocated(path: &Path) -> io::Result<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FileStandardInfo, GetFileInformationByHandleEx, FILE_STANDARD_INFO},
    };
    let file = fs::File::open(path)?;
    let mut info = FILE_STANDARD_INFO::default();
    // The handle and the output buffer remain valid through the call.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileStandardInfo,
            (&raw mut info).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    }?;
    Ok(info.AllocationSize as u64)
}

#[cfg(unix)]
fn allocated(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(fs::metadata(path)?.blocks() * 512)
}

fn usage(dir: &Path) -> io::Result<[u64; 3]> {
    let mut total = [0; 3];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let n = if entry.file_type()?.is_dir() {
            usage(&entry.path())?
        } else {
            [entry.metadata()?.len(), allocated(&entry.path())?, 1]
        };
        for i in 0..3 {
            total[i] += n[i];
        }
    }
    Ok(total)
}

fn measure(case: &str, stage: &str, dir: &Path, db: &Path) -> Result<[u64; 3]> {
    let [logical, disk, files] = usage(dir)?;
    println!("{case} {stage}: logical_bytes={logical} allocated_bytes={disk} files={files} database_bytes={}", db.metadata()?.len());
    Ok([logical, disk, files])
}

async fn verify_original_history(db: &SqlitePool, reference: &Path) -> Result {
    sqlx::query("ATTACH DATABASE ? AS original")
        .bind(reference.to_str().unwrap())
        .execute(db)
        .await?;
    for (table,cols) in [
        ("sessions","*"), ("session_title_samples","id,session_id,title,start_time,end_time"),
        ("web_activity_segments","id,browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,url,title,start_time,end_time,duration,source,created_at,updated_at"),
        ("web_activity_native_sessions","*"),
    ] {
        let q = format!("SELECT (SELECT count(*) FROM main.{table})=(SELECT count(*) FROM original.{table})
            AND NOT EXISTS(SELECT {cols} FROM original.{table} EXCEPT SELECT {cols} FROM main.{table})");
        assert!(sqlx::query_scalar::<_,bool>(sqlx::AssertSqlSafe(q)).fetch_one(db).await?, "{table}");
    }
    db.execute("DETACH DATABASE original").await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires an explicitly supplied, closed, isolated v31 SQLite fixture"]
async fn measure_snapshot_cleanup() -> Result {
    let input = std::env::var_os("PATINA_TEST_FROZEN_V31")
        .ok_or("set PATINA_TEST_FROZEN_V31 to a frozen test copy")?;
    let tmp = tempfile::tempdir()?;
    let reference = tmp.path().join("reference.sqlite");
    fs::copy(input, &reference)?;
    let src = open_single_connection_sqlite_pool(&reference, false).await?;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&src)
            .await?,
        31
    );
    src.close().await;
    for case in ["success", "validation_failure"] {
        let dir = tmp.path().join(case);
        let backups = dir.join("backups");
        fs::create_dir_all(&backups)?;
        let dbfile = dir.join("patina.db");
        fs::copy(&reference, &dbfile)?;
        let manual = backups.join("my-backup.sqlite");
        let backup = open_single_connection_sqlite_pool(&manual, true).await?;
        backup
            .execute("CREATE TABLE note(id INTEGER PRIMARY KEY); INSERT INTO note VALUES(42)")
            .await?;
        backup.close().await;
        let bytes = fs::read(&manual)?;
        println!(
            "{case} user_backup_bytes={} allocated={}",
            bytes.len(),
            allocated(&manual)?
        );
        if case == "validation_failure" {
            // Confine the broken reference to a synthetic table in the disposable copy.
            let db = open_single_connection_sqlite_pool(&dbfile, false).await?;
            db.execute(
                "PRAGMA foreign_keys=OFF;
                CREATE TABLE invalid_reference(id INTEGER REFERENCES sessions(id));
                INSERT INTO invalid_reference VALUES(-1);
                PRAGMA foreign_keys=ON",
            )
            .await?;
            db.close().await;
        }
        measure(case, "before", &dir, &dbfile)?;
        let start = std::time::Instant::now();
        let result = open_profile_database(&dbfile).await;
        println!("{case} first_open_ms={}", start.elapsed().as_millis());
        let snapshots: Vec<_> = fs::read_dir(&dir)?
            .collect::<io::Result<Vec<_>>>()?
            .into_iter()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("pre-storage-upgrade-")
            })
            .map(|e| e.path())
            .collect();
        assert_eq!(fs::read(&manual)?, bytes);
        if case == "success" {
            let db = result?;
            assert!(snapshots.is_empty());
            verify_original_history(&db, &reference).await?;
            db.close().await;
            let total = measure(case, "after_upgrade", &dir, &dbfile)?;
            assert_eq!(total[2], 2);
            let start = std::time::Instant::now();
            let db = open_profile_database(&dbfile).await?;
            println!("{case} next_open_ms={}", start.elapsed().as_millis());
            verify_original_history(&db, &reference).await?;
            db.close().await;
            assert_eq!(measure(case, "reopened", &dir, &dbfile)?, total);
        } else {
            let err = result.unwrap_err();
            assert!(err.contains("foreign_key_check"), "{err}");
            assert_eq!(snapshots.len(), 1);
            measure(case, "retained", &dir, &dbfile)?;
            let old = open_single_connection_sqlite_pool(&snapshots[0], false).await?;
            verify_original_history(&old, &reference).await?;
            assert_eq!(
                sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
                    .fetch_one(&old)
                    .await?,
                "ok"
            );
            old.close().await;
        }
    }
    Ok(())
}

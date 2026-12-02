use super::*;
use patina_activity::{
    open_database, prepare_database_for_startup, RecordingSignals, StorageOperations,
};
use patina_storage::location::{load_location, location_file_path, schedule_storage_move};
use patina_storage::sqlite_pool::open_single_connection_sqlite_pool;

async fn uppercase_migration_table(pool: &sqlx::SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "ALTER TABLE _sqlx_migrations RENAME TO ledger_tmp;
         ALTER TABLE ledger_tmp RENAME TO _SQLX_MIGRATIONS;",
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[tokio::test]
async fn adopting_a_released_profile_preserves_its_login_choice_across_retries() -> Result<(), Error>
{
    let snapshot = include_bytes!("../../../../test-support/fixtures/patina-1.10.0.zip");
    for saved in [None, Some("0"), Some("1"), Some("off"), Some("TRUE")] {
        let source = tempfile::tempdir()?;
        let profile = tempfile::tempdir()?;
        let db = source.path().join("patina.db");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(snapshot))?;
        std::io::copy(
            &mut archive.by_name("database/patina.db")?,
            &mut fs::File::create(&db)?,
        )?;
        let pool = open_single_connection_sqlite_pool(&db, false).await?;
        sqlx::query("DELETE FROM settings WHERE key='launch_at_login'")
            .execute(&pool)
            .await?;
        if let Some(value) = saved {
            sqlx::query("INSERT INTO settings(key,value) VALUES('launch_at_login',?)")
                .bind(value)
                .execute(&pool)
                .await?;
        }
        pool.close().await;
        for _ in 0..2 {
            patina_activity::adopt_existing_database(profile.path(), source.path()).await?;
            let pool = open_single_connection_sqlite_pool(&db, false).await?;
            let choice: String =
                sqlx::query_scalar("SELECT value FROM settings WHERE key='launch_at_login'")
                    .fetch_one(&pool)
                    .await?;
            assert_eq!(choice, saved.unwrap_or("1"));
            let duration: i64 = sqlx::query_scalar(
                "SELECT duration FROM sessions WHERE exe_name='fixture-released.exe'",
            )
            .fetch_one(&pool)
            .await?;
            assert_eq!(duration, 60_000);
            pool.close().await;
            assert_eq!(
                patina_activity::adopted_tauri_database(profile.path())?,
                Some(db.canonicalize()?)
            );
        }
    }
    Ok(())
}

#[test]
fn newer_database_rejects_reopen_and_pending_move_before_modifying_data() -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let profile = root.path().join("profile");
    let destination = root.path().join("destination");
    fs::create_dir(&profile)?;
    fs::create_dir(&destination)?;
    let db = profile.join("patina.db");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let head = runtime.block_on(async {
        let pool = open_database(&db).await?;
        let supported: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await?;
        sqlx::query("CREATE TABLE future_activity(payload TEXT)")
            .execute(&pool)
            .await?;
        sqlx::query("INSERT INTO future_activity VALUES('sentinel')")
            .execute(&pool)
            .await?;
        sqlx::query(
            "INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time)
            VALUES(?,'future schema',1,x'face',999)",
        )
        .bind(supported + 1)
        .execute(&pool)
        .await?;
        pool.close().await;
        Ok::<_, Error>(supported)
    })?;
    schedule_storage_move(&profile, Some(&destination))?;
    let pointer = fs::read(location_file_path(&profile))?;
    let adoption = tempfile::tempdir()?;
    for uppercase in [false, true] {
        if uppercase {
            runtime.block_on(async {
                let pool = open_single_connection_sqlite_pool(&db, false).await?;
                uppercase_migration_table(&pool).await?;
                pool.close().await;
                Ok::<_, Error>(())
            })?;
        }
        for (version, completed) in [
            (head + 1, true),
            (head + 1, false),
            (head + 100, true),
            (i64::MAX, false),
        ] {
            runtime.block_on(async {
                let pool = open_single_connection_sqlite_pool(&db, false).await?;
                sqlx::query("UPDATE _sqlx_migrations SET version=?,success=? WHERE description='future schema'")
                    .bind(version).bind(completed).execute(&pool).await?;
                pool.close().await;
                Ok::<_, Error>(())
            })?;
            let database_before = fs::read(&db)?;
            for _ in 0..2 {
                let error = runtime.block_on(open_database(&db)).unwrap_err();
                assert!(error.contains(&version.to_string()) && error.contains(&head.to_string()));
                assert!(prepare_database_for_startup(&profile)
                    .unwrap_err()
                    .contains("newer Patina"));
            }
            assert!(runtime
                .block_on(patina_activity::adopt_existing_database(
                    adoption.path(),
                    &profile
                ))
                .unwrap_err()
                .contains("failed upgrade validation"));
            assert!(!location_file_path(adoption.path()).exists());
            assert_eq!(fs::read(location_file_path(&profile))?, pointer);
            assert_eq!(fs::read(&db)?, database_before);
            assert_eq!(fs::read_dir(destination.join("Patina"))?.count(), 0);
        }
    }
    runtime.block_on(async {
        let pool = open_single_connection_sqlite_pool(&db, false).await?;
        let row: (i64, bool, Vec<u8>, i64, String) = sqlx::query_as(
            "SELECT version,success,checksum,execution_time,(SELECT payload FROM future_activity)
             FROM _sqlx_migrations ORDER BY version DESC LIMIT 1",
        )
        .fetch_one(&pool)
        .await?;
        assert_eq!(
            row,
            (i64::MAX, false, vec![0xfa, 0xce], 999, "sentinel".into())
        );
        pool.close().await;
        Ok(())
    })
}

#[test]
fn unsafe_backup_paths_are_rejected_and_an_interrupted_move_can_be_retried() -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let profile = root.path().join("profile");
    let nested_root = root.path().join("managed/Patina");
    let backups = nested_root.join("archives/Patina");
    let child = backups.join("child/Patina");
    let sibling = root.path().join("separate");
    fs::create_dir(&profile)?;
    fs::create_dir_all(&child)?;
    fs::create_dir(&sibling)?;
    fs::write(backups.join("kept.zip"), b"original backup")?;
    let db = profile.join("patina.db");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let pool = rt.block_on(open_database(&db))?;
    let storage = StorageOperations::new(
        &profile,
        &db,
        pool.clone(),
        RecordingSignals::new(|| {}),
        rt.handle().clone(),
    );
    let location = location_file_path(&profile);
    let original = serde_json::to_vec(&json!({"active":".","backups":backups}))?;
    fs::write(&location, &original)?;
    let mut overlapping = vec![
        backups.clone(),
        child.clone(),
        nested_root.clone(),
        backups.join("child/.."),
    ];
    if cfg!(windows) {
        overlapping.push(nested_root.join("ARCHIVES/PATINA"));
    }
    for selected in &overlapping {
        for request in [
            R::PreviewMove(Some(selected.clone())),
            R::Move(Some(selected.clone())),
        ] {
            assert!(
                rt.block_on(storage.request(request)).is_err(),
                "accepted {selected:?}"
            );
        }
        assert_eq!(fs::read(&location)?, original);
        assert_eq!(fs::read(backups.join("kept.zip"))?, b"original backup");
    }
    rt.block_on(storage.request(R::Move(Some(sibling.clone()))))?;
    rt.block_on(storage.request(R::Move(None)))?;
    assert!(load_location(&profile)?.pending.is_none());
    rt.block_on(pool.close());
    drop(storage);
    let source_before = fs::read(&db)?;
    fs::write(
        &location,
        serde_json::to_vec(&json!({"active":".","backups":backups,"pending":child}))?,
    )?;
    assert_eq!(prepare_database_for_startup(&profile)?, db);
    let refused = load_location(&profile)?;
    assert!(refused.pending.is_none());
    assert!(refused.move_error.unwrap().contains("overlapping"));
    assert_eq!(fs::read(&db)?, source_before);
    assert_eq!(fs::read_dir(&child)?.count(), 0);

    schedule_storage_move(&profile, Some(&sibling))?;
    let next = load_location(&profile)?.pending.unwrap();
    let stage = next.join(".patina-move-interrupted");
    let partial = next.join(".patina-backups-interrupted");
    fs::copy(&db, &stage)?;
    fs::create_dir(&partial)?;
    fs::write(partial.join("unverified.zip"), b"incomplete")?;
    fs::write(
        &location,
        serde_json::to_vec(
            &json!({"active":".","backups":backups,"pending":next,"staged":stage,"staged_backups":partial}),
        )?,
    )?;
    assert_eq!(prepare_database_for_startup(&profile)?, db);
    assert!(load_location(&profile)?.move_error.is_some());
    assert_eq!(fs::read(&db)?, source_before);
    assert_eq!(fs::read(backups.join("kept.zip"))?, b"original backup");
    assert_eq!(fs::read(partial.join("unverified.zip"))?, b"incomplete");
    schedule_storage_move(&profile, Some(&sibling))?;
    let moved = prepare_database_for_startup(&profile)?;
    assert_eq!(moved, next.join("patina.db"));
    assert_eq!(fs::read(next.join("backups/kept.zip"))?, b"original backup");
    let reopened = rt.block_on(open_database(&moved))?;
    rt.block_on(reopened.close());
    Ok(())
}

#[tokio::test]
async fn future_snapshot_can_be_previewed_but_cannot_replace_current_records() -> Result<(), Error>
{
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    let root = tempfile::tempdir()?;
    let fixture = include_bytes!("../../../../test-support/fixtures/patina-1.10.0.zip");
    let mut released = zip::ZipArchive::new(std::io::Cursor::new(fixture))?;
    let mut manifest: serde_json::Value =
        serde_json::from_reader(released.by_name("manifest.json")?)?;
    let future_db = root.path().join("future.db");
    std::io::copy(
        &mut released.by_name("database/patina.db")?,
        &mut fs::File::create(&future_db)?,
    )?;
    let future = open_database(&future_db).await?;
    uppercase_migration_table(&future).await?;
    let version: i64 = sqlx::query_scalar("SELECT MAX(version)+1 FROM _sqlx_migrations")
        .fetch_one(&future)
        .await?;
    sqlx::query("INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time) VALUES(?,'future',1,x'ff',0)")
        .bind(version).execute(&future).await?;
    let rows: Vec<(i64, String, Vec<u8>)> = sqlx::query_as(
        "SELECT version,description,checksum FROM _sqlx_migrations ORDER BY version",
    )
    .fetch_all(&future)
    .await?;
    let mut migrations = Sha256::new();
    for (version, name, checksum) in rows {
        migrations.update(version.to_le_bytes());
        for field in [name.as_bytes(), checksum.as_slice()] {
            migrations.update((field.len() as u64).to_le_bytes());
            migrations.update(field);
        }
    }
    future.close().await;
    let bytes = fs::read(future_db)?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    manifest["database"] = json!({"path":"database/patina.db","sizeBytes":bytes.len(),"sha256":digest,
        "migrationHead":version,"migrationFingerprint":format!("{:x}",migrations.finalize())});
    let manifest = serde_json::to_vec(&manifest)?;
    let checksums = serde_json::to_vec(&json!({"algorithm":"sha256","files":{
        "database/patina.db":digest,"manifest.json":format!("{:x}",Sha256::digest(&manifest))
    }}))?;
    let archive_path = root.path().join("future.zip");
    let mut archive = zip::ZipWriter::new(fs::File::create(&archive_path)?);
    for (name, contents) in [
        ("manifest.json", manifest),
        ("database/patina.db", bytes),
        ("checksums.json", checksums),
    ] {
        archive.start_file(name, SimpleFileOptions::default())?;
        archive.write_all(&contents)?;
    }
    archive.finish()?;

    let target = root.path().join("target.db");
    let pool = open_database(&target).await?;
    sqlx::query("INSERT INTO settings(key,value) VALUES('test_sentinel','keep')")
        .execute(&pool)
        .await?;
    let storage = StorageOperations::new(
        root.path(),
        &target,
        pool.clone(),
        RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    );
    let StorageReply::Restore(preview) = storage
        .request(R::PreviewRestore(archive_path.to_string_lossy().into()))
        .await?
    else {
        panic!("expected preview")
    };
    assert!(!preview.preview.restore_supported);
    assert_eq!(i64::from(preview.preview.schema_version), version);
    assert!(storage
        .request(R::Restore {
            hash: preview.preview.hash,
            replace: true
        })
        .await
        .is_err());
    let value: String = sqlx::query_scalar("SELECT value FROM settings WHERE key='test_sentinel'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(value, "keep");
    pool.close().await;
    Ok(())
}

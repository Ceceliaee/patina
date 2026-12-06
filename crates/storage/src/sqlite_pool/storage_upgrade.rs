use super::{bootstrap::open_single_connection_sqlite_pool, prepare_pool_schema};
use sqlx::{Executor, SqlitePool};
use std::path::{Path, PathBuf};
mod history;
mod receipt;

/// The desktop owns the profile lock and has not started its recorder yet.
pub async fn open_profile_database(path: &Path) -> Result<SqlitePool, String> {
    open_with_space_check(path, room_for_vacuum).await
}

async fn open_with_space_check(
    path: &Path,
    check_space: fn(&Path, u64) -> Result<bool, String>,
) -> Result<SqlitePool, String> {
    let pool = open_single_connection_sqlite_pool(path, true).await?;
    let old = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='sessions')
        AND NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='title_dictionary')",
    )
    .fetch_one(&pool)
    .await;
    let old = match old {
        Ok(old) => old,
        Err(error) => {
            pool.close().await;
            return Err(error.to_string());
        }
    };
    if !old {
        if let Err(error) = prepare_pool_schema(&pool, path).await {
            pool.close().await;
            return Err(error);
        }
        return Ok(pool);
    }
    pool.close().await;
    let pool = super::bootstrap::open_pool(path, false, true).await?;
    let result = upgrade_locked(&pool, path, check_space).await;
    pool.close().await;
    result?;
    open_single_connection_sqlite_pool(path, false).await
}

// Exclusive mode lasts until the dedicated connection closes after registration.
async fn upgrade_locked(
    pool: &SqlitePool,
    path: &Path,
    check_space: fn(&Path, u64) -> Result<bool, String>,
) -> Result<(), String> {
    let mut conn = pool.acquire().await.map_err(|e| e.to_string())?;
    super::ensure_supported_migration_version(&mut conn).await?;
    conn.execute("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;")
        .await
        .map_err(|e| format!("cannot lock database for upgrade: {e}"))?;
    if !check_space(path, database_bytes(&mut conn).await?)? {
        return Err("Insufficient disk space for the pre-upgrade snapshot and migration. The old database was retained.".into());
    }
    let (snapshot, created) = save_snapshot(&mut conn, path).await?;
    drop(conn);
    super::prepare_migration_history(pool).await?;
    super::bootstrap::migrate_before_storage_deduplication(pool).await?;
    let mut conn = pool.acquire().await.map_err(|e| e.to_string())?;
    let facts = history::History::layout(&mut conn, true)
        .await
        .map_err(|e| e.to_string())?;
    let original = facts.digest(&mut conn).await.map_err(|e| e.to_string())?;
    drop(conn);
    super::apply_and_validate_schema(pool, path)
        .await
        .map_err(|e| format!("{e}. Pre-upgrade snapshot: {}", snapshot.display()))?;
    let mut conn = pool.acquire().await.map_err(|e| e.to_string())?;
    if facts.digest(&mut conn).await.map_err(|e| e.to_string())? != original {
        return Err(format!(
            "activity history changed during migration; retained {}",
            snapshot.display()
        ));
    }
    drop(conn);
    let key = receipt::register(path, &snapshot, created)
        .map_err(|e| format!("register upgrade snapshot {}: {e}", snapshot.display()))?;
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("INSERT INTO storage_upgrade_cleanup(id,receipt) VALUES(1,?)")
        .bind(key)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    tx.execute("INSERT OR IGNORE INTO storage_compaction(id) VALUES(1)")
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())
}

async fn save_snapshot(
    conn: &mut sqlx::SqliteConnection,
    path: &Path,
) -> Result<(PathBuf, std::fs::File), String> {
    let parent = path
        .parent()
        .ok_or("upgrade snapshot requires a parent directory")?;
    let file = tempfile::Builder::new()
        .prefix("pre-storage-upgrade-")
        .suffix(".tmp")
        .tempfile_in(parent)
        .map_err(|e| format!("create upgrade snapshot: {e}"))?;
    sqlx::query("VACUUM INTO ?")
        .bind(file.path().to_str().ok_or("invalid snapshot path")?)
        .execute(conn)
        .await
        .map_err(|e| format!("create upgrade snapshot: {e}"))?;
    file.as_file()
        .sync_all()
        .map_err(|e| format!("sync upgrade snapshot: {e}"))?;
    let copy = open_single_connection_sqlite_pool(file.path(), false).await?;
    let check = sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
        .fetch_all(&copy)
        .await;
    copy.close().await;
    if check.map_err(|e| format!("verify upgrade snapshot: {e}"))? != ["ok"] {
        return Err("upgrade snapshot failed SQLite integrity check".into());
    }
    let saved = file.path().with_extension("sqlite");
    let created = file
        .persist_noclobber(&saved)
        .map_err(|e| format!("retain upgrade snapshot: {e}"))?;
    Ok((saved, created))
}

/// The host retains the profile lock until its views, recorder and jobs have stopped.
pub async fn compact_after_shutdown(pool: &SqlitePool, path: &Path) -> Result<bool, String> {
    let Ok(_guard) = super::maintenance::SQLITE_MAINTENANCE.try_lock() else {
        return Ok(false);
    };
    let Ok(conn) =
        tokio::time::timeout(std::time::Duration::from_millis(100), pool.acquire()).await
    else {
        return Ok(false);
    };
    let mut conn = conn.map_err(|e| e.to_string())?;
    let pending: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM storage_compaction)")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| e.to_string())?;
    let cleanup: Option<(String, bool)> =
        sqlx::query_as("SELECT receipt,blocked FROM storage_upgrade_cleanup WHERE id=1")
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| e.to_string())?;
    if cleanup.as_ref().is_some_and(|(_, blocked)| *blocked) {
        return Err("upgrade snapshot retained after history mismatch".into());
    }
    if !pending && cleanup.is_none() {
        return Ok(false);
    }
    let active: String =
        sqlx::query_scalar("SELECT file FROM pragma_database_list WHERE name='main'")
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| e.to_string())?;
    if !same_file::is_same_file(active, path).map_err(|e| e.to_string())? {
        return Err("compaction path differs from active profile".into());
    }
    let free: i64 = sqlx::query_scalar("PRAGMA freelist_count")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| e.to_string())?;
    if pending && free > 0 && !room_for_vacuum(path, database_bytes(&mut conn).await?)? {
        return Ok(false);
    }
    let owned = match cleanup {
        Some((key, _)) => receipt::prepare(path, &key)
            .map_err(|e| format!("verify upgrade snapshot ownership: {e}"))?,
        None => None,
    };
    let before = if owned.is_some() {
        Some(
            history::History::layout(&mut conn, false)
                .await
                .map_err(|e| e.to_string())?
                .digest(&mut conn)
                .await
                .map_err(|e| format!("read history before compaction: {e}"))?,
        )
    } else {
        None
    };
    if pending && free > 0 {
        conn.execute("VACUUM")
            .await
            .map_err(|e| format!("compact database: {e}"))?;
    }
    drop(conn);
    pool.execute("DELETE FROM storage_compaction")
        .await
        .map_err(|e| e.to_string())?;
    super::checkpoint_sqlite_pool(pool).await?;
    if let Some(before) = before {
        if history::reopen(path).await? != before {
            pool.execute("UPDATE storage_upgrade_cleanup SET blocked=1 WHERE id=1")
                .await
                .map_err(|e| e.to_string())?;
            return Err(
                "compacted history differs from the pre-compaction records; snapshot retained"
                    .into(),
            );
        }
    }
    pool.execute("DELETE FROM storage_upgrade_cleanup")
        .await
        .map_err(|e| e.to_string())?;
    super::checkpoint_sqlite_pool(pool).await?;
    // A crash after consuming the ticket can retain the snapshot. It cannot
    // grant a later run authority to delete a replacement at the same path.
    if let Some(owned) = owned {
        owned
            .retire()
            .map_err(|e| format!("retire upgrade snapshot: {e}"))?;
    }
    Ok(true)
}

async fn database_bytes(conn: &mut sqlx::SqliteConnection) -> Result<u64, String> {
    let bytes: i64 =
        sqlx::query_scalar("SELECT page_size*page_count FROM pragma_page_size,pragma_page_count")
            .fetch_one(conn)
            .await
            .map_err(|e| e.to_string())?;
    Ok(bytes as u64)
}

#[cfg(windows)]
fn room_for_vacuum(path: &Path, bytes: u64) -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDiskFreeSpaceExW};
    let dir: Vec<u16> = path
        .parent()
        .ok_or("database has no parent")?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let mut free = 0;
    // The terminated directory string and output variable span the call.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(dir.as_ptr()), Some(&mut free), None, None) }
        .map_err(|e| format!("inspect disk space before compaction: {e}"))?;
    Ok(free >= bytes.saturating_mul(2))
}

#[cfg(not(windows))]
fn room_for_vacuum(_: &Path, _: u64) -> Result<bool, String> {
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn insufficient_space_preserves_old_database_before_migration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let db = open_single_connection_sqlite_pool(&path, true)
            .await
            .unwrap();
        db.execute(
            "CREATE TABLE sessions(id INTEGER PRIMARY KEY); INSERT INTO sessions VALUES(42)",
        )
        .await
        .unwrap();
        db.close().await;
        let before = std::fs::read(&path).unwrap();
        let error = open_with_space_check(&path, |_, bytes| {
            assert!(bytes > 0);
            Ok(false)
        })
        .await
        .unwrap_err();
        assert!(error.contains("Insufficient disk space"));
        assert_eq!(std::fs::read(path).unwrap(), before);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

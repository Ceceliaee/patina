use super::{is_patina_database, load_location, location_file_path, source};
use crate::storage_path_safety::set_delete_pending;
use sqlx::Connection;
use std::{
    fs::File,
    io::{self, Read},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
    },
};

#[cfg(test)]
mod tests;

// Pin each name before inspecting SQLite or its location. No writes or renames during validation.
fn guard(path: &Path) -> io::Result<Option<File>> {
    let file = match File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The file owns the handle throughout the call.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }?;
    if !file.metadata()?.is_file()
        || info.nNumberOfLinks != 1
        || info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_READONLY).0 != 0
    {
        return Err(io::Error::other("Unsafe Patina data file"));
    }
    Ok(Some(file))
}

// SQLite may silently ignore a malformed sidecar when opening the recovery copy.
// Refuse non-empty files without the corresponding SQLite header.
fn check_sidecar(mut file: &File, name: &str) -> io::Result<()> {
    let len = file.metadata()?.len();
    if len == 0 {
        return Ok(());
    }
    let mut header = [0; 8];
    file.read_exact(&mut header)?;
    let matches = match name {
        "patina.db-wal" => len >= 32 && matches!(header, [0x37, 0x7f, 0x06, 0x82 | 0x83, ..]),
        "patina.db-shm" => len.is_multiple_of(32768) && header[..4] == 3007000u32.to_ne_bytes(),
        "patina.db-journal" => header == [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7],
        _ => false,
    };
    if !matches {
        return Err(io::Error::other("Unrecognized SQLite sidecar"));
    }
    Ok(())
}

/// Caller has verified the default profile and holds its instance lock. Never follow
/// a relocated database, run startup migrations or remove backups and other files.
pub fn remove_default_profile_data(profile: &Path) -> Result<(), String> {
    if !profile.ends_with("Patina") || profile.canonicalize().map_err(|e| e.to_string())? != profile
    {
        return Err("Expected the canonical default Patina profile".into());
    }
    let mut files = Vec::new();
    if let Some(pointer) = guard(&location_file_path(profile)).map_err(|e| e.to_string())? {
        let location = load_location(profile)?;
        if location.active != profile
            || location.pending.is_some()
            || location.staged.is_some()
            || location.staged_backups.is_some()
            || location.move_error.is_some()
            || location
                .backups
                .is_some_and(|p| p != profile.join("backups"))
        {
            return Err("Custom storage or an unfinished data move requires manual cleanup".into());
        }
        files.push(pointer);
    }
    let path = profile.join("patina.db");
    let database = guard(&path).map_err(|e| e.to_string())?;
    for name in ["patina.db-wal", "patina.db-shm", "patina.db-journal"] {
        if let Some(file) = guard(&profile.join(name)).map_err(|e| e.to_string())? {
            check_sidecar(&file, name).map_err(|e| e.to_string())?;
            files.push(file);
        }
    }
    let Some(mut database) = database else {
        return if files.is_empty() {
            Ok(())
        } else {
            Err("Incomplete Patina database".into())
        };
    };
    let mut header = [0; 16];
    database
        .read_exact(&mut header)
        .map_err(|e| e.to_string())?;
    if &header != b"SQLite format 3\0" {
        return Err("Unrecognized database file".into());
    }
    // Recover only a private copy when a journal or WAL exists, as for a storage move.
    let source = source::MigrationSource::open(&path).map_err(|e| e.to_string())?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?
        .block_on(async {
            let options = sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&source.database)
                .read_only(!source.is_private_copy())
                .immutable(!source.is_private_copy());
            let mut db = sqlx::SqliteConnection::connect_with(&options)
                .await
                .map_err(|e| e.to_string())?;
            // Wait for the SQLite worker to release the file even on a failed query.
            let verified = is_patina_database(&mut db).await;
            db.close().await.map_err(|e| e.to_string())?;
            if !verified? {
                return Err("Unrecognized Patina database".to_string());
            }
            Ok(())
        })?;
    drop(source);
    files.push(database);
    // Acquire DELETE access to the entire set before marking anything. Keep all
    // handles open so a later failure can cancel earlier dispositions.
    let handles = files
        .into_iter()
        .map(|file| source::retirement::prepare(file, Default::default()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for (index, file) in handles.iter().enumerate() {
        if let Err(error) = set_delete_pending(file, true) {
            for previous in &handles[..index] {
                let _ = set_delete_pending(previous, false);
            }
            return Err(error.to_string());
        }
    }
    Ok(())
}

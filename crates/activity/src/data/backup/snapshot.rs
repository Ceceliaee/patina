use crate::data::schema;
use crate::data::sqlite_pool::bootstrap::is_known_migration_prefix;
use crate::domain::backup::{BackupPreview, CURRENT_BACKUP_VERSION};
use patina_activity_model::backup::{MAX_ARCHIVE_BYTES, MAX_DATABASE_BYTES};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Pool, Row, Sqlite};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

use zip::read::ZipReadOptions;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[cfg(test)]
mod merge_tests;
mod restore;
#[cfg(test)]
mod widget_retirement_tests;

pub(crate) use restore::{merge_snapshot_backup, prepare_snapshot_backup};

pub(super) const SNAPSHOT_FORMAT: &str = "PatinaSQLiteSnapshot-1";
const MANIFEST_ENTRY: &str = "manifest.json";
const CHECKSUMS_ENTRY: &str = "checksums.json";
const DATABASE_ENTRY: &str = "database/patina.db";
const MAX_METADATA_BYTES: u64 = 256 * 1024;

fn check_compact_size(bytes: u64) -> Result<(), String> {
    if bytes > MAX_DATABASE_BYTES {
        return Err(format!("snapshot_size_limit:{bytes}"));
    }
    Ok(())
}

pub(crate) async fn validate_scheduled_snapshot(path: &Path) -> Result<(String, u64), String> {
    let extracted = extract_snapshot_archive(path, false).await?;
    if !extracted.preview.restore_supported {
        return Err("scheduled snapshot is not restorable by this app version".to_string());
    }
    drop(extracted);
    let size = std::fs::metadata(path)
        .map_err(|error| format!("failed to read scheduled backup metadata: {error}"))?
        .len();
    let hash = sha256_file(path)?;
    Ok((hash, size))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotManifest {
    format: String,
    product: String,
    created_at_ms: u64,
    app_version: String,
    database: SnapshotDatabaseManifest,
    restore: SnapshotRestoreManifest,
    counts: SnapshotCounts,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotDatabaseManifest {
    path: String,
    size_bytes: u64,
    sha256: String,
    migration_head: i64,
    migration_fingerprint: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotRestoreManifest {
    strategies: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
struct SnapshotCounts {
    anonymous_activity: usize,
    sessions: usize,
    title_samples: usize,
    import_batches: usize,
    import_exact_sessions: usize,
    import_time_buckets: usize,
    settings: usize,
    icon_cache: usize,
    web_favicon_cache: usize,
    web_activity_segments: usize,
    tool_reminders: usize,
    tool_pomodoro_runs: usize,
    tool_daily_stats: usize,
    #[serde(alias = "toolSoftwareReminderRules")]
    tool_activity_reminder_rules: usize,
    tool_activity_reminder_extensions: usize,
    #[serde(default)]
    tool_activity_reminder_states: usize,
    scheduled_backup_config: usize,
    scheduled_backup_runs: usize,
    scheduled_export_config: usize,
    scheduled_export_runs: usize,
}

#[derive(Debug, Serialize, Deserialize)]
struct SnapshotChecksums {
    algorithm: String,
    files: BTreeMap<String, String>,
}

pub(crate) struct ExtractedSnapshot {
    database_sha256: String,
    _work_dir: TempDir,
    pub(crate) db_path: PathBuf,
    pub(crate) preview: BackupPreview,
}

fn now_ms() -> u64 {
    crate::platform::clock::unix_timestamp_millis_u64()
}

pub(super) fn create_private_work_dir(parent: &Path, label: &str) -> Result<TempDir, String> {
    tempfile::Builder::new()
        .prefix(&format!(".{label}-"))
        .tempdir_in(parent)
        .map_err(|error| format!("failed to create backup work directory: {error}"))
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub(super) fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|error| format!("failed to open `{}` for hashing: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("failed to hash `{}`: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

async fn open_snapshot_pool(path: &Path, read_only: bool) -> Result<Pool<Sqlite>, String> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(read_only)
        .create_if_missing(false)
        .pragma("busy_timeout", "5000")
        .pragma("foreign_keys", "ON");
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|error| format!("failed to open backup sqlite snapshot: {error}"))
}

pub(super) async fn validate_sqlite(pool: &Pool<Sqlite>, full: bool) -> Result<(), String> {
    let pragma = if full {
        "PRAGMA integrity_check"
    } else {
        "PRAGMA quick_check"
    };
    let rows = sqlx::query(pragma)
        .fetch_all(pool)
        .await
        .map_err(|error| format!("failed to check backup sqlite integrity: {error}"))?;
    if rows.is_empty()
        || rows
            .iter()
            .any(|row| row.try_get::<String, _>(0).ok().as_deref() != Some("ok"))
    {
        return Err("backup sqlite integrity check failed".to_string());
    }

    let foreign_key_rows = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(pool)
        .await
        .map_err(|error| format!("failed to check backup sqlite foreign keys: {error}"))?;
    if !foreign_key_rows.is_empty() {
        return Err("backup sqlite foreign key check failed".to_string());
    }
    Ok(())
}

struct MigrationHistory {
    head: i64,
    fingerprint: String,
    supported: bool,
}

async fn migration_metadata(pool: &Pool<Sqlite>) -> Result<MigrationHistory, String> {
    let rows = sqlx::query_as::<_, (i64, String, Vec<u8>, bool)>(
        "SELECT version, description, checksum, success
         FROM _sqlx_migrations
         ORDER BY version ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("failed to inspect backup sqlite migrations: {error}"))?;
    if rows.is_empty() {
        return Err("backup sqlite migration history is missing".to_string());
    }
    let mut hasher = Sha256::new();
    let mut head = 0_i64;
    let supported = is_known_migration_prefix(&rows);
    for (version, description, checksum, success) in rows {
        if !success || version <= head {
            return Err("backup sqlite migration history is invalid".to_string());
        }
        head = version;
        hasher.update(version.to_le_bytes());
        hasher.update((description.len() as u64).to_le_bytes());
        hasher.update(description.as_bytes());
        hasher.update((checksum.len() as u64).to_le_bytes());
        hasher.update(&checksum);
    }
    Ok(MigrationHistory {
        head,
        fingerprint: format!("{:x}", hasher.finalize()),
        supported,
    })
}

fn current_migration_head() -> i64 {
    schema::tracker_migrations()
        .iter()
        .map(|migration| migration.version)
        .max()
        .unwrap_or_default()
}

async fn count_table(pool: &Pool<Sqlite>, table: &str) -> Result<usize, String> {
    let query = match table {
        "anonymous_activity" => "SELECT COUNT(*) FROM anonymous_activity",
        "sessions" => "SELECT COUNT(*) FROM sessions",
        "session_title_samples" => "SELECT COUNT(*) FROM session_title_samples",
        "import_batches" => "SELECT COUNT(*) FROM import_batches",
        "import_exact_sessions" => "SELECT COUNT(*) FROM import_exact_sessions",
        "import_time_buckets" => "SELECT COUNT(*) FROM import_time_buckets",
        "settings" => "SELECT COUNT(*) FROM settings",
        "icon_cache" => "SELECT COUNT(*) FROM icon_cache",
        "web_activity_segments" => "SELECT COUNT(*) FROM web_activity_segments",
        "web_favicon_cache" => "SELECT COUNT(*) FROM web_favicon_cache",
        "tool_reminders" => "SELECT COUNT(*) FROM tool_reminders",
        "tool_pomodoro_runs" => "SELECT COUNT(*) FROM tool_pomodoro_runs",
        "tool_daily_stats" => "SELECT COUNT(*) FROM tool_daily_stats",
        "tool_activity_reminder_rules" => "SELECT COUNT(*) FROM tool_activity_reminder_rules",
        "tool_activity_reminder_states" => "SELECT COUNT(*) FROM tool_activity_reminder_states",
        "tool_activity_reminder_extensions" => {
            "SELECT COUNT(*) FROM tool_activity_reminder_extensions"
        }
        "scheduled_backup_config" => "SELECT COUNT(*) FROM scheduled_backup_config",
        "scheduled_backup_runs" => "SELECT COUNT(*) FROM scheduled_backup_runs",
        "scheduled_export_config" => "SELECT COUNT(*) FROM scheduled_export_config",
        "scheduled_export_runs" => "SELECT COUNT(*) FROM scheduled_export_runs",
        _ => return Err(format!("unsupported backup count table `{table}`")),
    };
    let value: i64 = sqlx::query_scalar(query)
        .fetch_one(pool)
        .await
        .map_err(|error| format!("failed to count backup table `{table}`: {error}"))?;
    usize::try_from(value).map_err(|_| format!("invalid row count for `{table}`"))
}

async fn read_counts(pool: &Pool<Sqlite>) -> Result<SnapshotCounts, String> {
    Ok(SnapshotCounts {
        anonymous_activity: if crate::data::repositories::anonymous_activity::is_available(pool)
            .await
            .map_err(|error| error.to_string())?
        {
            count_table(pool, "anonymous_activity").await?
        } else {
            0
        },
        sessions: count_table(pool, "sessions").await?,
        title_samples: count_table(pool, "session_title_samples").await?,
        import_batches: count_table(pool, "import_batches").await?,
        import_exact_sessions: count_table(pool, "import_exact_sessions").await?,
        import_time_buckets: count_table(pool, "import_time_buckets").await?,
        settings: count_table(pool, "settings").await?,
        icon_cache: count_table(pool, "icon_cache").await?,
        web_activity_segments: count_table(pool, "web_activity_segments").await?,
        web_favicon_cache: count_table(pool, "web_favicon_cache").await?,
        tool_reminders: count_table(pool, "tool_reminders").await?,
        tool_pomodoro_runs: count_table(pool, "tool_pomodoro_runs").await?,
        tool_daily_stats: count_table(pool, "tool_daily_stats").await?,
        tool_activity_reminder_rules: count_table(pool, "tool_activity_reminder_rules").await?,
        tool_activity_reminder_states:
            if crate::data::schema_contracts::has_activity_reminder_enabled_schema(pool).await? {
                count_table(pool, "tool_activity_reminder_states").await?
            } else {
                0
            },
        tool_activity_reminder_extensions:
            if crate::data::schema_contracts::has_activity_reminder_extensions_schema(pool).await? {
                count_table(pool, "tool_activity_reminder_extensions").await?
            } else {
                0
            },
        scheduled_backup_config: count_table(pool, "scheduled_backup_config").await?,
        scheduled_backup_runs: count_table(pool, "scheduled_backup_runs").await?,
        scheduled_export_config: count_table(pool, "scheduled_export_config").await?,
        scheduled_export_runs: count_table(pool, "scheduled_export_runs").await?,
    })
}

pub(super) async fn validate_current_schema(pool: &Pool<Sqlite>) -> Result<(), String> {
    let history = migration_metadata(pool).await?;
    if history.head != current_migration_head()
        || !history.supported
        || !crate::data::schema_contracts::has_activity_lookup_indexes(pool).await?
        || !crate::data::schema_contracts::has_anonymous_live_segments(pool).await?
        || !crate::data::schema_contracts::has_blocked_window_titles(pool).await?
        || !crate::data::schema_contracts::has_domain_favicons(pool).await?
        || !crate::data::schema_contracts::has_title_dictionary(pool).await?
        || !crate::data::schema_contracts::has_csv_activity(pool).await?
        || !crate::data::schema_contracts::has_recorded_process_extensions(pool).await?
        || !crate::data::schema_contracts::has_web_activity_session_schema(pool).await?
        || !crate::data::schema_contracts::has_activity_reminder_enabled_schema(pool).await?
        || !crate::data::schema_contracts::has_reminder_identity_schema(pool).await?
        || !crate::data::schema_contracts::has_focus_history(pool).await?
        || !crate::data::schema_contracts::has_reminder_recurrence_schema(pool).await?
        || !crate::data::schema_contracts::has_activity_reminder_extensions_schema(pool).await?
    {
        return Err("restored sqlite snapshot did not reach the current schema".to_string());
    }
    read_counts(pool).await?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("validate restored associations: {e}"))?;
    let missing_identity: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tool_reminders r
        WHERE NOT EXISTS(SELECT 1 FROM tool_reminder_identities i WHERE i.reminder_id=r.id AND length(i.restore_key)>0))")
        .fetch_one(&mut *tx).await.map_err(|e| format!("verify restored reminder identities: {e}"))?;
    if missing_identity {
        return Err("restored timed reminder is missing its identity".into());
    }
    crate::data::repositories::app_links::validate_in_tx(&mut tx).await?;
    crate::data::repositories::web_links::migrate_legacy_web_grouping(&mut tx).await?;
    tx.commit()
        .await
        .map_err(|e| format!("finish restored association validation: {e}"))?;
    Ok(())
}

fn preview_from_manifest(manifest: &SnapshotManifest, supported: bool) -> BackupPreview {
    BackupPreview {
        hash: String::new(),
        format_kind: "sqlite_snapshot".to_string(),
        version: CURRENT_BACKUP_VERSION,
        exported_at_ms: manifest.created_at_ms,
        schema_version: u32::try_from(manifest.database.migration_head).unwrap_or_default(),
        app_version: manifest.app_version.clone(),
        restore_supported: supported,
        restore_message_key: if supported {
            "backup.restore.supported"
        } else {
            "backup.restore.schemaTooNew"
        }
        .to_string(),
        restore_message_args: Vec::new(),
        restore_message: if supported {
            "This backup can be restored by the current version."
        } else {
            "This backup was created with a newer database schema. Upgrade the app before restoring."
        }
        .to_string(),
        session_count: manifest.counts.sessions,
        title_sample_count: manifest.counts.title_samples,
        import_batch_count: manifest.counts.import_batches,
        import_exact_session_count: manifest.counts.import_exact_sessions,
        import_time_bucket_count: manifest.counts.import_time_buckets,
        setting_count: manifest.counts.settings,
        icon_cache_count: manifest.counts.icon_cache + manifest.counts.web_favicon_cache,
        web_activity_segment_count: manifest.counts.web_activity_segments,
        tool_reminder_count: manifest.counts.tool_reminders,
        tool_pomodoro_run_count: manifest.counts.tool_pomodoro_runs,
        tool_daily_stats_count: manifest.counts.tool_daily_stats,
        tool_activity_reminder_rule_count: manifest.counts.tool_activity_reminder_rules,
    }
}

async fn inspect_database_identity(path: &Path, full: bool) -> Result<MigrationHistory, String> {
    let pool = open_snapshot_pool(path, true).await?;
    let result = async {
        validate_sqlite(&pool, full).await?;
        migration_metadata(&pool).await
    }
    .await;
    pool.close().await;
    result
}

async fn inspect_current_database(
    path: &Path,
    full: bool,
) -> Result<(i64, String, SnapshotCounts), String> {
    let pool = open_snapshot_pool(path, true).await?;
    let result = async {
        validate_sqlite(&pool, full).await?;
        let history = migration_metadata(&pool).await?;
        let counts = read_counts(&pool).await?;
        Ok((history.head, history.fingerprint, counts))
    }
    .await;
    pool.close().await;
    result
}

async fn verify_extracted_database(
    path: &Path,
    manifest: &SnapshotManifest,
    full: bool,
) -> Result<bool, String> {
    let history = inspect_database_identity(path, full).await?;
    if history.head != manifest.database.migration_head
        || history.fingerprint != manifest.database.migration_fingerprint
    {
        return Err("snapshot database metadata does not match its manifest".to_string());
    }

    // Migration 35 only added indexes. Keep checking the same manifest
    // counts on v34 snapshots before previewing or migrating the database.
    if history.head == current_migration_head()
        || (history.supported && history.head >= schema::UPGRADE_CLEANUP_VERSION)
    {
        let pool = open_snapshot_pool(path, true).await?;
        let counts_result = read_counts(&pool).await;
        pool.close().await;
        if counts_result? != manifest.counts {
            return Err("snapshot database metadata does not match its manifest".to_string());
        }
    }
    Ok(history.supported)
}

#[cfg(target_os = "windows")]
fn publish_archive_atomically(replacement: &Path, target: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let target_wide = target
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let replacement_wide = replacement
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    unsafe {
        MoveFileExW(
            PCWSTR(replacement_wide.as_ptr()),
            PCWSTR(target_wide.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|error| format!("failed to atomically replace existing backup file: {error}"))
}

#[derive(Debug, PartialEq, Eq)]
enum CreateNewPublishError {
    AlreadyExists,
    Other(String),
}

#[cfg(target_os = "windows")]
fn publish_archive_create_new(
    replacement: &Path,
    target: &Path,
) -> Result<(), CreateNewPublishError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};

    let target_wide = target
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let replacement_wide = replacement
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    match unsafe {
        MoveFileExW(
            PCWSTR(replacement_wide.as_ptr()),
            PCWSTR(target_wide.as_ptr()),
            MOVEFILE_WRITE_THROUGH,
        )
    } {
        Ok(()) => Ok(()),
        Err(error) if (error.code().0 as u32 & 0xffff) == 183 => {
            Err(CreateNewPublishError::AlreadyExists)
        }
        Err(error) => Err(CreateNewPublishError::Other(format!(
            "failed to atomically publish new scheduled backup file: {error}"
        ))),
    }
}

#[cfg(not(target_os = "windows"))]
fn publish_archive_create_new(
    replacement: &Path,
    target: &Path,
) -> Result<(), CreateNewPublishError> {
    match fs::hard_link(replacement, target) {
        Ok(()) => {
            fs::remove_file(replacement).map_err(|error| {
                CreateNewPublishError::Other(format!(
                    "failed to finish publishing scheduled backup: {error}"
                ))
            })?;
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(CreateNewPublishError::AlreadyExists)
        }
        Err(error) => Err(CreateNewPublishError::Other(format!(
            "failed to atomically publish new scheduled backup file: {error}"
        ))),
    }
}

#[cfg(not(target_os = "windows"))]
fn publish_archive_atomically(replacement: &Path, target: &Path) -> Result<(), String> {
    fs::rename(replacement, target)
        .map_err(|error| format!("failed to publish snapshot backup: {error}"))
}

fn write_zip_entry<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(name, options)
        .map_err(|error| format!("failed to start snapshot archive entry `{name}`: {error}"))?;
    zip.write_all(bytes)
        .map_err(|error| format!("failed to write snapshot archive entry `{name}`: {error}"))
}

pub(crate) async fn write_snapshot_archive(
    pool: &Pool<Sqlite>,
    target: &Path,
    app_version: &str,
) -> Result<BackupPreview, String> {
    write_snapshot_archive_internal(pool, &[target.to_path_buf()], app_version, true)
        .await
        .map(|(_, preview)| preview)
}

pub(crate) async fn write_snapshot_archive_create_new(
    pool: &Pool<Sqlite>,
    targets: &[PathBuf],
    app_version: &str,
) -> Result<(PathBuf, BackupPreview), String> {
    if targets.is_empty() {
        return Err("scheduled backup requires at least one target candidate".to_string());
    }
    write_snapshot_archive_internal(pool, targets, app_version, false).await
}

async fn write_snapshot_archive_internal(
    pool: &Pool<Sqlite>,
    targets: &[PathBuf],
    app_version: &str,
    replace_existing: bool,
) -> Result<(PathBuf, BackupPreview), String> {
    let _timing = crate::data::sqlite_pool::diagnostics::start(
        crate::data::sqlite_pool::diagnostics::Phase::Backup,
    );
    let target = targets
        .first()
        .ok_or_else(|| "backup requires a target path".to_string())?;
    if target.file_name().is_none() || (replace_existing && target.is_dir()) {
        return Err("backup target must name a file".into());
    }
    let parent = target
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("failed to create backup target directory: {error}"))?;
    let work_dir = create_private_work_dir(parent, "patina-snapshot")?;
    let db_path = work_dir.path().join("patina.db");
    let archive_path = work_dir.path().join("backup.zip");
    sqlx::query("VACUUM INTO ?")
        .bind(db_path.to_string_lossy().to_string())
        .execute(pool)
        .await
        .map_err(|error| format!("failed to create consistent sqlite snapshot: {error}"))?;

    let size_bytes = fs::metadata(&db_path)
        .map_err(|error| format!("failed to read sqlite snapshot metadata: {error}"))?
        .len();
    check_compact_size(size_bytes)?;
    let (migration_head, migration_fingerprint, counts) =
        inspect_current_database(&db_path, true).await?;
    let database_sha256 = sha256_file(&db_path)?;
    let manifest = SnapshotManifest {
        format: SNAPSHOT_FORMAT.to_string(),
        product: "Patina".to_string(),
        created_at_ms: now_ms(),
        app_version: app_version.to_string(),
        database: SnapshotDatabaseManifest {
            path: DATABASE_ENTRY.to_string(),
            size_bytes,
            sha256: database_sha256.clone(),
            migration_head,
            migration_fingerprint,
        },
        restore: SnapshotRestoreManifest {
            strategies: vec!["replace".to_string(), "merge".to_string()],
        },
        counts,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| format!("failed to serialize snapshot manifest: {error}"))?;
    let mut checksum_files = BTreeMap::new();
    checksum_files.insert(MANIFEST_ENTRY.to_string(), sha256_bytes(&manifest_bytes));
    checksum_files.insert(DATABASE_ENTRY.to_string(), database_sha256);
    let checksum_bytes = serde_json::to_vec_pretty(&SnapshotChecksums {
        algorithm: "sha256".to_string(),
        files: checksum_files,
    })
    .map_err(|error| format!("failed to serialize snapshot checksums: {error}"))?;

    let archive_file = File::create(&archive_path)
        .map_err(|error| format!("failed to create snapshot archive: {error}"))?;
    let mut zip = ZipWriter::new(archive_file);
    write_zip_entry(&mut zip, MANIFEST_ENTRY, &manifest_bytes)?;
    zip.start_file(
        DATABASE_ENTRY,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .map_err(|error| format!("failed to start snapshot database entry: {error}"))?;
    let mut db_file =
        File::open(&db_path).map_err(|error| format!("failed to open sqlite snapshot: {error}"))?;
    std::io::copy(&mut db_file, &mut zip)
        .map_err(|error| format!("failed to archive sqlite snapshot: {error}"))?;
    drop(db_file);
    write_zip_entry(&mut zip, CHECKSUMS_ENTRY, &checksum_bytes)?;
    let archive_file = zip
        .finish()
        .map_err(|error| format!("failed to finish snapshot archive: {error}"))?;
    archive_file
        .sync_all()
        .map_err(|error| format!("failed to flush snapshot archive: {error}"))?;
    drop(archive_file);
    fs::remove_file(&db_path).map_err(|error| {
        format!("failed to remove compacted snapshot before verification: {error}")
    })?;

    let inspected = extract_snapshot_archive(&archive_path, false).await?;
    if !inspected.preview.restore_supported {
        return Err("generated sqlite snapshot is not restorable by this app version".to_string());
    }
    let preview = inspected.preview.clone();
    drop(inspected);
    if replace_existing {
        publish_archive_atomically(&archive_path, target)?;
        return Ok((target.clone(), preview));
    }

    for candidate in targets {
        match publish_archive_create_new(&archive_path, candidate) {
            Ok(()) => return Ok((candidate.clone(), preview)),
            Err(CreateNewPublishError::AlreadyExists) => continue,
            Err(CreateNewPublishError::Other(error)) => return Err(error),
        }
    }
    Err("all scheduled backup file names are already in use".to_string())
}

fn read_metadata_entry(archive: &mut ZipArchive<File>, name: &str) -> Result<Vec<u8>, String> {
    let entry = archive
        .by_name_with_options(name, ZipReadOptions::new().enforce_header_consistency(true))
        .map_err(|error| format!("snapshot archive is missing `{name}`: {error}"))?;
    if entry.size() > MAX_METADATA_BYTES {
        return Err(format!("snapshot metadata entry `{name}` is too large"));
    }
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry
        .take(MAX_METADATA_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("failed to read snapshot entry `{name}`: {error}"))?;
    if bytes.len() as u64 > MAX_METADATA_BYTES {
        return Err(format!("snapshot metadata entry `{name}` is too large"));
    }
    Ok(bytes)
}

pub(super) fn is_snapshot_archive(path: &Path) -> Result<bool, String> {
    let mut file = File::open(path)
        .map_err(|error| format!("failed to open backup file `{}`: {error}", path.display()))?;
    let mut magic = [0_u8; 2];
    if file.read_exact(&mut magic).is_err() || magic != *b"PK" {
        return Ok(false);
    }
    file.rewind()
        .map_err(|error| format!("failed to inspect backup file: {error}"))?;
    let mut archive = ZipArchive::new(file).map_err(|error| {
        format!(
            "failed to open backup archive `{}`: {error}",
            path.display()
        )
    })?;
    let manifest_bytes = match read_metadata_entry(&mut archive, MANIFEST_ENTRY) {
        Ok(bytes) => bytes,
        Err(_) => return Ok(false),
    };
    let value: serde_json::Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| format!("failed to parse backup manifest: {error}"))?;
    Ok(value.get("format").and_then(|value| value.as_str()) == Some(SNAPSHOT_FORMAT))
}

pub(super) async fn extract_snapshot_archive(
    backup_path: &Path,
    full_check: bool,
) -> Result<ExtractedSnapshot, String> {
    let parent = std::env::temp_dir();
    let work_dir = create_private_work_dir(&parent, "patina-restore")?;
    let db_path = work_dir.path().join("patina.db");
    let file = File::open(backup_path).map_err(|error| {
        format!(
            "failed to open backup file `{}`: {error}",
            backup_path.display()
        )
    })?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_ARCHIVE_BYTES {
        return Err("backup archive exceeds size limit".into());
    }
    let mut archive = ZipArchive::new(file).map_err(|error| {
        format!(
            "failed to open backup archive `{}`: {error}",
            backup_path.display()
        )
    })?;
    if archive.len() != 3 {
        return Err("snapshot archive has an unexpected file set".to_string());
    }
    let mut names = BTreeSet::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index_with_options(
                index,
                ZipReadOptions::new().enforce_header_consistency(true),
            )
            .map_err(|error| format!("failed to inspect snapshot archive: {error}"))?;
        let name = entry
            .name()
            .map_err(|error| format!("snapshot archive has an invalid path: {error}"))?
            .into_owned();
        if entry.enclosed_name().is_none() || !names.insert(name) {
            return Err("snapshot archive contains an unsafe or duplicate path".to_string());
        }
    }
    let expected = BTreeSet::from([
        MANIFEST_ENTRY.to_string(),
        CHECKSUMS_ENTRY.to_string(),
        DATABASE_ENTRY.to_string(),
    ]);
    if names != expected {
        return Err("snapshot archive has an unexpected file set".to_string());
    }
    let manifest_bytes = read_metadata_entry(&mut archive, MANIFEST_ENTRY)?;
    let checksum_bytes = read_metadata_entry(&mut archive, CHECKSUMS_ENTRY)?;
    let manifest: SnapshotManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| format!("failed to parse snapshot manifest: {error}"))?;
    let checksums: SnapshotChecksums = serde_json::from_slice(&checksum_bytes)
        .map_err(|error| format!("failed to parse snapshot checksums: {error}"))?;
    if manifest.format != SNAPSHOT_FORMAT
        || manifest.product != "Patina"
        || manifest.database.path != DATABASE_ENTRY
        || checksums.algorithm != "sha256"
        || manifest.restore.strategies != vec!["replace".to_string(), "merge".to_string()]
    {
        return Err("snapshot manifest is not supported".to_string());
    }
    let checksum_names = checksums.files.keys().cloned().collect::<BTreeSet<_>>();
    let expected_checksum_names =
        BTreeSet::from([MANIFEST_ENTRY.to_string(), DATABASE_ENTRY.to_string()]);
    if checksum_names != expected_checksum_names {
        return Err("snapshot checksum file set is invalid".to_string());
    }
    let expected_manifest = checksums
        .files
        .get(MANIFEST_ENTRY)
        .ok_or_else(|| "snapshot manifest checksum is missing".to_string())?;
    if expected_manifest != &sha256_bytes(&manifest_bytes) {
        return Err("snapshot manifest checksum mismatch".to_string());
    }
    let db_entry = archive
        .by_name(DATABASE_ENTRY)
        .map_err(|error| format!("snapshot database is missing: {error}"))?;
    if db_entry.size() == 0
        || db_entry.size() > MAX_DATABASE_BYTES
        || db_entry.size() != manifest.database.size_bytes
    {
        return Err("snapshot database size is invalid".to_string());
    }
    let mut output = File::create(&db_path)
        .map_err(|error| format!("failed to create extracted snapshot database: {error}"))?;
    let copied = std::io::copy(
        &mut db_entry.take(manifest.database.size_bytes + 1),
        &mut output,
    )
    .map_err(|error| format!("failed to extract snapshot database: {error}"))?;
    if copied != manifest.database.size_bytes || copied > MAX_DATABASE_BYTES {
        return Err("snapshot database extracted size is invalid".to_string());
    }
    output
        .sync_all()
        .map_err(|error| format!("failed to flush extracted snapshot database: {error}"))?;
    let digest = sha256_file(&db_path)?;
    let checksum_digest = checksums
        .files
        .get(DATABASE_ENTRY)
        .ok_or_else(|| "snapshot database checksum is missing".to_string())?;
    if digest != manifest.database.sha256 || &digest != checksum_digest {
        return Err("snapshot database checksum mismatch".to_string());
    }
    let supported = verify_extracted_database(&db_path, &manifest, full_check).await?;
    let preview = preview_from_manifest(&manifest, supported);
    Ok(ExtractedSnapshot {
        database_sha256: digest,
        _work_dir: work_dir,
        db_path,
        preview,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn compact_database_limit_includes_its_last_byte() {
        let limit = super::MAX_DATABASE_BYTES;
        assert!(super::check_compact_size(limit).is_ok());
        let error = super::check_compact_size(limit + 1).unwrap_err();
        assert_eq!(
            patina_activity_model::backup::oversized_snapshot_bytes(&error),
            Some(limit + 1)
        );
    }
    use super::*;
    use futures_util::FutureExt;
    use sqlx::Executor;
    use std::panic::AssertUnwindSafe;

    pub(super) struct SnapshotTestDirectory(pub(super) PathBuf);

    impl SnapshotTestDirectory {
        pub(super) fn new(label: &str) -> Self {
            let parent = std::env::temp_dir()
                .canonicalize()
                .expect("resolve temporary directory");
            Self(
                create_private_work_dir(&parent, label)
                    .expect("create test directory")
                    .keep(),
            )
        }
    }

    impl Drop for SnapshotTestDirectory {
        fn drop(&mut self) {
            let resolved = match self.0.canonicalize() {
                Ok(path) => path,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
                Err(error) => {
                    eprintln!("failed to resolve snapshot test directory for cleanup: {error}");
                    return;
                }
            };
            if resolved != self.0
                || resolved.parent() != std::env::temp_dir().canonicalize().ok().as_deref()
            {
                eprintln!(
                    "snapshot test directory moved outside its owned temporary path; retaining it"
                );
                return;
            }
            if let Err(error) = fs::remove_dir_all(resolved) {
                eprintln!("failed to clean snapshot test directory: {error}");
            }
        }
    }

    #[test]
    fn snapshot_format_is_explicit_and_not_the_legacy_format() {
        assert_eq!(SNAPSHOT_FORMAT, "PatinaSQLiteSnapshot-1");
        assert_ne!(SNAPSHOT_FORMAT, "PatinaBackup");
    }

    #[tokio::test]
    async fn snapshot_replace_preparation_rejects_failed_schedule_reset() {
        use futures_util::FutureExt;
        for table in ["scheduled_export_config", "scheduled_backup_config"] {
            let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
            let outcome = std::panic::AssertUnwindSafe(async {
                for migration in crate::data::schema::tracker_migrations() {
                    pool.execute(migration.sql).await.unwrap();
                }
                pool.execute("INSERT INTO scheduled_backup_config VALUES(1,1,'daily',NULL,0,'local','C:\\backup',NULL,1,'candidate-backup',0,0);
                    INSERT INTO scheduled_export_config VALUES(1,1,'daily',NULL,0,'C:\\export','csv','[]','candidate-export',0,0);").await.unwrap();
                pool.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE TRIGGER reject_reset BEFORE UPDATE ON {table} BEGIN SELECT RAISE(ABORT, 'restore reset denied'); END")))).await.unwrap();
                restore::prepare_snapshot_restore(&pool, 10000, crate::data::backup::RestoreStrategy::Merge).await.unwrap();
                let result = restore::prepare_snapshot_restore(&pool, 10000, crate::data::backup::RestoreStrategy::Replace).await;
                assert!(result.is_err(), "{table}: candidate accepted without disabling restored schedules");
                assert!(result.unwrap_err().contains("restore reset denied"));
                let enabled: (i64,i64) = sqlx::query_as("SELECT (SELECT enabled FROM scheduled_backup_config),(SELECT enabled FROM scheduled_export_config)")
                    .fetch_one(&pool).await.unwrap();
                assert_eq!(enabled, (1,1), "both resets must roll back together");
                pool.execute("DROP TRIGGER reject_reset").await.unwrap();
                pool.execute("UPDATE read_model_state SET state='ready'").await.unwrap();
                restore::prepare_snapshot_restore(&pool, 10000, crate::data::backup::RestoreStrategy::Replace).await.unwrap();
                let invalid: i64 = sqlx::query_scalar("SELECT count(*) FROM read_model_state WHERE state='invalid' AND last_error_code='database_restore'").fetch_one(&pool).await.unwrap();
                assert_eq!(invalid, 2);
                let enabled: (i64,i64) = sqlx::query_as("SELECT (SELECT enabled FROM scheduled_backup_config),(SELECT enabled FROM scheduled_export_config)")
                    .fetch_one(&pool).await.unwrap();
                assert_eq!(enabled, (0,0));
            }).catch_unwind().await;
            pool.close().await;
            if let Err(panic) = outcome {
                std::panic::resume_unwind(panic);
            }
        }
    }

    #[test]
    fn sha256_is_stable() {
        assert_eq!(
            sha256_bytes(b"patina"),
            "d94f56e94b0baa931ff993ad4fb39e4726e3ff182e889e8c9003cdd6e6b0b484"
        );
    }

    #[tokio::test]
    async fn windows_1_10_migration_checksum_survives_handoff_and_restore() {
        let root = tempfile::tempdir().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test-support/fixtures/patina-1.10.0.zip");
        let source = root.path().join("source.zip");
        fs::copy(fixture, &source).unwrap();
        let extracted = extract_snapshot_archive(&source, true).await.unwrap();
        let pool = open_snapshot_pool(&extracted.db_path, false).await.unwrap();
        let migration = schema::tracker_migrations()
            .into_iter()
            .find(|row| row.version == schema::FOCUS_HISTORY_VERSION)
            .unwrap();
        let crlf = sha2::Sha384::digest(migration.sql.replace('\n', "\r\n").as_bytes());
        sqlx::query("UPDATE _sqlx_migrations SET checksum=? WHERE version=?")
            .bind(crlf.as_slice())
            .bind(migration.version)
            .execute(&pool)
            .await
            .unwrap();

        let directory = extracted.db_path.parent().unwrap();
        crate::adopt_existing_database(directory, directory)
            .await
            .unwrap();
        let archive = root.path().join("windows.zip");
        assert!(
            write_snapshot_archive(&pool, &archive, "1.10.0")
                .await
                .unwrap()
                .restore_supported
        );
        let restored =
            prepare_snapshot_backup(&archive, crate::data::backup::RestoreStrategy::Replace)
                .await
                .unwrap();
        let restored_pool = open_snapshot_pool(&restored.db_path, true).await.unwrap();
        let duration: i64 = sqlx::query_scalar(
            "SELECT duration FROM sessions WHERE exe_name='fixture-released.exe'",
        )
        .fetch_one(&restored_pool)
        .await
        .unwrap();
        assert_eq!(duration, 60_000);
        restored_pool.close().await;

        sqlx::query("UPDATE _sqlx_migrations SET checksum=? WHERE version=1")
            .bind(crlf.as_slice())
            .execute(&pool)
            .await
            .unwrap();
        assert!(!migration_metadata(&pool).await.unwrap().supported);
        assert!(crate::adopt_existing_database(directory, directory)
            .await
            .is_err());
        pool.close().await;
    }

    #[tokio::test]
    async fn snapshot_archive_round_trips_a_consistent_database() {
        let work_dir = SnapshotTestDirectory::new("patina-snapshot-test");
        let db_path = work_dir.0.join("source.db");
        let archive_path = work_dir.0.join("backup.zip");
        let mut pools = Vec::new();
        // Keep the extracted directory alive until every registered SQLite pool has closed.
        let mut extracted = None;
        let outcome = AssertUnwindSafe(async {
            let pool = crate::data::sqlite_pool::open_single_connection_sqlite_pool(&db_path, true)
                .await
                .expect("open source database");
            pools.push(pool.clone());
            crate::data::sqlite_pool::prepare_pool_schema(&pool, &db_path)
                .await
                .expect("prepare source schema");
            sqlx::query("INSERT INTO settings (key, value) VALUES ('snapshot-test', 'preserved')")
                .execute(&pool)
                .await
                .expect("insert source row");
            sqlx::query(
                "INSERT INTO import_batches (
                id, imported_at, source_name, source_kind, source_fingerprint,
                exact_session_count, hour_bucket_count
             ) VALUES ('backup-batch', 1, 'external.csv', 'patina-csv', 'source', 1, 1)",
            )
            .execute(&pool)
            .await
            .expect("insert import batch");
            sqlx::query(
                "INSERT INTO import_exact_sessions (
                batch_id, fingerprint, app_name, exe_name, window_title,
                start_time, end_time, duration
             ) VALUES ('backup-batch', 'exact', 'External', 'external.exe', '', 10, 20, 10)",
            )
            .execute(&pool)
            .await
            .expect("insert external exact session");
            sqlx::query(
                "INSERT INTO import_time_buckets (
                batch_id, fingerprint, app_name, exe_name, bucket_start_time, duration
             ) VALUES ('backup-batch', 'bucket', 'External', 'external.exe', 0, 10)",
            )
            .execute(&pool)
            .await
            .expect("insert external hour bucket");
            crate::data::repositories::anonymous_activity::observe(&pool, 30, true)
                .await
                .unwrap();
            crate::data::repositories::anonymous_activity::seal(&pool, 60)
                .await
                .unwrap();
            let anonymous =
                crate::data::repositories::anonymous_activity::read_range(&pool, 0, 100)
                    .await
                    .unwrap();
            assert_eq!(read_counts(&pool).await.unwrap().anonymous_activity, 1);

            let preview = write_snapshot_archive(&pool, &archive_path, "test")
                .await
                .expect("write snapshot archive");
            assert_eq!(preview.format_kind, "sqlite_snapshot");
            assert_eq!(preview.setting_count, 1);
            assert_eq!(preview.import_batch_count, 1);
            assert_eq!(preview.import_exact_session_count, 1);
            assert_eq!(preview.import_time_bucket_count, 1);

            extracted = Some(
                extract_snapshot_archive(&archive_path, true)
                    .await
                    .expect("extract snapshot archive"),
            );
            let restored_pool = open_snapshot_pool(&extracted.as_ref().unwrap().db_path, true)
                .await
                .expect("open extracted database");
            pools.push(restored_pool.clone());
            let value: String =
                sqlx::query_scalar("SELECT value FROM settings WHERE key = 'snapshot-test'")
                    .fetch_one(&restored_pool)
                    .await
                    .expect("read extracted row");
            let external_counts: (i64, i64, i64) = sqlx::query_as(
                "SELECT
                (SELECT COUNT(*) FROM import_batches),
                (SELECT COUNT(*) FROM import_exact_sessions),
                (SELECT COUNT(*) FROM import_time_buckets)",
            )
            .fetch_one(&restored_pool)
            .await
            .expect("read extracted external rows");
            assert_eq!(value, "preserved");
            assert_eq!(external_counts, (1, 1, 1));
            assert_eq!(
                crate::data::repositories::anonymous_activity::read_range(&restored_pool, 0, 100)
                    .await
                    .unwrap(),
                anonymous
            );
        })
        .catch_unwind()
        .await;
        for pool in pools {
            pool.close().await;
        }
        drop(extracted);
        let cleanup = fs::remove_dir_all(&work_dir.0);
        drop(work_dir);
        if let Err(panic) = outcome {
            std::panic::resume_unwind(panic);
        }
        cleanup.expect("remove test directory");
    }

    async fn apply_migration_prefix(pool: &Pool<Sqlite>, head: i64) {
        use sqlx::migrate::{Migrate, Migration, MigrationType};

        let mut connection = pool.acquire().await.expect("acquire source connection");
        connection
            .ensure_migrations_table("_sqlx_migrations")
            .await
            .expect("create migration history");
        for migration in schema::tracker_migrations()
            .into_iter()
            .filter(|migration| migration.version <= head)
        {
            connection
                .apply(
                    "_sqlx_migrations",
                    &Migration::new(
                        migration.version,
                        migration.description.into(),
                        MigrationType::ReversibleUp,
                        sqlx::SqlStr::from_static(migration.sql),
                        false,
                    ),
                )
                .await
                .expect("apply supported migration");
        }
    }

    #[tokio::test]
    async fn snapshot_counts_are_checked_before_and_after_activity_lookup_indexes() {
        for head in [
            schema::UPGRADE_CLEANUP_VERSION,
            schema::ACTIVITY_LOOKUP_VERSION,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let pool = crate::data::sqlite_pool::open_single_connection_sqlite_pool(
                &dir.path().join("source.db"),
                true,
            )
            .await
            .unwrap();
            apply_migration_prefix(&pool, head).await;
            pool.execute(
                "INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration)
                VALUES ('Reader','reader.exe',10,30,20)",
            )
            .await
            .unwrap();
            let path = dir.path().join("backup.zip");
            write_snapshot_archive(&pool, &path, "test").await.unwrap();
            pool.close().await;
            let extracted = extract_snapshot_archive(&path, false).await.unwrap();
            assert!(extracted.preview.restore_supported);
            assert_eq!(i64::from(extracted.preview.schema_version), head);
            assert_eq!(extracted.preview.session_count, 1);
            let mut archive = ZipArchive::new(File::open(&path).unwrap()).unwrap();
            let mut manifest: SnapshotManifest =
                serde_json::from_slice(&read_metadata_entry(&mut archive, MANIFEST_ENTRY).unwrap())
                    .unwrap();
            manifest.counts.sessions = 0;
            for full in [false, true] {
                let error = verify_extracted_database(&extracted.db_path, &manifest, full)
                    .await
                    .unwrap_err();
                assert_eq!(
                    error,
                    "snapshot database metadata does not match its manifest"
                );
            }
        }
    }

    #[tokio::test]
    async fn older_migration_prefix_is_verified_before_current_table_counts() {
        let work_dir = SnapshotTestDirectory::new("patina-old-snapshot-test");
        let db_path = work_dir.0.join("old.db");
        let mut pools = Vec::new();
        let outcome = AssertUnwindSafe(async {
            let pool = crate::data::sqlite_pool::open_single_connection_sqlite_pool(&db_path, true)
                .await
                .expect("open source database");
            pools.push(pool.clone());
            let old_head = schema::WEB_ACTIVITY_SESSION_MIGRATION_VERSION - 1;
            apply_migration_prefix(&pool, old_head).await;
            let history = migration_metadata(&pool).await.expect("read old prefix");
            assert_eq!(history.head, old_head);
            assert!(history.supported);
            assert!(
                !crate::data::schema_contracts::has_web_activity_session_schema(&pool)
                    .await
                    .expect("old schema omits the current native web relation")
            );
            assert!(
                !crate::data::schema_contracts::has_session_range_index(&pool)
                    .await
                    .expect("old schema omits the later range index")
            );
            pool.execute(
                "INSERT INTO tool_timers(mode, accumulated_ms, status, created_at, updated_at)
                VALUES('stopwatch', 0, 'running', 1000, 1000);
                INSERT INTO tool_timer_laps(timer_id, lap_index, started_at, ended_at, duration_ms)
                VALUES(1, 1, 1000, 2000, 1000);",
            )
            .await
            .unwrap();
            pool.close().await;

            let manifest = SnapshotManifest {
                format: SNAPSHOT_FORMAT.to_string(),
                product: "Patina".to_string(),
                created_at_ms: now_ms(),
                app_version: "old".to_string(),
                database: SnapshotDatabaseManifest {
                    path: DATABASE_ENTRY.to_string(),
                    size_bytes: 1,
                    sha256: "0".repeat(64),
                    migration_head: old_head,
                    migration_fingerprint: history.fingerprint,
                },
                restore: SnapshotRestoreManifest {
                    strategies: vec!["replace".to_string(), "merge".to_string()],
                },
                counts: SnapshotCounts::default(),
            };

            assert!(verify_extracted_database(&db_path, &manifest, false)
                .await
                .expect("old schema prefix should reach migration"));

            let migration_pool =
                crate::data::sqlite_pool::open_single_connection_sqlite_pool(&db_path, false)
                    .await
                    .expect("open old schema for migration");
            pools.push(migration_pool.clone());
            crate::data::sqlite_pool::prepare_pool_schema(&migration_pool, &db_path)
                .await
                .expect("migrate old schema");
            validate_current_schema(&migration_pool)
                .await
                .expect("migrated schema should expose all current tables");
            assert!(
                crate::data::schema_contracts::has_retired_timer(&migration_pool)
                    .await
                    .unwrap()
            );
        })
        .catch_unwind()
        .await;
        for pool in pools {
            pool.close().await;
        }
        let cleanup = fs::remove_dir_all(&work_dir.0);
        drop(work_dir);
        if let Err(panic) = outcome {
            std::panic::resume_unwind(panic);
        }
        cleanup.expect("remove test directory");
    }

    #[test]
    fn publishing_over_an_existing_backup_keeps_the_target_path_valid() {
        let work_dir = SnapshotTestDirectory::new("patina-publish-test");
        let target = work_dir.0.join("backup.zip");
        let replacement = work_dir.0.join("replacement.zip");
        fs::write(&target, b"old").expect("write old backup");
        fs::write(&replacement, b"new").expect("write replacement backup");

        publish_archive_atomically(&replacement, &target).expect("replace backup atomically");

        assert_eq!(fs::read(&target).expect("read published backup"), b"new");
        assert!(!replacement.exists());
        fs::remove_dir_all(&work_dir.0).expect("remove test directory");
    }

    #[test]
    fn create_new_publish_never_overwrites_an_unknown_target() {
        let work_dir = SnapshotTestDirectory::new("patina-create-new-test");
        let target = work_dir.0.join("backup.zip");
        let replacement = work_dir.0.join("replacement.zip");
        fs::write(&target, b"unknown").expect("write unknown target");
        fs::write(&replacement, b"scheduled").expect("write replacement");

        assert_eq!(
            publish_archive_create_new(&replacement, &target),
            Err(CreateNewPublishError::AlreadyExists)
        );
        assert_eq!(fs::read(&target).expect("read target"), b"unknown");
        assert_eq!(
            fs::read(&replacement).expect("read retained replacement"),
            b"scheduled"
        );
        fs::remove_dir_all(&work_dir.0).expect("remove test directory");
    }

    #[test]
    fn non_zip_files_are_not_misclassified_as_snapshots() {
        let work_dir = SnapshotTestDirectory::new("patina-format-test");
        let path = work_dir.0.join("legacy.json");
        fs::write(&path, br#"{"version":1}"#).expect("write legacy file");
        assert!(!is_snapshot_archive(&path).expect("inspect legacy file"));
        fs::remove_dir_all(&work_dir.0).expect("remove test directory");
    }

    #[tokio::test]
    async fn snapshot_reader_rejects_traversal_entries_before_extraction() {
        let work_dir = SnapshotTestDirectory::new("patina-unsafe-zip-test");
        let path = work_dir.0.join("unsafe.zip");
        let file = File::create(&path).expect("create unsafe archive");
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        for name in ["../manifest.json", CHECKSUMS_ENTRY, DATABASE_ENTRY] {
            zip.start_file(name, options).expect("start unsafe entry");
            zip.write_all(b"invalid").expect("write unsafe entry");
        }
        zip.finish().expect("finish unsafe archive");

        let error = extract_snapshot_archive(&path, false)
            .await
            .err()
            .expect("unsafe archive must be rejected");
        assert!(error.contains("unsafe") || error.contains("unexpected file set"));
        fs::remove_dir_all(&work_dir.0).expect("remove test directory");
    }

    #[tokio::test]
    async fn snapshot_reader_rejects_inconsistent_local_header_names() {
        let work_dir = SnapshotTestDirectory::new("patina-header-consistency-test");
        let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        write_zip_entry(
            &mut zip,
            MANIFEST_ENTRY,
            br#"{"format":"PatinaSQLiteSnapshot-1"}"#,
        )
        .unwrap();
        write_zip_entry(&mut zip, CHECKSUMS_ENTRY, b"{}").unwrap();
        write_zip_entry(&mut zip, DATABASE_ENTRY, b"fixture").unwrap();
        let original = zip.finish().unwrap().into_inner();
        for name in [MANIFEST_ENTRY, CHECKSUMS_ENTRY, DATABASE_ENTRY] {
            let mut archive = ZipArchive::new(std::io::Cursor::new(&original)).unwrap();
            let offset = archive.by_name(name).unwrap().header_start() as usize;
            let mut bytes = original.clone();
            assert_eq!(&bytes[offset..offset + 4], b"PK\x03\x04");
            bytes[offset + 30] ^= 1;
            let path = work_dir.0.join("mismatched.zip");
            fs::write(&path, &bytes).unwrap();
            let error = extract_snapshot_archive(&path, false)
                .await
                .err()
                .expect("inconsistent headers must be rejected");
            assert!(error.contains("header inconsistency"), "{name}: {error}");
            if name == MANIFEST_ENTRY {
                assert!(!is_snapshot_archive(&path).unwrap());
            }
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[tokio::test]
    async fn snapshot_reader_rejects_duplicate_entries() {
        let work_dir = SnapshotTestDirectory::new("patina-duplicate-zip-test");
        let path = work_dir.0.join("duplicate.zip");
        let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        for name in [MANIFEST_ENTRY, "manifesu.json", DATABASE_ENTRY] {
            zip.start_file(name, options)
                .expect("start duplicate entry");
            zip.write_all(b"invalid").expect("write duplicate entry");
        }
        let mut bytes = zip.finish().expect("finish duplicate archive").into_inner();
        for index in 0..bytes.len().saturating_sub(b"manifesu.json".len()) {
            if &bytes[index..index + b"manifesu.json".len()] == b"manifesu.json" {
                bytes[index..index + b"manifest.json".len()].copy_from_slice(b"manifest.json");
            }
        }
        fs::write(&path, bytes).expect("write duplicate archive");

        let error = extract_snapshot_archive(&path, false)
            .await
            .err()
            .expect("duplicate archive must be rejected");
        let normalized = error.to_ascii_lowercase();
        assert!(
            normalized.contains("duplicate") || normalized.contains("unexpected file set"),
            "{error}"
        );
        fs::remove_dir_all(&work_dir.0).expect("remove test directory");
    }

    #[tokio::test]
    async fn snapshot_reader_enforces_metadata_database_limits_and_hashes() {
        let work_dir = SnapshotTestDirectory::new("patina-snapshot-limits-test");
        let database = b"small database fixture rejected before SQLite parsing";
        for case in [
            "manifest-limit",
            "checksums-limit",
            "database-limit",
            "manifest-hash",
            "database-hash",
        ] {
            let declared_size = if case == "database-limit" {
                MAX_DATABASE_BYTES + 1
            } else {
                database.len() as u64
            };
            let database_hash = if case == "database-hash" {
                "0".repeat(64)
            } else {
                sha256_bytes(database)
            };
            let manifest = SnapshotManifest {
                format: SNAPSHOT_FORMAT.into(),
                product: "Patina".into(),
                created_at_ms: 1,
                app_version: "test".into(),
                database: SnapshotDatabaseManifest {
                    path: DATABASE_ENTRY.into(),
                    size_bytes: declared_size,
                    sha256: database_hash.clone(),
                    migration_head: 0,
                    migration_fingerprint: "not reached".into(),
                },
                restore: SnapshotRestoreManifest {
                    strategies: vec!["replace".into(), "merge".into()],
                },
                counts: SnapshotCounts::default(),
            };
            let mut manifest_bytes = serde_json::to_vec(&manifest).unwrap();
            let checksums = SnapshotChecksums {
                algorithm: "sha256".into(),
                files: BTreeMap::from([
                    (
                        MANIFEST_ENTRY.into(),
                        if case == "manifest-hash" {
                            "0".repeat(64)
                        } else {
                            sha256_bytes(&manifest_bytes)
                        },
                    ),
                    (DATABASE_ENTRY.into(), database_hash),
                ]),
            };
            let mut checksum_bytes = serde_json::to_vec(&checksums).unwrap();
            if case == "manifest-limit" {
                manifest_bytes = vec![b' '; MAX_METADATA_BYTES as usize + 1];
            }
            if case == "checksums-limit" {
                checksum_bytes = vec![b' '; MAX_METADATA_BYTES as usize + 1];
            }
            let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
            write_zip_entry(&mut zip, MANIFEST_ENTRY, &manifest_bytes).unwrap();
            write_zip_entry(&mut zip, CHECKSUMS_ENTRY, &checksum_bytes).unwrap();
            write_zip_entry(&mut zip, DATABASE_ENTRY, database).unwrap();
            let mut bytes = zip.finish().unwrap().into_inner();
            if case == "database-limit" {
                // Keep both headers consistent while declaring an oversized database.
                let end = bytes.len() - 22;
                assert_eq!(&bytes[end..end + 4], b"PK\x05\x06");
                let mut cursor =
                    u32::from_le_bytes(bytes[end + 16..end + 20].try_into().unwrap()) as usize;
                let mut patched = 0;
                for _ in 0..3 {
                    assert_eq!(&bytes[cursor..cursor + 4], b"PK\x01\x02");
                    let name_len =
                        u16::from_le_bytes(bytes[cursor + 28..cursor + 30].try_into().unwrap())
                            as usize;
                    let extra_len =
                        u16::from_le_bytes(bytes[cursor + 30..cursor + 32].try_into().unwrap())
                            as usize;
                    let comment_len =
                        u16::from_le_bytes(bytes[cursor + 32..cursor + 34].try_into().unwrap())
                            as usize;
                    if &bytes[cursor + 46..cursor + 46 + name_len] == DATABASE_ENTRY.as_bytes() {
                        bytes[cursor + 24..cursor + 28]
                            .copy_from_slice(&(declared_size as u32).to_le_bytes());
                        let local =
                            u32::from_le_bytes(bytes[cursor + 42..cursor + 46].try_into().unwrap())
                                as usize;
                        assert_eq!(&bytes[local..local + 4], b"PK\x03\x04");
                        bytes[local + 22..local + 26]
                            .copy_from_slice(&(declared_size as u32).to_le_bytes());
                        patched += 1;
                    }
                    cursor += 46 + name_len + extra_len + comment_len;
                }
                assert_eq!(patched, 1);
                let mut inspected = ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
                assert_eq!(
                    inspected.by_name(DATABASE_ENTRY).unwrap().size(),
                    MAX_DATABASE_BYTES + 1
                );
                assert!(
                    bytes.len() < 4096,
                    "fixture must not allocate a large database"
                );
            }
            let path = work_dir.0.join(format!("{case}.zip"));
            fs::write(&path, bytes).unwrap();
            let error = extract_snapshot_archive(&path, false)
                .await
                .err()
                .expect("invalid snapshot must be rejected");
            let expected = match case {
                "manifest-limit" => "snapshot metadata entry `manifest.json` is too large",
                "checksums-limit" => "snapshot metadata entry `checksums.json` is too large",
                "database-limit" => "snapshot database size is invalid",
                "manifest-hash" => "snapshot manifest checksum mismatch",
                "database-hash" => "snapshot database checksum mismatch",
                _ => unreachable!(),
            };
            assert_eq!(error, expected, "{case}");
        }
        let path = work_dir.0.clone();
        drop(work_dir);
        assert!(!path.exists());
    }
}

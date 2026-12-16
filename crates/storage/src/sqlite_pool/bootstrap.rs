use crate::schema;
use futures_util::future::BoxFuture;
use sqlx::error::BoxDynError;
use sqlx::migrate::{Migration as SqlxMigration, MigrationSource, MigrationType, Migrator};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    Pool, Sqlite,
};
use std::path::Path;

pub async fn open_single_connection_sqlite_pool(
    db_path: &Path,
    create_if_missing: bool,
) -> Result<Pool<Sqlite>, String> {
    open_pool(db_path, create_if_missing, false).await
}

pub(super) async fn open_pool(
    db_path: &Path,
    create_if_missing: bool,
    retain_connection: bool,
) -> Result<Pool<Sqlite>, String> {
    let connect_options = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(create_if_missing)
        .pragma("busy_timeout", "5000")
        .pragma("foreign_keys", "ON");

    let options = SqlitePoolOptions::new().max_connections(1);
    let options = if retain_connection {
        options.max_lifetime(None).idle_timeout(None)
    } else {
        options
    };
    options
        .connect_with(connect_options)
        .await
        .map_err(|error| format!("failed to open sqlite db `{}`: {error}", db_path.display()))
}

#[derive(Debug)]
struct InlineMigrationList(Vec<schema::Migration>);

impl MigrationSource<'static> for InlineMigrationList {
    fn resolve(self) -> BoxFuture<'static, Result<Vec<SqlxMigration>, BoxDynError>> {
        Box::pin(async move {
            let mut migrations = Vec::new();
            for migration in self.0 {
                migrations.push(SqlxMigration::new(
                    migration.version,
                    migration.description.into(),
                    MigrationType::ReversibleUp,
                    sqlx::SqlStr::from_static(migration.sql),
                    false,
                ));
            }
            Ok(migrations)
        })
    }
}

pub fn expected_migration_metadata() -> Vec<(i64, &'static str, Vec<u8>)> {
    schema::tracker_migrations()
        .into_iter()
        .map(|migration| {
            let sqlx_migration = SqlxMigration::new(
                migration.version,
                migration.description.into(),
                MigrationType::ReversibleUp,
                sqlx::SqlStr::from_static(migration.sql),
                false,
            );
            (
                migration.version,
                migration.description,
                sqlx_migration.checksum.into_owned(),
            )
        })
        .collect()
}

pub fn is_known_migration_prefix(rows: &[(i64, String, Vec<u8>, bool)]) -> bool {
    // Windows checkouts of v1.10.0 could embed focus_history.sql with CRLF.
    const FOCUS_HISTORY_CRLF: [u8; 48] = [
        0x20, 0xc7, 0x2c, 0xb9, 0xaa, 0xbd, 0x8d, 0xe9, 0x22, 0x93, 0x13, 0xfa, 0xe9, 0xdb, 0x60,
        0x18, 0xaf, 0x2b, 0x19, 0x93, 0x46, 0xa3, 0xd9, 0x7b, 0x15, 0xc6, 0xe8, 0x92, 0xa8, 0x1b,
        0x4a, 0x7c, 0xc7, 0xf7, 0x82, 0xed, 0x92, 0xd7, 0xe6, 0x2c, 0xe3, 0xd1, 0xcc, 0x4a, 0x03,
        0x6e, 0x31, 0x10,
    ];
    let expected = expected_migration_metadata();
    !rows.is_empty()
        && rows.len() <= expected.len()
        && rows.iter().zip(expected).all(
            |((version, description, checksum, success), (v, d, canonical))| {
                *success
                    && *version == v
                    && description == d
                    && (*checksum == canonical
                        || (v == schema::FOCUS_HISTORY_VERSION
                            && checksum.as_slice() == FOCUS_HISTORY_CRLF))
            },
        )
}

async fn migrator() -> Result<Migrator, String> {
    Migrator::new(InlineMigrationList(schema::tracker_migrations()))
        .await
        .map_err(|error| format!("failed to prepare sqlite migrations: {error}"))
}

pub(super) async fn migrate_before_storage_deduplication(
    pool: &Pool<Sqlite>,
) -> Result<(), String> {
    migrator()
        .await?
        .run_to(schema::CSV_ACTIVITY_VERSION, pool)
        .await
        .map_err(|e| e.to_string())
}

pub async fn run_current_migrations(pool: &Pool<Sqlite>) -> Result<(), String> {
    let migrator = migrator().await?;
    // Repair can truncate the migration ledger before an older damaged index.
    // Replay the older migrations first, then adopt the verified storage layout.
    if crate::schema_contracts::has_domain_favicons(pool).await?
        && super::table_exists(pool, "_sqlx_migrations").await?
        && sqlx::query_scalar::<_, bool>(
            "SELECT NOT EXISTS(SELECT 1 FROM _sqlx_migrations WHERE version=32)",
        )
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?
    {
        migrator
            .run_to(schema::CSV_ACTIVITY_VERSION, pool)
            .await
            .map_err(|e| e.to_string())?;
        let version = if crate::schema_contracts::has_title_dictionary(pool).await? {
            schema::TITLE_DICTIONARY_VERSION
        } else {
            schema::DOMAIN_FAVICONS_VERSION
        };
        migrator
            .skip(pool, Some(version))
            .await
            .map_err(|e| e.to_string())?;
    }
    migrator
        .run(pool)
        .await
        .map_err(|error| format!("failed to run sqlite migrations: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Executor;

    #[tokio::test]
    async fn activity_lookup_upgrade_preserves_facts_and_repairs_a_missing_index() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        migrator()
            .await
            .unwrap()
            .run_to(schema::UPGRADE_CLEANUP_VERSION, &pool)
            .await
            .unwrap();
        pool.execute(
            "INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration)
            VALUES ('Before', 'Old.EXE', 10, 30, 20)",
        )
        .await
        .unwrap();
        assert!(!crate::schema_contracts::has_activity_lookup_indexes(&pool)
            .await
            .unwrap());
        for _ in 0..2 {
            super::super::prepare_pool_schema(&pool, Path::new(":memory:"))
                .await
                .unwrap();
            assert!(crate::schema_contracts::has_activity_lookup_indexes(&pool)
                .await
                .unwrap());
            let saved: (String, String, i64) =
                sqlx::query_as("SELECT app_name,exe_name,duration FROM sessions")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(saved, ("Before".into(), "Old.EXE".into(), 20));
            pool.execute("DROP INDEX idx_sessions_identity")
                .await
                .unwrap();
        }
        pool.execute(
            "CREATE INDEX idx_sessions_identity ON sessions(exe_name COLLATE NOCASE,app_name)",
        )
        .await
        .unwrap();
        assert!(!crate::schema_contracts::has_activity_lookup_indexes(&pool)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn title_rule_upgrade_keeps_history_and_rules_are_exact_per_application() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let old = schema::tracker_migrations()
            .into_iter()
            .filter(|m| m.version < schema::BLOCKED_WINDOW_TITLES_VERSION)
            .collect();
        Migrator::new(InlineMigrationList(old))
            .await
            .unwrap()
            .run(&pool)
            .await
            .unwrap();
        pool.execute(
            "INSERT INTO sessions(app_name,exe_name,window_title,start_time,end_time,duration)
            VALUES('Editor','editor.exe','Notes',0,20,20)",
        )
        .await
        .unwrap();
        super::super::prepare_pool_schema(&pool, Path::new(":memory:"))
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM blocked_window_titles")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
        let rules = "INSERT OR IGNORE INTO blocked_window_titles(app,title) VALUES
            ('editor.exe','Notes'),('editor.exe','notes'),('other.exe','Notes'),('editor.exe','Notes')";
        pool.execute(rules).await.unwrap();
        super::super::prepare_pool_schema(&pool, Path::new(":memory:"))
            .await
            .unwrap();
        let result:(String,i64,i64) = sqlx::query_as("SELECT window_title,duration,(SELECT count(*) FROM blocked_window_titles) FROM sessions").fetch_one(&pool).await.unwrap();
        assert_eq!(result, ("Notes".into(), 20, 3));
    }

    #[tokio::test]
    async fn migration_29_never_assigns_live_ownership_to_existing_anonymous_facts() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let prefix = schema::tracker_migrations()
            .into_iter()
            .filter(|m| m.version < schema::ANONYMOUS_LIVE_SEGMENTS_VERSION)
            .collect();
        Migrator::new(InlineMigrationList(prefix))
            .await
            .unwrap()
            .run(&pool)
            .await
            .unwrap();
        pool.execute(
            "INSERT INTO anonymous_activity(id,start_time,end_time,observed_until,is_web)
            VALUES ('archived',0,10,10,0),('interrupted',10,NULL,13,1)",
        )
        .await
        .unwrap();
        for _ in 0..2 {
            super::super::prepare_pool_schema(&pool, Path::new(":memory:"))
                .await
                .unwrap();
            let owners: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM anonymous_activity_live_segments")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            let rows: Vec<(String, Option<i64>, i64)> = sqlx::query_as(
                "SELECT id,end_time,observed_until FROM anonymous_activity ORDER BY start_time",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(owners, 0);
            assert_eq!(
                rows,
                [
                    ("archived".into(), Some(10), 10),
                    ("interrupted".into(), None, 13)
                ]
            );
            assert!(crate::schema_contracts::has_anonymous_live_segments(&pool)
                .await
                .unwrap());
        }
    }

    #[tokio::test]
    async fn upgrade_preserves_recorded_names_and_invalidates_distinct_catalog_keys() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let old = schema::tracker_migrations()
            .into_iter()
            .filter(|m| m.version < schema::RECORDED_PROCESS_EXTENSIONS_VERSION)
            .collect();
        Migrator::new(InlineMigrationList(old))
            .await
            .unwrap()
            .run(&pool)
            .await
            .unwrap();
        pool.execute("INSERT INTO sessions(exe_name, app_name, start_time, end_time, duration)
            VALUES('player.bin', 'Player', 0, 1000, 1000);
            INSERT INTO settings(key,value) VALUES('__app_override::player.bin','{\"category\":\"game\"}')").await.unwrap();
        let dirty = || {
            sqlx::query_scalar::<_, String>(
                "SELECT app_key FROM app_catalog_dirty_keys ORDER BY app_key",
            )
            .fetch_all(&pool)
        };
        assert_eq!(dirty().await.unwrap(), ["player.bin.exe"]);

        super::super::prepare_pool_schema(&pool, Path::new(":memory:"))
            .await
            .unwrap();
        let category: String = sqlx::query_scalar(
            "SELECT json_extract(value, '$.category') FROM settings
            WHERE key = '__app_override::' || (SELECT exe_name FROM sessions)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(category, "game");
        pool.execute(
            "DELETE FROM app_catalog_dirty_keys;
            UPDATE sessions SET exe_name='player.bin.exe' WHERE exe_name='player.bin'",
        )
        .await
        .unwrap();
        assert_eq!(dirty().await.unwrap(), ["player.bin", "player.bin.exe"]);
    }
}

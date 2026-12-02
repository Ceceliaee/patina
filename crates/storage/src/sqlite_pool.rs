use crate::{schema, schema_contracts};
#[cfg(test)]
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::{Pool, Row, Sqlite};
use std::path::Path;
pub mod bootstrap;
pub mod diagnostics;
pub mod maintenance;
use bootstrap::run_current_migrations;
pub use bootstrap::{expected_migration_metadata, open_single_connection_sqlite_pool};
pub use maintenance::checkpoint_sqlite_pool;
#[cfg(test)]
mod widget_retirement_tests;
const VALIDATED_SCHEMA_MIGRATION_HEAD: i64 = schema::ANONYMOUS_LIVE_SEGMENTS_VERSION;
mod activity_read_model_schema;
pub mod import_schema;
pub use activity_read_model_schema::has_activity_read_models_schema;
use import_schema::{has_import_data_schema, has_import_data_v6_schema};
pub use maintenance::QUERY_STATISTICS_OPTIMIZE_MASK;
pub async fn prepare_pool_schema(pool: &Pool<Sqlite>, db_path: &Path) -> Result<(), String> {
    validate_schema_inspection_coverage()?;
    {
        let mut connection = pool.acquire().await.map_err(|error| error.to_string())?;
        ensure_supported_migration_version(&mut connection).await?;
    }

    if repair_legacy_schema_before_baseline_normalization(pool).await? {
        eprintln!("[sql] repaired legacy sqlite schema before baseline normalization");
    }

    if normalize_current_baseline_migration_history_for_pool(pool).await? {
        eprintln!("[sql] normalized sqlite migration history to the current schema");
    }

    run_current_migrations(pool).await?;

    if normalize_current_baseline_migration_history_for_pool(pool).await? {
        eprintln!("[sql] normalized sqlite migration history to the current schema");
    }

    if !has_current_schema(pool).await? {
        return Err(format!(
            "sqlite schema validation failed for `{}`",
            db_path.display()
        ));
    }

    // Apply to restored database copies as well as local profiles. A current value wins
    // when both spellings are present, and the old row is renamed in the same statement.
    sqlx::query(
        "UPDATE OR REPLACE settings AS old
         SET key = '__ui_' || substr(old.key, 8),
             value = coalesce((SELECT current.value FROM settings AS current
                               WHERE current.key = '__ui_' || substr(old.key, 8)), old.value)
         WHERE old.key IN ('__gpui_main_section', '__gpui_data_detailed', '__gpui_data_kind',
             '__gpui_sidebar_labels', '__gpui_history_modes', '__gpui_detail_zoom_hours',
             '__gpui_history_zoom_hours', '__gpui_detail_min_secs')",
    )
    .execute(pool)
    .await
    .map_err(|error| format!("failed to migrate desktop preferences: {error}"))?;
    Ok(())
}

fn validate_schema_inspection_coverage() -> Result<(), String> {
    let registered_head = schema::tracker_migrations()
        .iter()
        .map(|migration| migration.version)
        .max()
        .unwrap_or_default();
    if registered_head != VALIDATED_SCHEMA_MIGRATION_HEAD {
        return Err(format!(
            "sqlite schema inspection covers migration head {VALIDATED_SCHEMA_MIGRATION_HEAD}, but registered head is {registered_head}"
        ));
    }
    Ok(())
}

pub(crate) async fn ensure_supported_migration_version(
    connection: &mut sqlx::SqliteConnection,
) -> Result<(), String> {
    let has_history: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = '_sqlx_migrations' COLLATE NOCASE)",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(|error| format!("failed to inspect database migration history: {error}"))?;
    if has_history {
        let head: Option<i64> = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
            .fetch_one(connection)
            .await
            .map_err(|error| format!("failed to read database migration version: {error}"))?;
        if let Some(version) = head.filter(|v| *v > VALIDATED_SCHEMA_MIGRATION_HEAD) {
            return Err(format!("Database migration {version} exceeds the supported version {VALIDATED_SCHEMA_MIGRATION_HEAD}. Open it with the newer Patina version, or restore a backup made before upgrading in a separate profile."));
        }
    }
    Ok(())
}

async fn table_exists(pool: &Pool<Sqlite>, table_name: &str) -> Result<bool, String> {
    sqlx::query("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ? LIMIT 1")
        .bind(table_name)
        .fetch_optional(pool)
        .await
        .map(|row| row.is_some())
        .map_err(|error| format!("failed to inspect sqlite table `{table_name}`: {error}"))
}

async fn table_has_columns(
    pool: &Pool<Sqlite>,
    table_name: &str,
    required_columns: &[&str],
) -> Result<bool, String> {
    let pragma = match table_name {
        "sessions" => "PRAGMA table_info(sessions)",
        "session_title_samples" => "PRAGMA table_info(session_title_samples)",
        "settings" => "PRAGMA table_info(settings)",
        "icon_cache" => "PRAGMA table_info(icon_cache)",
        "tool_reminders" => "PRAGMA table_info(tool_reminders)",
        "tool_pomodoro_runs" => "PRAGMA table_info(tool_pomodoro_runs)",
        "tool_daily_stats" => "PRAGMA table_info(tool_daily_stats)",
        "tool_software_reminder_rules" => "PRAGMA table_info(tool_software_reminder_rules)",
        "web_activity_segments" => "PRAGMA table_info(web_activity_segments)",
        "web_favicon_cache" => "PRAGMA table_info(web_favicon_cache)",
        "read_model_revision" => "PRAGMA table_info(read_model_revision)",
        "read_model_state" => "PRAGMA table_info(read_model_state)",
        "activity_summary_dirty_ranges" => "PRAGMA table_info(activity_summary_dirty_ranges)",
        "app_catalog_dirty_keys" => "PRAGMA table_info(app_catalog_dirty_keys)",
        "recorded_app_catalog" => "PRAGMA table_info(recorded_app_catalog)",
        "activity_hourly_effective" => "PRAGMA table_info(activity_hourly_effective)",
        _ => {
            return Err(format!(
                "unsupported schema inspection table `{table_name}`"
            ))
        }
    };

    let rows = sqlx::query(pragma).fetch_all(pool).await.map_err(|error| {
        format!("failed to inspect sqlite table `{table_name}` columns: {error}")
    })?;
    let columns = rows
        .iter()
        .map(|row| row.get::<String, _>("name"))
        .collect::<Vec<_>>();

    Ok(required_columns
        .iter()
        .all(|required| columns.iter().any(|column| column == required)))
}

async fn sessions_has_column(pool: &Pool<Sqlite>, column_name: &str) -> Result<bool, String> {
    table_has_columns(pool, "sessions", &[column_name]).await
}

async fn sessions_has_index(pool: &Pool<Sqlite>, index_name: &str) -> Result<bool, String> {
    table_has_index(pool, "sessions", index_name).await
}

async fn table_has_index(
    pool: &Pool<Sqlite>,
    table_name: &str,
    index_name: &str,
) -> Result<bool, String> {
    let pragma = match table_name {
        "sessions" => "PRAGMA index_list(sessions)",
        "session_title_samples" => "PRAGMA index_list(session_title_samples)",
        "tool_reminders" => "PRAGMA index_list(tool_reminders)",
        "tool_pomodoro_runs" => "PRAGMA index_list(tool_pomodoro_runs)",
        "tool_daily_stats" => "PRAGMA index_list(tool_daily_stats)",
        "tool_software_reminder_rules" => "PRAGMA index_list(tool_software_reminder_rules)",
        "web_activity_segments" => "PRAGMA index_list(web_activity_segments)",
        "activity_summary_dirty_ranges" => "PRAGMA index_list(activity_summary_dirty_ranges)",
        "app_catalog_dirty_keys" => "PRAGMA index_list(app_catalog_dirty_keys)",
        "recorded_app_catalog" => "PRAGMA index_list(recorded_app_catalog)",
        "activity_hourly_effective" => "PRAGMA index_list(activity_hourly_effective)",
        _ => return Err(format!("unsupported index inspection table `{table_name}`")),
    };

    let rows = sqlx::query(pragma)
        .fetch_all(pool)
        .await
        .map_err(|error| format!("failed to inspect {table_name} indexes: {error}"))?;

    Ok(rows
        .iter()
        .any(|row| row.get::<String, _>("name") == index_name))
}

async fn ensure_sessions_continuity_group_start_time(pool: &Pool<Sqlite>) -> Result<bool, String> {
    if sessions_has_column(pool, "continuity_group_start_time").await? {
        return Ok(false);
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("failed to start sqlite legacy schema repair: {error}"))?;

    sqlx::query("ALTER TABLE sessions ADD COLUMN continuity_group_start_time INTEGER")
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            format!(
                "failed to add sessions.continuity_group_start_time during schema repair: {error}"
            )
        })?;
    sqlx::query(
        "UPDATE sessions
         SET continuity_group_start_time = start_time
         WHERE continuity_group_start_time IS NULL",
    )
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        format!(
            "failed to backfill sessions.continuity_group_start_time during schema repair: {error}"
        )
    })?;

    tx.commit()
        .await
        .map_err(|error| format!("failed to commit sqlite legacy schema repair: {error}"))?;

    Ok(true)
}

async fn ensure_current_indexes(pool: &Pool<Sqlite>) -> Result<bool, String> {
    let mut changed = false;

    if !sessions_has_index(pool, "idx_sessions_date").await? {
        sqlx::query("CREATE INDEX IF NOT EXISTS idx_sessions_date ON sessions(start_time)")
            .execute(pool)
            .await
            .map_err(|error| format!("failed to create sessions date index: {error}"))?;
        changed = true;
    }

    if !sessions_has_index(pool, "idx_sessions_single_active").await? {
        sqlx::query(
            "UPDATE sessions
             SET end_time = start_time,
                 duration = 0
             WHERE end_time IS NULL
               AND id NOT IN (
                 SELECT id
                 FROM sessions
                 WHERE end_time IS NULL
                 ORDER BY start_time DESC, id DESC
                 LIMIT 1
               )",
        )
        .execute(pool)
        .await
        .map_err(|error| {
            format!("failed to seal duplicate active sessions before index repair: {error}")
        })?;
        sqlx::query(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_single_active
             ON sessions((1))
             WHERE end_time IS NULL",
        )
        .execute(pool)
        .await
        .map_err(|error| format!("failed to create single active session index: {error}"))?;
        changed = true;
    }

    Ok(changed)
}

async fn ensure_session_title_samples_schema(pool: &Pool<Sqlite>) -> Result<bool, String> {
    let mut changed = false;

    if !table_exists(pool, "session_title_samples").await? {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS session_title_samples (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id INTEGER NOT NULL,
                title TEXT NOT NULL,
                start_time INTEGER NOT NULL,
                end_time INTEGER,
                FOREIGN KEY(session_id) REFERENCES sessions(id) ON DELETE CASCADE
            )",
        )
        .execute(pool)
        .await
        .map_err(|error| format!("failed to create session_title_samples table: {error}"))?;
        changed = true;
    }

    if !table_has_index(
        pool,
        "session_title_samples",
        "idx_session_title_samples_session_time",
    )
    .await?
    {
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_session_title_samples_session_time
             ON session_title_samples(session_id, start_time)",
        )
        .execute(pool)
        .await
        .map_err(|error| {
            format!("failed to create session_title_samples session/time index: {error}")
        })?;
        changed = true;
    }

    if !table_has_index(
        pool,
        "session_title_samples",
        "idx_session_title_samples_time",
    )
    .await?
    {
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_session_title_samples_time
             ON session_title_samples(start_time, end_time)",
        )
        .execute(pool)
        .await
        .map_err(|error| format!("failed to create session_title_samples time index: {error}"))?;
        changed = true;
    }

    Ok(changed)
}

async fn repair_legacy_schema_before_baseline_normalization(
    pool: &Pool<Sqlite>,
) -> Result<bool, String> {
    if !table_exists(pool, "sessions").await? {
        return Ok(false);
    }

    let mut changed = ensure_sessions_continuity_group_start_time(pool).await?;
    changed = ensure_session_title_samples_schema(pool).await? || changed;
    // Only the known earlier definition is repairable; unknown indexes still fail validation.
    const LEGACY_TARGET_INDEX: &str =
        "CREATE UNIQUE INDEX idx_tool_activity_reminder_rules_unique_target
        ON tool_activity_reminder_rules(target_kind, CASE target_kind
            WHEN 'app' THEN CASE WHEN NULLIF(TRIM(exe_name), '') IS NOT NULL
                THEN 'exe:' || LOWER(TRIM(exe_name)) ELSE 'name:' || LOWER(TRIM(app_name)) END
            WHEN 'category' THEN TRIM(category_id)
            WHEN 'web' THEN LOWER(TRIM(TRIM(normalized_domain), '.'))
        END) WHERE disabled_at IS NULL";
    if schema_contracts::activity_target_index_matches(pool, LEGACY_TARGET_INDEX).await? {
        let mut tx = pool.begin().await.map_err(|error| {
            format!("failed to start legacy activity reminder index repair: {error}")
        })?;
        sqlx::query("DROP INDEX idx_tool_activity_reminder_rules_unique_target")
            .execute(&mut *tx)
            .await
            .map_err(|error| format!("failed to remove legacy activity reminder index: {error}"))?;
        // Deduplication and replacement are atomic; an error restores the legacy index and rows.
        sqlx::Executor::execute(&mut *tx, schema::ACTIVITY_REMINDER_UNIQUE_TARGET_SQL)
            .await
            .map_err(|error| format!("failed to rebuild activity reminder index: {error}"))?;
        tx.commit()
            .await
            .map_err(|error| format!("failed to commit activity reminder index repair: {error}"))?;
        changed = true;
    }

    if has_current_baseline_schema(pool).await? {
        return Ok(changed);
    }

    let sessions_base_ready = table_has_columns(
        pool,
        "sessions",
        &[
            "id",
            "app_name",
            "exe_name",
            "window_title",
            "start_time",
            "end_time",
            "duration",
            "continuity_group_start_time",
        ],
    )
    .await?;

    if sessions_base_ready {
        changed = ensure_current_indexes(pool).await? || changed;
    }

    Ok(changed)
}

pub async fn has_current_baseline_schema(pool: &Pool<Sqlite>) -> Result<bool, String> {
    if !table_exists(pool, "sessions").await?
        || !table_exists(pool, "settings").await?
        || !table_exists(pool, "icon_cache").await?
    {
        return Ok(false);
    }

    let sessions_ready = table_has_columns(
        pool,
        "sessions",
        &[
            "id",
            "app_name",
            "exe_name",
            "window_title",
            "start_time",
            "end_time",
            "duration",
            "continuity_group_start_time",
        ],
    )
    .await?;
    let title_samples_ready = table_has_columns(
        pool,
        "session_title_samples",
        &["id", "session_id", "title", "start_time", "end_time"],
    )
    .await?;
    let settings_ready = table_has_columns(pool, "settings", &["key", "value"]).await?;
    let icon_cache_ready = table_has_columns(
        pool,
        "icon_cache",
        &["exe_name", "icon_base64", "last_updated"],
    )
    .await?;
    let date_index_ready = sessions_has_index(pool, "idx_sessions_date").await?;
    let active_index_ready = sessions_has_index(pool, "idx_sessions_single_active").await?;
    let title_sample_session_index_ready = table_has_index(
        pool,
        "session_title_samples",
        "idx_session_title_samples_session_time",
    )
    .await?;
    let title_sample_time_index_ready = table_has_index(
        pool,
        "session_title_samples",
        "idx_session_title_samples_time",
    )
    .await?;

    Ok(sessions_ready
        && title_samples_ready
        && settings_ready
        && icon_cache_ready
        && date_index_ready
        && active_index_ready
        && title_sample_session_index_ready
        && title_sample_time_index_ready)
}

pub async fn has_base_tools_schema(pool: &Pool<Sqlite>) -> Result<bool, String> {
    if !table_exists(pool, "tool_reminders").await?
        || !table_exists(pool, "tool_pomodoro_runs").await?
        || !table_exists(pool, "tool_daily_stats").await?
    {
        return Ok(false);
    }

    let reminders_ready = table_has_columns(
        pool,
        "tool_reminders",
        &[
            "id",
            "label",
            "scheduled_at",
            "created_at",
            "status",
            "fired_at",
            "cancelled_at",
        ],
    )
    .await?;
    let pomodoros_ready = table_has_columns(
        pool,
        "tool_pomodoro_runs",
        &[
            "id",
            "phase",
            "status",
            "cycle_index",
            "focus_ms",
            "short_break_ms",
            "long_break_ms",
            "long_break_every",
            "phase_started_at",
            "phase_paused_at",
            "phase_remaining_ms",
            "completed_focus_count",
            "created_at",
            "updated_at",
        ],
    )
    .await?;
    let daily_ready = table_has_columns(
        pool,
        "tool_daily_stats",
        &["date_key", "completed_pomodoros", "updated_at"],
    )
    .await?;
    let reminder_index_ready =
        table_has_index(pool, "tool_reminders", "idx_tool_reminders_schedule_status").await?;
    let pomodoro_index_ready = table_has_index(
        pool,
        "tool_pomodoro_runs",
        "idx_tool_pomodoro_runs_status_updated",
    )
    .await?;
    let daily_index_ready =
        table_has_index(pool, "tool_daily_stats", "idx_tool_daily_stats_updated").await?;

    Ok(reminders_ready
        && pomodoros_ready
        && daily_ready
        && reminder_index_ready
        && pomodoro_index_ready
        && daily_index_ready)
}

pub async fn has_software_reminder_rules_schema(pool: &Pool<Sqlite>) -> Result<bool, String> {
    if !table_exists(pool, "tool_software_reminder_rules").await? {
        return Ok(false);
    }

    let software_rules_ready = table_has_columns(
        pool,
        "tool_software_reminder_rules",
        &[
            "id",
            "app_name",
            "exe_name",
            "limit_ms",
            "message",
            "created_at",
            "updated_at",
            "disabled_at",
            "last_fired_date_key",
        ],
    )
    .await?;
    let software_rules_index_ready = table_has_index(
        pool,
        "tool_software_reminder_rules",
        "idx_tool_software_reminder_rules_active",
    )
    .await?;
    let sessions_app_usage_index_ready =
        table_has_index(pool, "sessions", "idx_sessions_app_usage_time").await?;
    let sessions_exe_usage_index_ready =
        table_has_index(pool, "sessions", "idx_sessions_exe_usage_time").await?;

    Ok(software_rules_ready
        && software_rules_index_ready
        && sessions_app_usage_index_ready
        && sessions_exe_usage_index_ready)
}

pub async fn has_web_activity_schema(pool: &Pool<Sqlite>) -> Result<bool, String> {
    if !table_exists(pool, "web_activity_segments").await? {
        return Ok(false);
    }

    let segments_ready = table_has_columns(
        pool,
        "web_activity_segments",
        &[
            "id",
            "browser_client_id",
            "browser_kind",
            "browser_exe_name",
            "domain",
            "normalized_domain",
            "url",
            "title",
            "favicon_url",
            "start_time",
            "end_time",
            "duration",
            "source",
            "created_at",
            "updated_at",
        ],
    )
    .await?;
    let time_index_ready = table_has_index(
        pool,
        "web_activity_segments",
        "idx_web_activity_segments_time",
    )
    .await?;
    let domain_time_index_ready = table_has_index(
        pool,
        "web_activity_segments",
        "idx_web_activity_segments_domain_time",
    )
    .await?;
    let single_active_index_ready = table_has_index(
        pool,
        "web_activity_segments",
        "idx_web_activity_segments_single_active",
    )
    .await?;
    Ok(segments_ready && time_index_ready && domain_time_index_ready && single_active_index_ready)
}

pub async fn has_web_favicon_cache_schema(pool: &Pool<Sqlite>) -> Result<bool, String> {
    if !table_exists(pool, "web_favicon_cache").await? {
        return Ok(false);
    }

    table_has_columns(
        pool,
        "web_favicon_cache",
        &["normalized_domain", "favicon_url", "updated_at"],
    )
    .await
}

async fn has_current_schema(pool: &Pool<Sqlite>) -> Result<bool, String> {
    let checks = [
        schema_contracts::has_anonymous_live_segments(pool).await?,
        schema_contracts::has_recorded_process_extensions(pool).await?,
        schema_contracts::has_pomodoro_tasks_schema(pool).await?,
        schema_contracts::has_free_focus_schema(pool).await?,
        schema_contracts::has_reminder_identity_schema(pool).await?,
        schema_contracts::has_focus_history(pool).await?,
        schema_contracts::has_pomodoro_completions_schema(pool).await?,
        schema_contracts::has_retired_timer(pool).await?,
        schema_contracts::has_unique_activity_reminder_targets(pool).await?,
        schema_contracts::has_reminder_recurrence_schema(pool).await?,
        schema_contracts::has_activity_reminder_enabled_schema(pool).await?,
        schema_contracts::has_activity_reminder_extensions_schema(pool).await?,
        schema_contracts::has_retired_widget_preferences(pool).await?,
        schema_contracts::has_anonymous_activity_schema(pool).await?,
        schema_contracts::has_session_range_index(pool).await?,
        schema_contracts::has_web_activity_session_schema(pool).await?,
        has_current_baseline_schema(pool).await?,
        has_base_tools_schema(pool).await?,
        schema_contracts::has_activity_reminder_rules_schema(pool).await?,
        has_web_activity_schema(pool).await?,
        has_web_favicon_cache_schema(pool).await?,
        has_import_data_schema(pool).await?,
        has_activity_read_models_schema(pool).await?,
        schema_contracts::has_web_activity_revision_schema(pool).await?,
        schema_contracts::has_scheduled_backup_schema(pool).await?,
        schema_contracts::has_scheduled_export_schema(pool).await?,
    ];
    Ok(checks.into_iter().all(|ready| ready))
}

async fn normalize_current_baseline_migration_history_for_pool(
    pool: &Pool<Sqlite>,
) -> Result<bool, String> {
    if !table_exists(pool, "_sqlx_migrations").await? {
        return Ok(false);
    }

    if !has_current_baseline_schema(pool).await? {
        return Ok(false);
    }

    let mut expected = expected_migration_metadata();
    if !has_base_tools_schema(pool).await? {
        expected.truncate(1);
    } else if !has_software_reminder_rules_schema(pool).await?
        && !schema_contracts::has_activity_reminder_rules_schema(pool).await?
    {
        expected.truncate(2);
    } else if !has_web_activity_schema(pool).await? {
        expected.truncate(3);
    } else if !has_web_favicon_cache_schema(pool).await? {
        expected.truncate(4);
    } else if !has_import_data_schema(pool).await? {
        expected.truncate(if has_import_data_v6_schema(pool).await? {
            6
        } else {
            5
        });
    } else if !has_activity_read_models_schema(pool).await? {
        expected.truncate(schema::IMPORT_DATA_ISOLATION_MIGRATION_VERSION as usize);
    }
    let revision_limit = schema_contracts::schema_revision_limit(pool).await?;
    expected.truncate(expected.len().min(revision_limit));
    if expected.is_empty() {
        return Ok(false);
    }

    let applied_rows = sqlx::query("SELECT version, description, checksum FROM _sqlx_migrations")
        .fetch_all(pool)
        .await
        .map_err(|error| format!("failed to load applied sqlite migrations: {error}"))?;

    let already_normalized = applied_rows.len() == expected.len()
        && expected.iter().all(|(version, description, checksum)| {
            applied_rows.iter().any(|row| {
                row.get::<i64, _>("version") == *version
                    && row.get::<String, _>("description") == *description
                    && row.get::<Vec<u8>, _>("checksum") == *checksum
            })
        });

    if already_normalized {
        return Ok(false);
    }

    let mut tx = pool.begin().await.map_err(|error| {
        format!("failed to start sqlite migration history normalization: {error}")
    })?;
    sqlx::query("DELETE FROM _sqlx_migrations")
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("failed to clear sqlite migration history: {error}"))?;
    for (version, description, checksum) in expected {
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             VALUES (?, ?, 1, ?, 0)",
        )
        .bind(version)
        .bind(description)
        .bind(checksum)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("failed to write sqlite current migration history: {error}"))?;
    }
    tx.commit().await.map_err(|error| {
        format!("failed to commit sqlite migration history normalization: {error}")
    })?;

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Executor, SqlitePool};

    #[tokio::test]
    async fn desktop_preferences_keep_saved_values_on_reopen() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        let path = Path::new(":memory:");
        prepare_pool_schema(&pool, path).await.unwrap();
        pool.execute(
            "INSERT INTO settings(key,value) VALUES
            ('__gpui_history_modes','[2,1,1]'), ('__gpui_main_section','old'),
            ('__ui_main_section','current'), ('__gpui_other','untouched')",
        )
        .await
        .unwrap();
        for _ in 0..2 {
            prepare_pool_schema(&pool, path).await.unwrap();
            let rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT key,value FROM settings
                WHERE key GLOB '__ui_*' OR key GLOB '__gpui_*' ORDER BY key",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(
                rows,
                vec![
                    ("__gpui_other".into(), "untouched".into()),
                    ("__ui_history_modes".into(), "[2,1,1]".into()),
                    ("__ui_main_section".into(), "current".into())
                ]
            );
        }
    }

    async fn create_sqlx_migrations_table(pool: &SqlitePool) {
        pool.execute(
            "CREATE TABLE _sqlx_migrations (
                version BIGINT PRIMARY KEY,
                description TEXT NOT NULL,
                installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
                success BOOLEAN NOT NULL,
                checksum BLOB NOT NULL,
                execution_time BIGINT NOT NULL
            )",
        )
        .await
        .unwrap();
    }

    #[test]
    fn current_baseline_migration_creates_complete_schema() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();

                assert!(has_current_baseline_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn tools_schema_creates_complete_tool_tables() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::TOOLS_TABLES_SCHEMA_SQL).await.unwrap();

                assert!(has_base_tools_schema(&pool).await.unwrap());
                assert!(!has_software_reminder_rules_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn software_reminder_schema_creates_rule_table() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(schema::SOFTWARE_REMINDER_RULES_SCHEMA_SQL)
                    .await
                    .unwrap();

                assert!(has_software_reminder_rules_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn web_activity_schema_creates_complete_table() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::WEB_ACTIVITY_SCHEMA_SQL).await.unwrap();

                assert!(has_web_activity_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn web_favicon_cache_schema_creates_table_and_backfills_segments() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::WEB_ACTIVITY_SCHEMA_SQL).await.unwrap();
                pool.execute(
                    "INSERT INTO web_activity_segments (
                    browser_client_id, browser_kind, browser_exe_name, domain,
                    normalized_domain, url, title, favicon_url, start_time,
                    end_time, duration, source, created_at, updated_at
                 ) VALUES
                    ('client', 'chrome', 'chrome.exe', 'GitHub', 'github.com',
                     NULL, 'Newer URL icon', 'https://github.com/favicon.ico', 200, 250, 50,
                     'browser-extension', 200, 200),
                    ('client', 'chrome', 'chrome.exe', 'GitHub', 'github.com',
                     NULL, 'Older data icon', 'data:image/png;base64,github', 100, 150, 50,
                     'browser-extension', 100, 100),
                    ('client', 'chrome', 'chrome.exe', 'Docs', 'docs.rs',
                     NULL, 'Docs', 'https://docs.rs/favicon.ico', 300, 350, 50,
                     'browser-extension', 300, 300)",
                )
                .await
                .unwrap();

                pool.execute(schema::WEB_FAVICON_CACHE_SCHEMA_SQL)
                    .await
                    .unwrap();

                assert!(has_web_favicon_cache_schema(&pool).await.unwrap());

                let github: (String, i64) = sqlx::query_as(
                    "SELECT favicon_url, updated_at
                 FROM web_favicon_cache
                 WHERE normalized_domain = 'github.com'",
                )
                .fetch_one(&pool)
                .await
                .unwrap();
                let docs: (String, i64) = sqlx::query_as(
                    "SELECT favicon_url, updated_at
                 FROM web_favicon_cache
                 WHERE normalized_domain = 'docs.rs'",
                )
                .fetch_one(&pool)
                .await
                .unwrap();

                assert_eq!(github, ("data:image/png;base64,github".to_string(), 100));
                assert_eq!(docs, ("https://docs.rs/favicon.ico".to_string(), 300));
            });
    }

    #[test]
    fn import_data_schema_creates_complete_tables_and_indexes() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(schema::IMPORT_DATA_SCHEMA_SQL).await.unwrap();
                pool.execute(schema::IMPORT_DATA_ISOLATION_SCHEMA_SQL)
                    .await
                    .unwrap();

                assert!(has_import_data_schema(&pool).await.unwrap());
                assert!(!table_exists(&pool, "import_exact_records").await.unwrap());
            });
    }

    #[test]
    fn import_data_schema_rejects_migration_guard_residue() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(schema::IMPORT_DATA_SCHEMA_SQL).await.unwrap();
                pool.execute(schema::IMPORT_DATA_ISOLATION_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(
                    "CREATE TABLE import_exact_migration_guard (
                    valid INTEGER NOT NULL CHECK(valid = 1)
                 )",
                )
                .await
                .unwrap();

                assert!(!has_import_data_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn import_data_schema_rejects_a_cascade_path_to_native_sessions() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(schema::IMPORT_DATA_SCHEMA_SQL).await.unwrap();
                pool.execute(schema::IMPORT_DATA_ISOLATION_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(
                    "DROP TABLE import_exact_sessions;
                 CREATE TABLE import_exact_sessions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    batch_id TEXT NOT NULL,
                    fingerprint TEXT NOT NULL UNIQUE,
                    app_name TEXT NOT NULL,
                    exe_name TEXT NOT NULL,
                    window_title TEXT NOT NULL DEFAULT '',
                    start_time INTEGER NOT NULL,
                    end_time INTEGER NOT NULL,
                    duration INTEGER NOT NULL,
                    source_category TEXT,
                    source_path TEXT,
                    FOREIGN KEY(batch_id) REFERENCES import_batches(id) ON DELETE CASCADE,
                    FOREIGN KEY(id) REFERENCES sessions(id) ON DELETE CASCADE
                 );
                 CREATE INDEX idx_import_exact_sessions_time
                 ON import_exact_sessions(start_time, end_time);
                 CREATE INDEX idx_import_exact_sessions_exe_time
                 ON import_exact_sessions(exe_name COLLATE NOCASE, start_time, end_time);
                 CREATE INDEX idx_import_exact_sessions_batch
                 ON import_exact_sessions(batch_id, id);",
                )
                .await
                .unwrap();

                assert!(!has_import_data_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn import_isolation_migration_moves_only_import_owned_sessions() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute("PRAGMA foreign_keys = ON").await.unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(schema::IMPORT_DATA_SCHEMA_SQL).await.unwrap();
                pool.execute(
                    "INSERT INTO sessions (
                    app_name, exe_name, window_title, start_time, end_time, duration,
                    continuity_group_start_time
                 ) VALUES
                    ('Native', 'same.exe', 'Native title', 100, 200, 100, 100),
                    ('External', 'same.exe', 'External title', 300, 500, 200, 300);
                 INSERT INTO session_title_samples (
                    session_id, title, start_time, end_time
                 ) VALUES (2, 'External title', 300, 500);
                 INSERT INTO import_batches (
                    id, imported_at, source_name, source_kind, source_fingerprint,
                    exact_session_count, hour_bucket_count
                 ) VALUES ('batch-1', 1, 'source.csv', 'patina-csv', 'source', 1, 0);
                 INSERT INTO import_exact_records (
                    batch_id, session_id, fingerprint, source_category, source_path
                 ) VALUES ('batch-1', 2, 'record', 'Work', 'C:\\same.exe');",
                )
                .await
                .unwrap();

                pool.execute(schema::IMPORT_DATA_ISOLATION_SCHEMA_SQL)
                    .await
                    .unwrap();

                let native: (String, String, String, i64, i64, i64) = sqlx::query_as(
                    "SELECT app_name, exe_name, window_title, start_time, end_time, duration
                 FROM sessions",
                )
                .fetch_one(&pool)
                .await
                .unwrap();
                assert_eq!(
                    native,
                    (
                        "Native".to_string(),
                        "same.exe".to_string(),
                        "Native title".to_string(),
                        100,
                        200,
                        100,
                    )
                );
                let imported: (String, String, String, i64, i64, i64, String, String) =
                    sqlx::query_as(
                        "SELECT app_name, exe_name, window_title, start_time, end_time, duration,
                            source_category, source_path
                     FROM import_exact_sessions",
                    )
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                assert_eq!(
                    imported,
                    (
                        "External".to_string(),
                        "same.exe".to_string(),
                        "External title".to_string(),
                        300,
                        500,
                        200,
                        "Work".to_string(),
                        "C:\\same.exe".to_string(),
                    )
                );
                let title_sample_count: i64 =
                    sqlx::query_scalar("SELECT COUNT(*) FROM session_title_samples")
                        .fetch_one(&pool)
                        .await
                        .unwrap();
                assert_eq!(title_sample_count, 0);
                assert!(!table_exists(&pool, "import_exact_records").await.unwrap());
            });
    }

    #[test]
    fn import_isolation_migration_fails_closed_on_orphaned_ownership() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePoolOptions::new()
                    .max_connections(1)
                    .connect("sqlite::memory:")
                    .await
                    .unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(schema::IMPORT_DATA_SCHEMA_SQL).await.unwrap();
                pool.execute("PRAGMA foreign_keys = OFF").await.unwrap();
                pool.execute(
                    "INSERT INTO import_batches (
                    id, imported_at, source_name, source_kind, source_fingerprint,
                    exact_session_count, hour_bucket_count
                 ) VALUES ('batch-1', 1, 'source.csv', 'patina-csv', 'source', 1, 0);
                 INSERT INTO import_exact_records (
                    batch_id, session_id, fingerprint, source_category, source_path
                 ) VALUES ('batch-1', 999, 'record', NULL, NULL);",
                )
                .await
                .unwrap();

                let mut tx = pool.begin().await.unwrap();
                let error = tx
                    .execute(schema::IMPORT_DATA_ISOLATION_SCHEMA_SQL)
                    .await
                    .unwrap_err();
                tx.rollback().await.unwrap();

                assert!(error.to_string().contains("CHECK constraint failed"));
                let old_record_count: i64 =
                    sqlx::query_scalar("SELECT COUNT(*) FROM import_exact_records")
                        .fetch_one(&pool)
                        .await
                        .unwrap();
                assert_eq!(old_record_count, 1);
                assert!(!table_exists(&pool, "import_exact_sessions").await.unwrap());
            });
    }

    #[test]
    fn current_v6_schema_is_normalized_then_advanced_to_isolated_schema() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(schema::TOOLS_TABLES_SCHEMA_SQL).await.unwrap();
                pool.execute(schema::SOFTWARE_REMINDER_RULES_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(schema::WEB_ACTIVITY_SCHEMA_SQL).await.unwrap();
                pool.execute(schema::WEB_FAVICON_CACHE_SCHEMA_SQL)
                    .await
                    .unwrap();
                pool.execute(schema::IMPORT_DATA_SCHEMA_SQL).await.unwrap();
                create_sqlx_migrations_table(&pool).await;

                assert!(has_import_data_v6_schema(&pool).await.unwrap());
                assert!(!has_import_data_schema(&pool).await.unwrap());
                normalize_current_baseline_migration_history_for_pool(&pool)
                    .await
                    .unwrap();
                let recorded_versions: Vec<i64> =
                    sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
                        .fetch_all(&pool)
                        .await
                        .unwrap();
                assert_eq!(recorded_versions, vec![1, 2, 3, 4, 5, 6]);

                run_current_migrations(&pool).await.unwrap();

                assert!(has_import_data_schema(&pool).await.unwrap());
                assert!(has_activity_read_models_schema(&pool).await.unwrap());
                assert!(!table_exists(&pool, "import_exact_records").await.unwrap());
                let final_versions: Vec<i64> =
                    sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
                        .fetch_all(&pool)
                        .await
                        .unwrap();
                assert_eq!(
                    final_versions,
                    schema::tracker_migrations()
                        .into_iter()
                        .map(|migration| migration.version)
                        .collect::<Vec<_>>()
                );
            });
    }

    #[test]
    fn schema_inspection_coverage_matches_registered_migration_head() {
        validate_schema_inspection_coverage().unwrap();
    }

    #[test]
    fn current_schema_history_is_normalized_to_single_baseline_row() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                .await
                .unwrap();
            create_sqlx_migrations_table(&pool).await;
            pool.execute(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (1, 'old_v1', 1, x'01', 0),
                        (2, 'old_v2', 1, x'02', 0),
                        (7, 'old_v7', 1, x'07', 0)",
            )
            .await
            .unwrap();

            let normalized = normalize_current_baseline_migration_history_for_pool(&pool)
                .await
                .unwrap();

            assert!(normalized);
            let rows = sqlx::query("SELECT version, description, checksum FROM _sqlx_migrations")
                .fetch_all(&pool)
                .await
                .unwrap();
            let expected = expected_migration_metadata();

            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].get::<i64, _>("version"), expected[0].0);
            assert_eq!(rows[0].get::<String, _>("description"), expected[0].1);
            assert_eq!(rows[0].get::<Vec<u8>, _>("checksum"), expected[0].2);
        });
    }

    #[test]
    fn current_schema_history_preserves_tools_schema_row() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                .await
                .unwrap();
            pool.execute(schema::TOOLS_TABLES_SCHEMA_SQL).await.unwrap();
            create_sqlx_migrations_table(&pool).await;
            pool.execute(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (1, 'old_v1', 1, x'01', 0),
                        (2, 'old_v2', 1, x'02', 0)",
            )
            .await
            .unwrap();

            let normalized = normalize_current_baseline_migration_history_for_pool(&pool)
                .await
                .unwrap();

            assert!(normalized);
            let rows = sqlx::query("SELECT version, description, checksum FROM _sqlx_migrations")
                .fetch_all(&pool)
                .await
                .unwrap();
            let mut expected = expected_migration_metadata();
            expected.truncate(2);

            assert_eq!(rows.len(), expected.len());
            for (version, description, checksum) in expected {
                assert!(rows.iter().any(|row| {
                    row.get::<i64, _>("version") == version
                        && row.get::<String, _>("description") == description
                        && row.get::<Vec<u8>, _>("checksum") == checksum
                }));
            }
        });
    }

    #[test]
    fn current_schema_history_preserves_software_reminder_schema_row() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                .await
                .unwrap();
            pool.execute(schema::TOOLS_TABLES_SCHEMA_SQL).await.unwrap();
            pool.execute(schema::SOFTWARE_REMINDER_RULES_SCHEMA_SQL)
                .await
                .unwrap();
            create_sqlx_migrations_table(&pool).await;
            pool.execute(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (1, 'old_v1', 1, x'01', 0),
                        (2, 'old_v2', 1, x'02', 0),
                        (3, 'old_v3', 1, x'03', 0)",
            )
            .await
            .unwrap();

            let normalized = normalize_current_baseline_migration_history_for_pool(&pool)
                .await
                .unwrap();

            assert!(normalized);
            let rows = sqlx::query("SELECT version, description, checksum FROM _sqlx_migrations")
                .fetch_all(&pool)
                .await
                .unwrap();
            let mut expected = expected_migration_metadata();
            expected.truncate(3);

            assert_eq!(rows.len(), expected.len());
            for (version, description, checksum) in expected {
                assert!(rows.iter().any(|row| {
                    row.get::<i64, _>("version") == version
                        && row.get::<String, _>("description") == description
                        && row.get::<Vec<u8>, _>("checksum") == checksum
                }));
            }
        });
    }

    #[test]
    fn current_schema_history_does_not_mark_missing_web_activity_schema_as_applied() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                .await
                .unwrap();
            pool.execute(schema::TOOLS_TABLES_SCHEMA_SQL).await.unwrap();
            pool.execute(schema::SOFTWARE_REMINDER_RULES_SCHEMA_SQL)
                .await
                .unwrap();
            create_sqlx_migrations_table(&pool).await;
            pool.execute(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (1, 'old_v1', 1, x'01', 0),
                        (2, 'old_v2', 1, x'02', 0),
                        (3, 'old_v3', 1, x'03', 0),
                        (4, 'old_v4_without_table', 1, x'04', 0)",
            )
            .await
            .unwrap();

            let normalized = normalize_current_baseline_migration_history_for_pool(&pool)
                .await
                .unwrap();

            assert!(normalized);
            assert!(!has_web_activity_schema(&pool).await.unwrap());

            let rows = sqlx::query("SELECT version, description, checksum FROM _sqlx_migrations")
                .fetch_all(&pool)
                .await
                .unwrap();
            let mut expected = expected_migration_metadata();
            expected.truncate(3);

            assert_eq!(rows.len(), expected.len());
            for (version, description, checksum) in expected {
                assert!(rows.iter().any(|row| {
                    row.get::<i64, _>("version") == version
                        && row.get::<String, _>("description") == description
                        && row.get::<Vec<u8>, _>("checksum") == checksum
                }));
            }

            run_current_migrations(&pool).await.unwrap();
            assert!(has_web_activity_schema(&pool).await.unwrap());
        });
    }

    #[test]
    fn current_schema_history_does_not_mark_missing_web_favicon_cache_as_applied() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                .await
                .unwrap();
            pool.execute(schema::TOOLS_TABLES_SCHEMA_SQL).await.unwrap();
            pool.execute(schema::SOFTWARE_REMINDER_RULES_SCHEMA_SQL)
                .await
                .unwrap();
            pool.execute(schema::WEB_ACTIVITY_SCHEMA_SQL).await.unwrap();
            create_sqlx_migrations_table(&pool).await;
            pool.execute(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (1, 'old_v1', 1, x'01', 0),
                        (2, 'old_v2', 1, x'02', 0),
                        (3, 'old_v3', 1, x'03', 0),
                        (4, 'old_v4', 1, x'04', 0),
                        (5, 'old_v5_without_table', 1, x'05', 0)",
            )
            .await
            .unwrap();

            let normalized = normalize_current_baseline_migration_history_for_pool(&pool)
                .await
                .unwrap();

            assert!(normalized);
            assert!(!has_web_favicon_cache_schema(&pool).await.unwrap());

            let rows = sqlx::query("SELECT version, description, checksum FROM _sqlx_migrations")
                .fetch_all(&pool)
                .await
                .unwrap();
            let mut expected = expected_migration_metadata();
            expected.truncate(4);

            assert_eq!(rows.len(), expected.len());
            for (version, description, checksum) in expected {
                assert!(rows.iter().any(|row| {
                    row.get::<i64, _>("version") == version
                        && row.get::<String, _>("description") == description
                        && row.get::<Vec<u8>, _>("checksum") == checksum
                }));
            }

            run_current_migrations(&pool).await.unwrap();
            assert!(has_web_favicon_cache_schema(&pool).await.unwrap());
        });
    }

    #[test]
    fn current_schema_history_does_not_mark_missing_import_data_schema_as_applied() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                .await
                .unwrap();
            pool.execute(schema::TOOLS_TABLES_SCHEMA_SQL).await.unwrap();
            pool.execute(schema::SOFTWARE_REMINDER_RULES_SCHEMA_SQL)
                .await
                .unwrap();
            pool.execute(schema::WEB_ACTIVITY_SCHEMA_SQL).await.unwrap();
            pool.execute(schema::WEB_FAVICON_CACHE_SCHEMA_SQL)
                .await
                .unwrap();
            create_sqlx_migrations_table(&pool).await;
            pool.execute(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (1, 'old_v1', 1, x'01', 0),
                        (2, 'old_v2', 1, x'02', 0),
                        (3, 'old_v3', 1, x'03', 0),
                        (4, 'old_v4', 1, x'04', 0),
                        (5, 'old_v5', 1, x'05', 0),
                        (6, 'old_v6_without_tables', 1, x'06', 0)",
            )
            .await
            .unwrap();

            let normalized = normalize_current_baseline_migration_history_for_pool(&pool)
                .await
                .unwrap();

            assert!(normalized);
            assert!(!table_exists(&pool, "import_batches").await.unwrap());
            assert!(!table_exists(&pool, "import_exact_records").await.unwrap());
            assert!(!table_exists(&pool, "import_time_buckets").await.unwrap());

            let rows = sqlx::query("SELECT version, description, checksum FROM _sqlx_migrations")
                .fetch_all(&pool)
                .await
                .unwrap();
            let mut expected = expected_migration_metadata();
            expected.truncate(5);

            assert_eq!(rows.len(), expected.len());
            for (version, description, checksum) in expected {
                assert!(rows.iter().any(|row| {
                    row.get::<i64, _>("version") == version
                        && row.get::<String, _>("description") == description
                        && row.get::<Vec<u8>, _>("checksum") == checksum
                }));
            }

            run_current_migrations(&pool).await.unwrap();
            assert!(table_exists(&pool, "import_batches").await.unwrap());
            assert!(!table_exists(&pool, "import_exact_records").await.unwrap());
            assert!(table_exists(&pool, "import_exact_sessions").await.unwrap());
            assert!(table_exists(&pool, "import_time_buckets").await.unwrap());
        });
    }

    #[test]
    fn missing_import_index_is_repaired_by_the_idempotent_migration() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                run_current_migrations(&pool).await.unwrap();
                pool.execute("DROP INDEX idx_import_time_buckets_exe_time")
                    .await
                    .unwrap();

                assert!(!has_import_data_schema(&pool).await.unwrap());
                normalize_current_baseline_migration_history_for_pool(&pool)
                    .await
                    .unwrap();
                run_current_migrations(&pool).await.unwrap();

                assert!(has_import_data_schema(&pool).await.unwrap());
                assert!(has_current_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn partial_import_table_schema_fails_closed() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                run_current_migrations(&pool).await.unwrap();
                pool.execute("ALTER TABLE import_time_buckets DROP COLUMN source_path")
                    .await
                    .unwrap();

                let error = prepare_pool_schema(&pool, Path::new("partial-import-schema.db"))
                    .await
                    .unwrap_err();

                assert!(error.contains("sqlite schema validation failed"));
                assert!(!has_import_data_schema(&pool).await.unwrap());
            });
    }

    async fn create_legacy_schema_without_continuity_column(pool: &SqlitePool) {
        pool.execute(
            "CREATE TABLE sessions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                app_name TEXT NOT NULL,
                exe_name TEXT NOT NULL,
                window_title TEXT,
                start_time INTEGER NOT NULL,
                end_time INTEGER,
                duration INTEGER
            );
            CREATE INDEX idx_sessions_date ON sessions(start_time);
            CREATE UNIQUE INDEX idx_sessions_single_active ON sessions((1)) WHERE end_time IS NULL;
            CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE icon_cache (
                exe_name TEXT PRIMARY KEY,
                icon_base64 TEXT NOT NULL,
                last_updated INTEGER
            );",
        )
        .await
        .unwrap();
    }

    #[test]
    fn legacy_schema_without_continuity_column_is_repaired() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                create_legacy_schema_without_continuity_column(&pool).await;

                let repaired = repair_legacy_schema_before_baseline_normalization(&pool)
                    .await
                    .unwrap();

                assert!(repaired);
                assert!(sessions_has_column(&pool, "continuity_group_start_time")
                    .await
                    .unwrap());
                assert!(has_current_baseline_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn legacy_schema_repair_preserves_existing_sessions() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            create_legacy_schema_without_continuity_column(&pool).await;
            pool.execute(
                "INSERT INTO sessions (app_name, exe_name, window_title, start_time, end_time, duration)
                 VALUES ('Editor', 'editor.exe', 'Doc', 100, 150, 50),
                        ('Browser', 'browser.exe', 'Page', 200, NULL, NULL)",
            )
            .await
            .unwrap();

            repair_legacy_schema_before_baseline_normalization(&pool)
                .await
                .unwrap();

            let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(count, 2);
        });
    }

    #[test]
    fn legacy_schema_repair_backfills_continuity_group_start_time() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            create_legacy_schema_without_continuity_column(&pool).await;
            pool.execute(
                "INSERT INTO sessions (app_name, exe_name, window_title, start_time, end_time, duration)
                 VALUES ('Editor', 'editor.exe', 'Doc', 321, 654, 333)",
            )
            .await
            .unwrap();

            repair_legacy_schema_before_baseline_normalization(&pool)
                .await
                .unwrap();

            let continuity_group_start_time: i64 =
                sqlx::query_scalar("SELECT continuity_group_start_time FROM sessions")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(continuity_group_start_time, 321);
        });
    }

    #[test]
    fn legacy_schema_repair_then_normalizes_migration_history() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            create_legacy_schema_without_continuity_column(&pool).await;
            create_sqlx_migrations_table(&pool).await;
            pool.execute(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (1, 'old_v1', 1, x'01', 0)",
            )
                .await
                .unwrap();

            repair_legacy_schema_before_baseline_normalization(&pool)
                .await
                .unwrap();
            let normalized = normalize_current_baseline_migration_history_for_pool(&pool)
                .await
                .unwrap();

            assert!(normalized);
            let description: String =
                sqlx::query_scalar("SELECT description FROM _sqlx_migrations WHERE version = 1")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(description, schema::CURRENT_BASELINE_MIGRATION_DESCRIPTION);
        });
    }

    #[tokio::test]
    async fn legacy_schema_repair_dedupes_active_sessions() {
        let facts = [(1_i64, 200_i64), (2, 100), (3, 200)];
        for open_mask in 0..8 {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            create_legacy_schema_without_continuity_column(&pool).await;
            pool.execute("DROP INDEX idx_sessions_single_active")
                .await
                .unwrap();
            let is_open = |id: i64| open_mask & (1 << (id - 1)) != 0;
            let winner = facts
                .iter()
                .filter(|(id, _)| is_open(*id))
                .map(|&(id, start)| (start, id))
                .max();
            for (id, start) in facts {
                let end = (!is_open(id)).then_some(start + 17);
                sqlx::query("INSERT INTO sessions(id,app_name,exe_name,start_time,end_time,duration) VALUES(?,'A','a.exe',?,?,?)")
                    .bind(id).bind(start).bind(end).bind(end.map(|e| e - start))
                    .execute(&pool).await.unwrap();
            }
            for _ in 0..2 {
                repair_legacy_schema_before_baseline_normalization(&pool)
                    .await
                    .unwrap();
                let rows: Vec<(i64, i64, Option<i64>, Option<i64>)> = sqlx::query_as(
                    "SELECT id,start_time,end_time,duration FROM sessions ORDER BY id",
                )
                .fetch_all(&pool)
                .await
                .unwrap();
                let expected = facts.map(|(id, start)| {
                    let duration = if !is_open(id) {
                        Some(17)
                    } else if winner == Some((start, id)) {
                        None
                    } else {
                        Some(0)
                    };
                    (id, start, duration.map(|d| start + d), duration)
                });
                assert_eq!(rows, expected, "open rows {open_mask:03b}");
            }
            let insert =
                "INSERT INTO sessions(app_name,exe_name,start_time) VALUES('B','b.exe',500)";
            if winner.is_none() {
                pool.execute(insert).await.unwrap();
            }
            assert!(pool
                .execute(insert)
                .await
                .unwrap_err()
                .as_database_error()
                .unwrap()
                .is_unique_violation());
            pool.close().await;
        }
    }

    #[test]
    fn current_baseline_includes_title_samples_table_and_indexes() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();

                assert!(table_exists(&pool, "session_title_samples").await.unwrap());
                assert!(table_has_index(
                    &pool,
                    "session_title_samples",
                    "idx_session_title_samples_session_time",
                )
                .await
                .unwrap());
                assert!(table_has_index(
                    &pool,
                    "session_title_samples",
                    "idx_session_title_samples_time",
                )
                .await
                .unwrap());
                assert!(has_current_baseline_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn legacy_schema_repair_preserves_tail_text_without_inventing_title_intervals() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            create_legacy_schema_without_continuity_column(&pool).await;
            pool.execute(
                "INSERT INTO sessions (id, app_name, exe_name, window_title, start_time, end_time, duration)
                 VALUES (1, 'Editor', 'editor.exe', 'Doc', 100, 150, 50),
                        (2, 'Browser', 'browser.exe', '', 200, 250, 50)",
            )
            .await
            .unwrap();

            assert!(repair_legacy_schema_before_baseline_normalization(&pool)
                .await
                .unwrap());
            assert!(!repair_legacy_schema_before_baseline_normalization(&pool)
                .await
                .unwrap());

            let samples: Vec<(i64, String, i64, Option<i64>)> = sqlx::query_as(
                "SELECT session_id, title, start_time, end_time
                 FROM session_title_samples
                 ORDER BY id ASC",
            )
            .fetch_all(&pool)
            .await
            .unwrap();

            assert!(samples.is_empty());
            let tail: (String, i64) = sqlx::query_as("SELECT window_title,duration FROM sessions WHERE id=1")
                .fetch_one(&pool).await.unwrap();
            assert_eq!(tail, ("Doc".to_string(), 50));
            assert!(has_current_baseline_schema(&pool).await.unwrap());
        });
    }

    #[test]
    fn current_schema_repair_is_idempotent() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
                pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
                    .await
                    .unwrap();

                assert!(!repair_legacy_schema_before_baseline_normalization(&pool)
                    .await
                    .unwrap());
                assert!(has_current_baseline_schema(&pool).await.unwrap());
            });
    }

    #[test]
    fn incomplete_schema_is_not_marked_as_current_baseline() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
            pool.execute(
                "CREATE TABLE sessions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    app_name TEXT NOT NULL,
                    exe_name TEXT NOT NULL,
                    window_title TEXT,
                    start_time INTEGER NOT NULL,
                    end_time INTEGER,
                    duration INTEGER
                );",
            )
            .await
            .unwrap();
            create_sqlx_migrations_table(&pool).await;
            pool.execute(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (1, 'old_v1', 1, x'01', 0)",
            )
            .await
            .unwrap();

            repair_legacy_schema_before_baseline_normalization(&pool)
                .await
                .unwrap();
            let normalized = normalize_current_baseline_migration_history_for_pool(&pool)
                .await
                .unwrap();

            assert!(!normalized);
            let description: String =
                sqlx::query_scalar("SELECT description FROM _sqlx_migrations WHERE version = 1")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(description, "old_v1");
        });
    }
}

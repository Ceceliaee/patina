use super::ExtractedSnapshot;
use crate::data::backup::import_data::{
    load_external_import_backup_from_pool, merge_external_import_backup_in_tx,
};
use crate::data::backup::merge::merge_backup_records_in_tx;
use crate::data::backup::records::{load_backup_records, RestoreStrategy};
use crate::data::repositories;
use crate::data::sqlite_pool::{
    checkpoint_sqlite_pool, open_single_connection_sqlite_pool, prepare_pool_schema,
};
use sqlx::{Sqlite, Transaction};
use std::path::Path;

pub(crate) async fn prepare_snapshot_backup(
    backup_path: &Path,
    strategy: RestoreStrategy,
) -> Result<ExtractedSnapshot, String> {
    let extracted = super::extract_snapshot_archive(backup_path, true).await?;
    if !extracted.preview.restore_supported {
        return Err(extracted.preview.restore_message.clone());
    }

    // A pre-identity snapshot has no portable lineage. Replaying the same
    // source database must converge without conflating rows from different databases.
    let candidate_pool = open_single_connection_sqlite_pool(&extracted.db_path, false).await?;
    if let Err(error) = prepare_pool_schema(&candidate_pool, &extracted.db_path).await {
        candidate_pool.close().await;
        return Err(error);
    }
    if extracted.preview.schema_version
        < crate::data::schema::REMINDER_IDENTITY_MIGRATION_VERSION as u32
    {
        if let Err(error) =
            sqlx::query("UPDATE tool_reminder_identities SET restore_key=? || ':' || reminder_id")
                .bind(&extracted.database_sha256)
                .execute(&candidate_pool)
                .await
        {
            candidate_pool.close().await;
            return Err(format!(
                "failed to identify historical snapshot reminders: {error}"
            ));
        }
    }
    if let Err(error) = super::validate_current_schema(&candidate_pool).await {
        candidate_pool.close().await;
        return Err(error);
    }
    if let Err(error) = super::validate_sqlite(&candidate_pool, true).await {
        candidate_pool.close().await;
        return Err(error);
    }
    if let Err(error) =
        prepare_snapshot_restore(&candidate_pool, extracted.preview.exported_at_ms, strategy).await
    {
        candidate_pool.close().await;
        return Err(error);
    }

    candidate_pool.close().await;
    Ok(extracted)
}

pub(super) async fn prepare_snapshot_restore(
    candidate_pool: &sqlx::SqlitePool,
    exported_at_ms: u64,
    strategy: RestoreStrategy,
) -> Result<(), String> {
    let cutoff = (exported_at_ms.min(i64::MAX as u64) as i64)
        .min(crate::platform::clock::unix_timestamp_millis_i64());
    let sealed = async {
        crate::data::repositories::sessions::seal_interrupted_session(candidate_pool, cutoff)
            .await?;
        crate::data::repositories::web_activity::seal_interrupted_segments(candidate_pool, cutoff)
            .await?;
        crate::data::repositories::anonymous_activity::seal_interrupted(candidate_pool, cutoff)
            .await?;
        Ok::<(), sqlx::Error>(())
    }
    .await;
    sealed.map_err(|error| format!("failed to seal interrupted backup activity: {error}"))?;
    if strategy == RestoreStrategy::Merge {
        let mut tx = candidate_pool.begin().await.map_err(|e| e.to_string())?;
        repositories::tools::free_focus::pause_active(&mut tx, cutoff).await?;
        repositories::tools::pomodoro_tasks::pause_active(&mut tx, cutoff).await?;
        tx.commit().await.map_err(|e| e.to_string())?;
    }
    if strategy == RestoreStrategy::Replace {
        let mut tx = candidate_pool
            .begin()
            .await
            .map_err(|error| format!("failed to begin restored schedule reset: {error}"))?;
        reset_scheduled_tasks_for_replace_in_tx(&mut tx).await?;
        crate::data::activity_read_model::invalidate_all(&mut tx, "database_restore").await?;
        tx.commit()
            .await
            .map_err(|error| format!("failed to commit restored schedule reset: {error}"))?;
    }
    checkpoint_sqlite_pool(candidate_pool).await
}

pub(crate) async fn merge_snapshot_backup(
    candidate_pool: sqlx::SqlitePool,
    pool: &sqlx::SqlitePool,
) -> Result<(), String> {
    let result = merge_candidate(&candidate_pool, pool).await;
    candidate_pool.close().await;
    result
}

async fn merge_candidate(
    candidate: &sqlx::SqlitePool,
    pool: &sqlx::SqlitePool,
) -> Result<(), String> {
    let records = load_backup_records(candidate).await?;
    let activity_rules = repositories::tools::fetch_all_activity_reminder_rules(candidate).await?;
    let import_backup = load_external_import_backup_from_pool(candidate).await?;
    let mut anonymous = repositories::anonymous_activity::read_range(candidate, i64::MIN, i64::MAX)
        .await
        .map_err(|error| format!("failed to read anonymous backup: {error}"))?;
    let mut history = repositories::tools::focus_history::for_backup(candidate).await?;
    let blocked_titles =
        sqlx::query_as::<_, (String, String)>("SELECT app, title FROM blocked_window_titles")
            .fetch_all(candidate)
            .await
            .map_err(|e| format!("read blocked titles: {e}"))?;
    let owned_anonymous = import_backup.owned_anonymous_ids();
    anonymous.retain(|row| !owned_anonymous.contains(&row.id));
    let _icon_maintenance =
        crate::data::repositories::icon_cache::acquire_icon_cache_maintenance(pool).await;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("failed to start snapshot merge transaction: {error}"))?;
    repositories::tools::focus_history::detach_existing_tasks(&mut tx, &mut history).await?;
    merge_backup_records_in_tx(&mut tx, candidate, &records).await?;
    for (app, title) in blocked_titles {
        sqlx::query(
            "INSERT INTO blocked_window_titles(app, title) VALUES (?, ?) ON CONFLICT(app, title) DO NOTHING",
        )
        .bind(app)
        .bind(title)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("restore blocked titles: {e}"))?;
    }
    repositories::tools::focus_history::restore(&mut tx, &history).await?;
    crate::data::repositories::tools::merge_activity_reminder_rules(&mut tx, &activity_rules)
        .await?;
    merge_external_import_backup_in_tx(&mut tx, &import_backup).await?;
    crate::data::repositories::anonymous_activity::merge_for_restore(&mut tx, &anonymous)
        .await
        .map_err(|error| format!("failed to merge anonymous backup: {error}"))?;
    tx.commit()
        .await
        .map_err(|error| format!("failed to commit snapshot merge: {error}"))?;
    Ok(())
}

async fn reset_scheduled_tasks_for_replace_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
) -> Result<(), String> {
    repositories::remote_backup_settings::detach_for_restore(tx).await?;
    let now_ms = crate::platform::clock::unix_timestamp_millis_i64();
    repositories::scheduled_backup::reset_after_replace_restore(
        tx,
        &uuid::Uuid::new_v4().simple().to_string(),
        now_ms,
    )
    .await?;
    repositories::scheduled_export::reset_after_replace_restore(
        tx,
        &uuid::Uuid::new_v4().simple().to_string(),
        now_ms,
    )
    .await
}

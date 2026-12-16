use crate::data::repositories;
use crate::domain::backup::BackupRecords;
use sqlx::{Sqlite, Transaction};

pub(super) async fn merge_backup_records_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    candidate: &sqlx::SqlitePool,
    records: &BackupRecords,
) -> Result<(), String> {
    let session_id_map = repositories::sessions::merge_for_restore(tx, candidate).await?;
    repositories::tools::free_focus::restore(tx, &records.free_focus_tasks).await?;
    repositories::session_title_samples::merge_for_restore(tx, candidate, &session_id_map).await?;
    repositories::settings::insert_missing_for_restore(tx, &records.settings).await?;
    repositories::icon_cache::insert_missing_for_restore(tx, &records.icon_cache).await?;
    repositories::web_activity::insert_missing_favicon_cache_for_restore(
        tx,
        &records.web_favicon_cache,
    )
    .await?;
    repositories::web_activity::insert_missing_for_restore(
        tx,
        &records.web_activity_segments,
        &session_id_map,
    )
    .await?;
    repositories::tools::insert_missing_for_restore(
        tx,
        &records.tool_reminders,
        &records.tool_pomodoro_runs,
        &records.tool_daily_stats,
    )
    .await?;
    repositories::web_links::migrate_legacy_web_grouping(tx).await?;
    Ok(())
}

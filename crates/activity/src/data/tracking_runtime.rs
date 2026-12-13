use crate::data::repositories::{icon_cache, sessions, tracker_settings};
use crate::domain::tracking::ActiveSessionSnapshot;
use crate::engine::tracking::ports::{
    AnonymousObservation, IconCacheRead, SessionNameWrite, SharedTrackingDataStore,
    TrackingDataError, TrackingDataFuture, TrackingDataStore,
};
use futures_util::future::BoxFuture;
use sqlx::{Pool, Sqlite};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

pub type TrackingRuntimeDataError = sqlx::Error;

pub(crate) type TrackingPoolSource = Arc<
    dyn Fn() -> BoxFuture<'static, Result<Pool<Sqlite>, TrackingRuntimeDataError>> + Send + Sync,
>;

#[cfg(test)]
#[path = "tracking_runtime/pool_lifecycle_tests.rs"]
mod pool_lifecycle_tests;

#[cfg(test)]
#[path = "tracking_runtime/icon_refresh_tests.rs"]
mod icon_refresh_tests;

#[cfg(test)]
#[path = "tracking_runtime/app_name_tests.rs"]
mod app_name_tests;

#[derive(Clone)]
pub struct TrackingRuntimeDataStore {
    source: TrackingPoolSource,
    icon_changed: Arc<dyn Fn(&str) + Send + Sync>,
    session_name_changed: Arc<AtomicBool>,
    pending_names: Arc<Mutex<Vec<Weak<PendingSessionName>>>>,
}

struct PendingSessionName {
    pool: Pool<Sqlite>,
    session_id: i64,
}

impl TrackingRuntimeDataStore {
    #[cfg(any(test, debug_assertions))]
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self {
            session_name_changed: Arc::new(AtomicBool::new(false)),
            pending_names: Arc::default(),
            icon_changed: Arc::new(|_| {}),
            source: Arc::new(move || {
                let pool = pool.clone();
                Box::pin(async move { Ok(pool) })
            }),
        }
    }

    async fn pool(&self) -> Result<Pool<Sqlite>, TrackingRuntimeDataError> {
        // Restore and recoverable reopen close every clone of the previous pool.
        // Long-lived stores resolve the currently registered pool for each operation.
        (self.source)().await
    }

    pub async fn save_tracker_timestamp(
        &self,
        key: &str,
        timestamp_ms: i64,
    ) -> Result<(), TrackingRuntimeDataError> {
        tracker_settings::save_tracker_timestamp(&self.pool().await?, key, timestamp_ms).await
    }

    pub async fn load_tracking_paused_setting(&self) -> Result<bool, TrackingRuntimeDataError> {
        tracker_settings::load_tracking_paused_setting(&self.pool().await?).await
    }

    pub async fn load_title_recording_enabled(&self) -> Result<bool, TrackingRuntimeDataError> {
        tracker_settings::load_title_recording_enabled(&self.pool().await?).await
    }

    pub async fn load_timeline_merge_gap_secs(
        &self,
        default_timeline_merge_gap_secs: u64,
    ) -> Result<u64, TrackingRuntimeDataError> {
        tracker_settings::load_timeline_merge_gap_secs(
            &self.pool().await?,
            default_timeline_merge_gap_secs,
        )
        .await
    }

    pub async fn load_idle_timeout_secs(
        &self,
        default_idle_timeout_secs: u64,
    ) -> Result<u64, TrackingRuntimeDataError> {
        tracker_settings::load_idle_timeout_secs(&self.pool().await?, default_idle_timeout_secs)
            .await
    }

    pub async fn load_tracking_enabled_setting_for_app(
        &self,
        exe_name: &str,
    ) -> Result<bool, TrackingRuntimeDataError> {
        tracker_settings::load_tracking_enabled_setting_for_app(&self.pool().await?, exe_name).await
    }

    pub async fn load_tracker_timestamp(
        &self,
        key: &str,
    ) -> Result<Option<i64>, TrackingRuntimeDataError> {
        tracker_settings::load_tracker_timestamp(&self.pool().await?, key).await
    }

    pub async fn load_tracker_successful_sample_timestamp(
        &self,
    ) -> Result<Option<i64>, TrackingRuntimeDataError> {
        self.load_tracker_timestamp(
            crate::engine::tracking::ports::TRACKER_LAST_SUCCESSFUL_SAMPLE_KEY,
        )
        .await
    }

    pub async fn save_startup_self_heal(
        &self,
        timestamp_ms: i64,
        summary: &str,
    ) -> Result<(), TrackingRuntimeDataError> {
        let pool = self.pool().await?;
        tracker_settings::save_setting_value(
            &pool,
            tracker_settings::TRACKER_LAST_STARTUP_SELF_HEAL_AT_KEY,
            &timestamp_ms.to_string(),
        )
        .await?;
        tracker_settings::save_setting_value(
            &pool,
            tracker_settings::TRACKER_LAST_STARTUP_SELF_HEAL_SUMMARY_KEY,
            summary,
        )
        .await
    }

    pub async fn load_active_session(
        &self,
    ) -> Result<Option<ActiveSessionSnapshot>, TrackingRuntimeDataError> {
        sessions::load_active_session(&self.pool().await?).await
    }

    pub async fn normalize_closed_session_durations(
        &self,
    ) -> Result<u64, TrackingRuntimeDataError> {
        sessions::normalize_closed_session_durations(&self.pool().await?).await
    }

    pub async fn end_active_sessions(
        &self,
        raw_end_time: i64,
    ) -> Result<bool, TrackingRuntimeDataError> {
        let pool = self.pool().await?;
        let has_anonymous =
            crate::data::repositories::anonymous_activity::is_available(&pool).await?;
        let mut tx = pool.begin().await?;
        let named = sessions::end_active_sessions_tx(&mut tx, raw_end_time).await?;
        let anonymous = if has_anonymous {
            crate::data::repositories::anonymous_activity::seal_tx(&mut tx, raw_end_time).await?
        } else {
            false
        };
        tx.commit().await?;
        Ok(named || anonymous)
    }

    pub async fn refresh_active_session_metadata(
        &self,
        exe_name: &str,
        window_title: &str,
        timestamp_ms: i64,
    ) -> Result<bool, TrackingRuntimeDataError> {
        sessions::refresh_active_session_metadata(
            &self.pool().await?,
            exe_name,
            window_title,
            timestamp_ms,
        )
        .await
    }
}

pub(crate) async fn shared_from_provider(
    source: TrackingPoolSource,
    icon_changed: Arc<dyn Fn(&str) + Send + Sync>,
) -> Result<SharedTrackingDataStore, TrackingRuntimeDataError> {
    source().await?;
    Ok(Arc::new(TrackingRuntimeDataStore {
        session_name_changed: Arc::new(AtomicBool::new(false)),
        pending_names: Arc::default(),
        source,
        icon_changed,
    }))
}

#[cfg(test)]
async fn shared_from_pool_source(
    source: TrackingPoolSource,
) -> Result<SharedTrackingDataStore, TrackingRuntimeDataError> {
    shared_from_provider(source, Arc::new(|_| {})).await
}

fn tracking_data_error(error: impl std::fmt::Display) -> TrackingDataError {
    TrackingDataError::new(error.to_string())
}

impl TrackingDataStore for TrackingRuntimeDataStore {
    fn observe_anonymous_activity(
        &self,
        now_ms: i64,
        is_web: bool,
    ) -> TrackingDataFuture<'_, bool> {
        Box::pin(async move {
            let pool = self.pool().await.map_err(tracking_data_error)?;
            crate::data::repositories::anonymous_activity::observe(&pool, now_ms, is_web)
                .await
                .map(|outcome| outcome == AnonymousObservation::Started)
                .map_err(tracking_data_error)
        })
    }

    fn close_anonymous_segment(
        &self,
        segment_end: i64,
        native_end: Option<i64>,
    ) -> TrackingDataFuture<'_, bool> {
        Box::pin(async move {
            let pool = self.pool().await.map_err(tracking_data_error)?;
            crate::data::repositories::anonymous_activity::close_segment(
                &pool,
                segment_end,
                native_end,
            )
            .await
            .map_err(tracking_data_error)
        })
    }
    fn has_anonymous_web_rules(&self) -> TrackingDataFuture<'_, bool> {
        Box::pin(async move {
            let pool = self.pool().await.map_err(tracking_data_error)?;
            tracker_settings::has_anonymous_web_rules(&pool)
                .await
                .map_err(tracking_data_error)
        })
    }
    fn seal_interrupted_web_activity(&self, now_ms: i64) -> TrackingDataFuture<'_, bool> {
        Box::pin(async move {
            let pool = self.pool().await.map_err(tracking_data_error)?;
            let anonymous = if crate::data::repositories::anonymous_activity::is_available(&pool)
                .await
                .map_err(tracking_data_error)?
            {
                crate::data::repositories::anonymous_activity::seal_interrupted(&pool, now_ms)
                    .await
                    .map_err(tracking_data_error)?
            } else {
                false
            };
            crate::data::repositories::web_activity::seal_interrupted_segments(&pool, now_ms)
                .await
                .map(|changed| changed || anonymous)
                .map_err(tracking_data_error)
        })
    }
    fn clone_store(&self) -> SharedTrackingDataStore {
        Arc::new(self.clone())
    }

    fn save_tracker_timestamp<'a>(
        &'a self,
        key: &'a str,
        timestamp_ms: i64,
    ) -> TrackingDataFuture<'a, ()> {
        Box::pin(async move {
            TrackingRuntimeDataStore::save_tracker_timestamp(self, key, timestamp_ms)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn load_tracking_paused_setting(&self) -> TrackingDataFuture<'_, bool> {
        Box::pin(async move {
            TrackingRuntimeDataStore::load_tracking_paused_setting(self)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn load_title_recording_enabled(&self) -> TrackingDataFuture<'_, bool> {
        Box::pin(async move {
            TrackingRuntimeDataStore::load_title_recording_enabled(self)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn load_timeline_merge_gap_secs(&self, default_value: u64) -> TrackingDataFuture<'_, u64> {
        Box::pin(async move {
            TrackingRuntimeDataStore::load_timeline_merge_gap_secs(self, default_value)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn load_idle_timeout_secs(&self, default_value: u64) -> TrackingDataFuture<'_, u64> {
        Box::pin(async move {
            TrackingRuntimeDataStore::load_idle_timeout_secs(self, default_value)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn load_app_title_policy<'a>(
        &'a self,
        exe_name: &'a str,
    ) -> TrackingDataFuture<'a, crate::engine::tracking::title_policy::AppTitlePolicy> {
        Box::pin(async move {
            let pool = self.pool().await.map_err(tracking_data_error)?;
            tracker_settings::app_title_policy(&pool, exe_name)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn load_tracking_enabled_setting_for_app<'a>(
        &'a self,
        exe_name: &'a str,
    ) -> TrackingDataFuture<'a, bool> {
        Box::pin(async move {
            TrackingRuntimeDataStore::load_tracking_enabled_setting_for_app(self, exe_name)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn load_tracker_successful_sample_timestamp(&self) -> TrackingDataFuture<'_, Option<i64>> {
        Box::pin(async move {
            TrackingRuntimeDataStore::load_tracker_successful_sample_timestamp(self)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn save_startup_self_heal<'a>(
        &'a self,
        timestamp_ms: i64,
        summary: &'a str,
    ) -> TrackingDataFuture<'a, ()> {
        Box::pin(async move {
            TrackingRuntimeDataStore::save_startup_self_heal(self, timestamp_ms, summary)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn load_active_session(&self) -> TrackingDataFuture<'_, Option<ActiveSessionSnapshot>> {
        Box::pin(async move {
            TrackingRuntimeDataStore::load_active_session(self)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn normalize_closed_session_durations(&self) -> TrackingDataFuture<'_, u64> {
        Box::pin(async move {
            TrackingRuntimeDataStore::normalize_closed_session_durations(self)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn end_active_sessions(&self, raw_end_time: i64) -> TrackingDataFuture<'_, bool> {
        Box::pin(async move {
            TrackingRuntimeDataStore::end_active_sessions(self, raw_end_time)
                .await
                .map_err(tracking_data_error)
        })
    }

    fn refresh_active_session_metadata<'a>(
        &'a self,
        exe_name: &'a str,
        window_title: &'a str,
        timestamp_ms: i64,
    ) -> TrackingDataFuture<'a, bool> {
        Box::pin(async move {
            TrackingRuntimeDataStore::refresh_active_session_metadata(
                self,
                exe_name,
                window_title,
                timestamp_ms,
            )
            .await
            .map_err(tracking_data_error)
        })
    }

    fn start_session<'a>(
        &'a self,
        exe_name: &'a str,
        window_title: &'a str,
        start_time: i64,
        continuity_group_start_time: i64,
    ) -> TrackingDataFuture<'a, Option<SessionNameWrite>> {
        Box::pin(async move {
            let pool = self.pool().await.map_err(tracking_data_error)?;
            let Some(session_id) = sessions::start_session(
                &pool,
                "",
                exe_name,
                window_title,
                start_time,
                continuity_group_start_time,
            )
            .await
            .map_err(tracking_data_error)?
            else {
                return Ok(None);
            };
            let exe_name = exe_name.to_owned();
            let changed = self.session_name_changed.clone();
            let pending = Arc::new(PendingSessionName { pool, session_id });
            {
                let mut names = self.pending_names.lock().unwrap_or_else(|e| e.into_inner());
                names.retain(|name| name.strong_count() > 0);
                names.push(Arc::downgrade(&pending));
            }
            // Capture the insertion pool, not the replaceable pool source. Late
            // metadata from before restore must never write into the new database.
            let confirm: SessionNameWrite = Box::new(move |name| {
                Box::pin(async move {
                    let updated = sessions::fill_session_name(
                        &pending.pool,
                        pending.session_id,
                        &exe_name,
                        start_time,
                        &name,
                    )
                    .await
                    .map_err(tracking_data_error)?;
                    if updated {
                        changed.store(true, Ordering::Release);
                    }
                    Ok(updated)
                })
            });
            Ok(Some(confirm))
        })
    }

    fn take_session_name_changed(&self) -> bool {
        self.session_name_changed.swap(false, Ordering::AcqRel)
    }

    fn pending_session_names(&self) -> BTreeSet<i64> {
        self.pending_names
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|name| !name.pool.is_closed())
            .map(|name| name.session_id)
            .collect()
    }

    fn read_icon_cache<'a>(&'a self, exe_name: &'a str) -> TrackingDataFuture<'a, IconCacheRead> {
        Box::pin(async move {
            let snapshot = icon_cache::read_icon_cache(
                self.pool().await.map_err(tracking_data_error)?,
                exe_name,
            )
            .await
            .map_err(tracking_data_error)?;
            let last_updated = snapshot.last_updated;
            let notify = self.icon_changed.clone();
            let exe = exe_name.to_owned();
            Ok(IconCacheRead {
                last_updated,
                confirm: Box::new(move |icon, time| {
                    Box::pin(async move {
                        let changed = snapshot
                            .confirm(&icon, time)
                            .await
                            .map_err(tracking_data_error)?;
                        if changed {
                            notify(&exe);
                        }
                        Ok(changed)
                    })
                }),
            })
        })
    }
}

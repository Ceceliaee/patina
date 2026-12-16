use crate::data::repositories::web_activity;
use crate::domain::web_activity::{WebActivityChange, WebActivitySegmentInput};
use crate::engine::tracking::ports::AnonymousObservation;
use crate::engine::web_activity::WebActivityStore;
use sqlx::{Pool, Sqlite};

pub struct SqliteWebActivityStore {
    pool: Pool<Sqlite>,
}

impl SqliteWebActivityStore {
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }

    pub async fn next_expiry(&self) -> Result<Option<i64>, String> {
        web_activity::next_expiry(&self.pool)
            .await
            .map_err(|error| error.to_string())
    }
}

impl WebActivityStore for SqliteWebActivityStore {
    async fn seal_anonymous(&self, now_ms: i64) -> Result<bool, String> {
        let mut tx = self.pool.begin().await.map_err(|error| error.to_string())?;
        let changed = crate::data::repositories::anonymous_activity::seal_web_tx(&mut tx, now_ms)
            .await
            .map_err(|error| error.to_string())?;
        tx.commit().await.map_err(|error| error.to_string())?;
        Ok(changed)
    }
    async fn record_anonymous(&self, now_ms: i64) -> Result<AnonymousObservation, String> {
        crate::data::repositories::anonymous_activity::observe(&self.pool, now_ms, true)
            .await
            .map_err(|error| error.to_string())
    }

    async fn browser_recording_enabled(&self, exe_name: &str) -> Result<bool, String> {
        crate::data::repositories::tracker_settings::load_tracking_enabled_setting_for_app(
            &self.pool, exe_name,
        )
        .await
        .map_err(|error| error.to_string())
    }
    async fn expire_active_segment(&self, now_ms: i64) -> Result<bool, String> {
        web_activity::expire_active_segment(&self.pool, now_ms)
            .await
            .map_err(|error| error.to_string())
    }

    async fn seal_source(
        &self,
        client: &str,
        native_session_id: i64,
        now_ms: i64,
    ) -> Result<bool, String> {
        web_activity::end_active_segment_for_source(&self.pool, client, native_session_id, now_ms)
            .await
            .map_err(|error| error.to_string())
    }
    async fn load_domain_recording_enabled(&self, normalized_domain: &str) -> Result<bool, String> {
        web_activity::load_domain_recording_enabled(&self.pool, normalized_domain)
            .await
            .map_err(|error| error.to_string())
    }

    async fn load_domain_title_recording_enabled(
        &self,
        normalized_domain: &str,
    ) -> Result<bool, String> {
        web_activity::load_domain_title_recording_enabled(&self.pool, normalized_domain)
            .await
            .map_err(|error| error.to_string())
    }

    async fn upsert_active_segment(
        &self,
        input: &WebActivitySegmentInput,
        now_ms: i64,
    ) -> Result<WebActivityChange, String> {
        web_activity::upsert_active_segment(&self.pool, input, now_ms)
            .await
            .map_err(|error| error.to_string())
    }

    #[cfg(test)]
    async fn seal_active_segment(&self, now_ms: i64) -> Result<bool, String> {
        web_activity::end_active_segment(&self.pool, now_ms)
            .await
            .map_err(|error| error.to_string())
    }
}

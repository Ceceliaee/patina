use super::{analysis, history, recent, today};
use crate::{platform::clock::unix_timestamp_millis_i64, Locale};
use sqlx::SqlitePool;
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

type AliasMap = BTreeMap<String, Vec<String>>;
type AliasProvider = fn() -> Result<AliasMap, String>;

pub struct ActivityQueries {
    pub(super) pool: SqlitePool,
    provider: Option<AliasProvider>,
    aliases: tokio::sync::Mutex<(Instant, Arc<AliasMap>)>,
}

impl ActivityQueries {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            provider: None,
            aliases: tokio::sync::Mutex::new((Instant::now(), Arc::default())),
        }
    }

    pub fn with_title_aliases(mut self, provider: AliasProvider) -> Self {
        self.provider = Some(provider);
        self
    }

    pub(super) async fn local_title_names(&self, needed: bool) -> Arc<AliasMap> {
        let Some(provider) = self.provider.filter(|_| needed) else {
            return Arc::default();
        };
        let mut cache = self.aliases.lock().await;
        if Instant::now() >= cache.0 {
            let ttl = match tokio::task::spawn_blocking(provider).await {
                Ok(Ok(names)) => {
                    cache.1 = Arc::new(names);
                    Duration::from_secs(600)
                }
                _ => {
                    cache.1 = Arc::default();
                    Duration::from_secs(10)
                }
            };
            cache.0 = Instant::now() + ttl;
        }
        cache.1.clone()
    }

    pub async fn load_today_summary(&self, locale: Locale) -> Result<crate::DaySummary, String> {
        self.load_day_summary_at(unix_timestamp_millis_i64(), locale)
            .await
    }

    pub async fn load_day_summary_at(
        &self,
        as_of_ms: i64,
        locale: Locale,
    ) -> Result<crate::DaySummary, String> {
        today::load_day_summary_at(self.pool.clone(), as_of_ms, locale).await
    }

    pub async fn icons(&self, keys: Vec<String>) -> Result<Vec<(String, Vec<u8>)>, String> {
        today::icons(self.pool.clone(), keys).await
    }

    pub async fn trends(
        &self,
        range: Option<(i64, i64)>,
        kind: crate::SeriesKind,
        locale: Locale,
    ) -> Result<crate::Trends, String> {
        analysis::load(self.pool.clone(), range, kind, locale).await
    }

    pub async fn title_usage(
        &self,
        range: Option<(i64, i64)>,
        locale: Locale,
        last: Option<i64>,
    ) -> Result<crate::domain::window_titles::TitleReport, String> {
        super::titles::load(self, range, locale, last).await
    }

    pub async fn title_intervals(
        &self,
        range: Option<(i64, i64)>,
        app: &str,
        title: &str,
        locale: Locale,
        last: Option<i64>,
    ) -> Result<Vec<crate::domain::window_titles::TitleInterval>, String> {
        super::titles::intervals(self, range, app, title, locale, last).await
    }

    pub async fn history_source(
        &self,
        day: i64,
        app: Option<String>,
        titles: bool,
        web: bool,
        locale: Locale,
        last_successful_sample_ms: Option<i64>,
    ) -> Result<crate::HistoryDay, String> {
        history::load(
            self,
            day,
            app,
            titles,
            last_successful_sample_ms,
            locale,
            web,
        )
        .await
    }

    pub async fn recent(
        &self,
        locale: Locale,
        last_successful_sample_ms: Option<i64>,
    ) -> Result<crate::Recent, String> {
        recent::load(
            self.pool.clone(),
            unix_timestamp_millis_i64(),
            last_successful_sample_ms,
            locale,
        )
        .await
    }
}

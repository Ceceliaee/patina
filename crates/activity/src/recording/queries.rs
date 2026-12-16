use super::{analysis, history, recent, today};
use crate::platform::title_aliases::{AliasMap, AliasProvider, LocalTitleAliases};
use crate::{platform::clock::unix_timestamp_millis_i64, Locale};
use sqlx::SqlitePool;
use std::sync::Arc;

pub struct ActivityQueries {
    pub(super) pool: SqlitePool,
    aliases: Arc<LocalTitleAliases>,
}

impl ActivityQueries {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            aliases: Arc::default(),
        }
    }

    pub fn with_title_aliases(mut self, provider: AliasProvider) -> Self {
        self.aliases = Arc::new(LocalTitleAliases::new(provider));
        self
    }

    pub fn with_recording_aliases(mut self, signals: &super::desktop::RecordingSignals) -> Self {
        use super::desktop::TrackingHost;
        self.aliases = signals.titles().aliases.clone();
        self
    }

    pub(super) async fn local_title_names(&self, needed: bool) -> Arc<AliasMap> {
        if needed {
            self.checked_title_aliases().await.unwrap_or_default()
        } else {
            Arc::default()
        }
    }

    pub(super) async fn checked_title_aliases(&self) -> Result<Arc<AliasMap>, String> {
        self.aliases.read().await
    }

    pub(super) async fn title_rule_aliases(
        &self,
        edit: crate::domain::window_titles::TitleRuleEdit,
    ) -> Result<Arc<AliasMap>, String> {
        if matches!(edit, crate::domain::window_titles::TitleRuleEdit::Unblock) {
            Ok(Arc::default())
        } else {
            self.checked_title_aliases().await
        }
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

    pub async fn classification_app_usage(
        &self,
        last_sample: Option<i64>,
    ) -> Result<
        std::collections::BTreeMap<String, patina_activity_model::ClassificationUsage>,
        String,
    > {
        super::classification_usage::load(&self.pool, unix_timestamp_millis_i64(), last_sample)
            .await
    }

    pub async fn classification_web_usage(
        &self,
        owners: std::collections::BTreeMap<String, String>,
    ) -> Result<
        std::collections::BTreeMap<String, patina_activity_model::ClassificationUsage>,
        String,
    > {
        super::classification_usage::load_web(&self.pool, unix_timestamp_millis_i64(), &owners)
            .await
    }

    pub async fn trends(
        &self,
        range: impl Into<patina_activity_model::DataRange>,
        kind: crate::SeriesKind,
        locale: Locale,
    ) -> Result<crate::Trends, String> {
        analysis::load(self.pool.clone(), range.into(), kind, locale).await
    }

    pub async fn title_usage(
        &self,
        range: impl Into<patina_activity_model::DataRange>,
        locale: Locale,
        last: Option<i64>,
    ) -> Result<crate::domain::window_titles::TitleReport, String> {
        super::titles::load(self, range.into(), locale, last).await
    }

    pub async fn title_intervals(
        &self,
        range: impl Into<patina_activity_model::DataRange>,
        app: &str,
        title: &str,
        locale: Locale,
        last: Option<i64>,
    ) -> Result<Vec<crate::domain::window_titles::TitleInterval>, String> {
        super::titles::intervals(self, range.into(), app, title, locale, last).await
    }

    /// List all rules without waiting for Windows metadata or a full history search.
    pub async fn blocked_titles(
        &self,
        locale: Locale,
    ) -> Result<Vec<crate::domain::window_titles::BlockedTitle>, String> {
        super::titles::rules::list(self, locale, &self.aliases).await
    }

    /// Return only the requested, still-blocked (app, title) pairs that have history.
    pub async fn blocked_title_history(
        &self,
        keys: Vec<(String, String)>,
    ) -> Result<std::collections::BTreeSet<(String, String)>, String> {
        super::titles::rules::history(self, keys).await
    }

    pub async fn edit_title_rule(
        &self,
        app: &str,
        title: &str,
        edit: crate::domain::window_titles::TitleRuleEdit,
    ) -> Result<(), String> {
        let aliases = self.title_rule_aliases(edit).await?;
        super::titles::rules::edit(self, app, title, edit, &aliases, &Default::default()).await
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

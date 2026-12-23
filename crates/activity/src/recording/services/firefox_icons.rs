use super::{ActivityBridges, TrackingHost};
use crate::{
    data::repositories::web_activity::missing_firefox_icon,
    domain::web_activity::{BrowserActiveTabPayload, WebActivityChange},
    platform::firefox_favicon,
};
use sqlx::SqlitePool;
use std::{
    collections::VecDeque,
    hash::{BuildHasher, RandomState},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::task::JoinSet;
use url::Url;

// A legacy URL or a new hint is only input to this live observation. Do not
// save it as a picture, or consult addresses in the history/backup database.
pub(super) fn take_hint(payload: &mut BrowserActiveTabPayload) -> Option<Url> {
    let raw = payload.fav_icon_url.as_deref()?.trim();
    if raw.starts_with("data:") {
        return None;
    }
    if payload.browser_kind.as_deref().is_some_and(|kind| {
        !matches!(
            kind.trim().to_ascii_lowercase().as_str(),
            "" | "firefox" | "zen" | "floorp" | "iceweasel"
        )
    }) {
        return None;
    }
    let raw = payload.fav_icon_url.take()?;
    if payload.incognito != Some(false) || raw.len() > 520 {
        return None;
    }
    let page = Url::parse(payload.url.as_deref()?).ok()?;
    let icon = Url::parse(raw.trim()).ok()?;
    let path = icon.path();
    let (stem, extension) = path.rsplit_once('.')?;
    if page.scheme() != "https"
        || page.port().is_some()
        || !page.username().is_empty()
        || page.password().is_some()
        || page.domain().is_none()
        || icon.origin() != page.origin()
        || !icon.username().is_empty()
        || icon.password().is_some()
        || icon.query().is_some()
        || icon.fragment().is_some()
        || path == page.path()
        || stem.len() <= 1
        || path.len() > 256
        || path.contains("//")
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_./-".contains(&c))
        || !matches!(
            extension.to_ascii_lowercase().as_str(),
            "ico" | "png" | "jpg" | "jpeg" | "gif"
        )
    {
        return None;
    }
    Some(icon)
}

pub(super) fn named_change(change: &WebActivityChange, url: &Url) -> bool {
    match change {
        WebActivityChange::Updated => true,
        WebActivityChange::TargetChanged {
            normalized_domain: Some(domain),
        } => url.domain() == Some(domain.as_str()),
        _ => false,
    }
}

#[derive(Default)]
pub(super) struct FirefoxIcons(Mutex<Jobs>);

#[derive(Default)]
struct Jobs {
    tasks: JoinSet<()>,
    hashes: RandomState,
    recent: VecDeque<(u64, Instant)>,
}

impl FirefoxIcons {
    pub(super) fn clear(&self) {
        // Dropping the set aborts unfinished work, including a pending request.
        *self.0.lock().unwrap_or_else(|err| err.into_inner()) = Jobs::default();
    }
}

impl Jobs {
    fn has_capacity(&mut self) -> bool {
        while self.tasks.try_join_next().is_some() {}
        self.tasks.len() < 2
    }

    fn reserve(&mut self, domain: &str, now: Instant) -> bool {
        let key = self.hashes.hash_one(domain);
        self.recent
            .retain(|(_, at)| now.duration_since(*at) < Duration::from_secs(3600));
        if self.recent.iter().any(|(host, _)| *host == key) {
            return false;
        }
        if self.recent.len() == 128 {
            self.recent.pop_front();
        }
        self.recent.push_back((key, now));
        true
    }
}

impl ActivityBridges {
    pub(super) fn schedule_firefox_icon(
        self: &Arc<Self>,
        url: Url,
        at: i64,
        generation: u64,
        token: &str,
    ) {
        let mut jobs = self
            .firefox_icons
            .0
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let current = self.listener.current_settings();
        if !current.enabled || current.token != token || !jobs.has_capacity() {
            return;
        }
        let pool = self.pool.clone();
        let host = self.host.clone();
        let owner = Arc::downgrade(self);
        jobs.tasks.spawn(async move {
            let live = || host.projection().accepts_sample(generation);
            // Reserve only after checking the active segment and local cache.
            // A canceled observation must not delay a later visit.
            let prepare = async |url: Url| {
                if !owner
                    .upgrade()?
                    .firefox_icons
                    .0
                    .lock()
                    .ok()?
                    .reserve(url.domain()?, Instant::now())
                {
                    return None;
                }
                firefox_favicon::resolve(url).await
            };
            if matches!(
                fill_missing(&pool, url, at, live, prepare, firefox_favicon::download).await,
                Ok(true)
            ) {
                host.notify();
            }
        });
    }
}

async fn fill_missing<R>(
    pool: &SqlitePool,
    url: Url,
    at: i64,
    live: impl Fn() -> bool,
    prepare: impl AsyncFnOnce(Url) -> Option<R>,
    download: impl AsyncFnOnce(R) -> Option<String>,
) -> Result<bool, sqlx::Error> {
    let Some(domain) = url.domain().map(str::to_owned) else {
        return Ok(false);
    };
    if !live() || !missing_firefox_icon(pool, &domain, at, None).await? || !live() {
        return Ok(false);
    }
    let Some(request) = prepare(url).await else {
        return Ok(false);
    };
    // DNS can outlive a tab switch, a pause or a privacy setting change.
    if !live() || !missing_firefox_icon(pool, &domain, at, None).await? || !live() {
        return Ok(false);
    }
    let Some(image) = download(request).await else {
        return Ok(false);
    };
    if !live() {
        return Ok(false);
    }
    missing_firefox_icon(pool, &domain, at, Some(&image)).await
}

#[cfg(test)]
mod tests;

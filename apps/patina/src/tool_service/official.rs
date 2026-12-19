use super::catalog::{Index, Offer, eligible};
use super::{Message, ResultValue};
use crate::bundled_tools;
use crate::tool_events::ToolEvents;
use patina_activity::{NativeToolData, TaskKind};
use patina_desktop_protocol::{
    Reply, RequestError,
    tools::{OfficialListing, OfficialStatus},
};
use patina_plugin_host::{Capability, Host, Installed, Preview, now_ms};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Weak, mpsc::SyncSender},
    time::{Duration, Instant},
};

// Revalidate after a slow package transfer or an unattended confirmation.
const FRESH_FOR: Duration = Duration::from_secs(15 * 60);
type Responder = async_channel::Sender<ResultValue>;
pub(super) type Checked = Result<Snapshot, String>;
// Always deliver a newer snapshot, even when it withdraws the user's selection
// or the subsequent asset download fails.
pub(super) type Prepared = Result<(Snapshot, Result<Offer, RequestError>), String>;

pub(super) struct Snapshot {
    index: Index,
    pub(super) checked_at: Instant,
    checked_ms: i64,
}

impl Snapshot {
    fn fetch(
        http: &dyn patina_updater::Transport,
        previous: Option<&Index>,
    ) -> Result<Self, String> {
        // Include the R2 lookup, package transfer and queue time in the
        // original check. Download completion never renews authorization.
        let checked_at = Instant::now();
        let index = Index::fetch(http, previous)?;
        Ok(Self {
            index,
            checked_at,
            checked_ms: now_ms(),
        })
    }

    fn recheck_if_expired(self, http: &dyn patina_updater::Transport) -> Self {
        if self.checked_at.elapsed() >= FRESH_FOR
            && let Ok(newer) = Self::fetch(http, Some(&self.index))
        {
            return newer;
        }
        // A failed refresh cannot discard a withdrawal or authorize installation.
        self
    }
}

pub(crate) struct Official {
    checking: Option<Responder>,
    downloading: Option<(String, Responder)>,
    cache: PathBuf,
    recovery: PathBuf,
    cache_unreadable: bool,
    index: Option<Index>,
    checked_at: Option<Instant>,
    last_checked_ms: Option<i64>,
    unsaved: bool,
    offers: BTreeMap<String, Offer>,
}

impl Official {
    pub fn open(root: &Path) -> Self {
        let cache = root.join("official-catalog.json");
        let recovery = root.join("official-catalog.recovery.json");
        let saved = Index::recover(&cache, &recovery);
        let cache_unreadable = saved.is_err();
        let (index, unsaved) = saved.unwrap_or_default();
        // A persisted display time never grants permission to install a ZIP.
        // Only this process's monotonic clock governs preview freshness.
        let last_checked_ms = index.as_ref().and_then(|index| {
            let file = fs::File::open(cache.with_extension("checked")).ok()?;
            let (revision, ms): (u64, i64) = serde_json::from_reader(file.take(64)).ok()?;
            (revision == index.revision && ms > 0).then_some(ms)
        });
        Self {
            checking: None,
            downloading: None,
            cache_unreadable,
            index,
            checked_at: None,
            last_checked_ms,
            unsaved,
            cache,
            recovery,
            offers: BTreeMap::new(),
        }
    }

    pub(super) fn check(
        &mut self,
        jobs: &Weak<SyncSender<Message>>,
        reply: Responder,
        http: impl patina_updater::Transport,
    ) -> Result<(), RequestError> {
        if self.checking.is_some() || self.downloading.is_some() {
            return Err(RequestError::Busy);
        }
        let jobs = jobs.upgrade().ok_or(RequestError::Disconnected)?;
        let previous = self.index.clone();
        std::thread::Builder::new()
            .name("patina-plugin-catalog".into())
            .spawn(move || {
                // Checks read only the public catalog. Only an explicit
                // InspectOfficial request starts a package transfer.
                let result = Snapshot::fetch(&http, previous.as_ref());
                let _ = jobs.send(Message::Checked(result));
            })
            .map_err(|e| e.to_string())?;
        self.checking = Some(reply);
        Ok(())
    }

    fn accept(&mut self, snapshot: Snapshot) -> Result<(), String> {
        let Snapshot {
            index,
            checked_at,
            checked_ms,
        } = snapshot;
        let revision = index.revision;
        if self.index.as_ref() != Some(&index) {
            // Discard any pending ZIP no longer offered. Installed instances are untouched.
            self.offers.retain(|_, offer| offer.allowed(Some(&index)));
            self.index = Some(index);
            self.unsaved = true;
        }
        if self.unsaved
            && let Some(index) = &self.index
        {
            for path in [&self.recovery, &self.cache] {
                index
                    .save(path)
                    .map_err(|e| format!("Save plugin catalog: {e}"))?;
            }
            self.unsaved = false;
            self.cache_unreadable = false;
        }
        self.checked_at = Some(checked_at);
        self.last_checked_ms = Some(checked_ms);
        if let Err(error) = fs::write(
            self.cache.with_extension("checked"),
            format!("[{revision},{checked_ms}]"),
        ) {
            eprintln!("Save plugin check time: {error}");
        }
        Ok(())
    }

    fn fresh(&self) -> bool {
        !self.unsaved && self.checked_at.is_some_and(|at| at.elapsed() < FRESH_FOR)
    }

    pub(super) fn finish(&mut self, host: &Host, result: Checked) {
        let Some(reply) = self.checking.take() else {
            return;
        };
        // Keep verified withdrawals even if the user closed the dialog mid-check.
        let response = match result.and_then(|snapshot| self.accept(snapshot)) {
            Ok(()) => self.status(host),
            Err(error) => {
                self.checked_at = None;
                Err(error.into())
            }
        };
        let _ = reply.try_send(response);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn blocks_staged(&self, id: &str, version: &str) -> bool {
        self.cache_unreadable
            || self
                .index
                .as_ref()
                .is_some_and(|index| index.withdraws(id, version))
    }

    // Until the first successful online check, show only the public metadata
    // for the two original plugins. A cached catalog always takes precedence,
    // including an empty catalog or a withdrawal.
    fn listings(
        &self,
        host: &Host,
        installed: &[Installed],
    ) -> Result<Vec<(OfficialListing, u32)>, String> {
        let mut entries = Vec::new();
        let eligible_for_store = |id: &str, version: &str| {
            let present = installed.iter().any(|i| i.manifest.id == id);
            let floor = host.official_version_floor(id);
            host.accepts_official(id)
                && (eligible(version, floor, present)
                    || (present
                        && floor.is_none_or(|v| v == version)
                        && host.needs_official_repair(id)))
        };
        if let Some(index) = &self.index {
            for release in index.compatible() {
                if eligible_for_store(&release.id, &release.version) {
                    entries.push((
                        OfficialListing {
                            id: release.id.clone(),
                            requires_service: release.requires_service,
                            name: release.name.clone(),
                            version: release.version.clone(),
                            names: Default::default(),
                        },
                        u32::from(release.api),
                    ));
                }
            }
        } else if !self.cache_unreadable {
            for hint in bundled_tools::PLUGINS {
                let manifest = hint.manifest()?;
                if eligible_for_store(&manifest.id, &manifest.version) {
                    entries.push((OfficialListing::from(&manifest), manifest.api));
                }
            }
        }
        Ok(entries)
    }

    pub fn status(&self, host: &Host) -> ResultValue {
        let installed = host.list();
        let available = self
            .listings(host, &installed)?
            .into_iter()
            .map(|(listing, _)| listing)
            .collect();
        Ok(Reply::OfficialStatus(OfficialStatus {
            last_checked_ms: self.last_checked_ms,
            official_installed: installed
                .into_iter()
                .map(|tool| tool.manifest.id)
                .filter(|id| host.official_version_floor(id).is_some())
                .collect(),
            available,
            account: Default::default(),
        }))
    }

    /// The worker remains available for timers while an interactive download runs.
    pub(super) fn prepare(
        &mut self,
        host: &Host,
        id: &str,
        jobs: &Weak<SyncSender<Message>>,
        reply: Responder,
        http: impl patina_updater::Transport,
    ) -> Result<(), RequestError> {
        if self.checking.is_some() || self.downloading.is_some() {
            return Err(RequestError::Busy);
        }
        let (selected, api) = self
            .listings(host, &host.list())?
            .into_iter()
            .find(|(entry, _)| entry.id == id)
            .ok_or_else(|| RequestError::Conflict("Plugin not available".into()))?;
        let previous = self.index.clone();
        // Starting another attempt invalidates the previous confirmation.
        self.offers.remove(id);
        let jobs = jobs.upgrade().ok_or(RequestError::Disconnected)?;
        std::thread::Builder::new()
            .name("patina-plugin-download".into())
            .spawn(move || {
                let result = Snapshot::fetch(&http, previous.as_ref()).map(|snapshot| {
                    // A first-run hint has no download hash. Only the live
                    // catalog can authorize a ZIP, for exactly the shown release.
                    let current = snapshot.index.compatible().find(|entry| {
                        entry.id == selected.id
                            && entry.version == selected.version
                            && entry.name == selected.name
                            && entry.requires_service == selected.requires_service
                            && u32::from(entry.api) == api
                    });
                    let download = match current {
                        None => Err(RequestError::Conflict(
                            "Plugin withdrawn or replaced".into(),
                        )),
                        Some(entry) => entry.download(&http).map_err(RequestError::from),
                    };
                    (snapshot.recheck_if_expired(&http), download)
                });
                let _ = jobs.send(Message::Prepared(Box::new(result)));
            })
            .map_err(|e| e.to_string())?;
        self.downloading = Some((id.to_owned(), reply));
        Ok(())
    }

    pub(super) fn prepared(&mut self, host: &Host, result: Prepared) {
        let Some((id, reply)) = self.downloading.take() else {
            return;
        };
        self.checked_at = None;
        let preview = result
            .map_err(RequestError::from)
            .and_then(|(index, download)| {
                self.accept(index)?;
                if !self.fresh() {
                    return Err(RequestError::Conflict("Plugin catalog expired".into()));
                }
                let offer = download?;
                if offer.manifest.id != id || !offer.allowed(self.index.as_ref()) {
                    return Err(RequestError::Conflict("Plugin release changed".into()));
                }
                self.offers.insert(id.clone(), offer);
                let preview = self.inspect(host, &id);
                if preview.is_err() {
                    self.offers.remove(&id);
                }
                preview.map(Reply::Preview)
            });
        if reply.try_send(preview).is_err() {
            self.offers.remove(&id);
        }
    }

    pub fn inspect(&self, host: &Host, id: &str) -> Result<Preview, RequestError> {
        let offer = self.offers.get(id).ok_or("Plugin not available")?;
        if !offer.allowed(self.index.as_ref()) {
            return Err(RequestError::Conflict("Plugin withdrawn".into()));
        }
        let preview = host.inspect(offer.file.path())?;
        if preview.digest != offer.digest || preview.manifest.id != id {
            return Err(RequestError::Conflict("Plugin preview changed".into()));
        }
        Ok(preview)
    }

    pub fn install(
        &mut self,
        host: &mut Host,
        storage: &NativeToolData,
        preview: &Preview,
        locale: &str,
        events: &ToolEvents,
    ) -> Result<Installed, RequestError> {
        if self.checking.is_some() || self.downloading.is_some() {
            return Err(RequestError::Busy);
        }
        let id = &preview.manifest.id;
        let offer = self
            .offers
            .get(id)
            .ok_or_else(|| RequestError::Conflict("Plugin not available".into()))?;
        if preview.digest != offer.digest || !offer.allowed(self.index.as_ref()) || !self.fresh() {
            return Err(RequestError::Conflict("Plugin release changed".into()));
        }
        // An identical signed repair preserves the running instance. An
        // unsigned legacy installation cannot service pending tasks at all.
        let repair = host
            .official_version_floor(id)
            .is_none_or(|v| v == preview.manifest.version)
            && host.needs_official_repair(id);
        if !repair && tasks_pending(host, storage, events, id)? {
            return Err(RequestError::Busy);
        }
        let installed = host
            .install_official(offer.file.path(), preview, locale, false)
            .map_err(super::install_error)?;
        self.offers.remove(id);
        Ok(installed)
    }
}

pub(crate) fn tasks_pending(
    host: &Host,
    storage: &NativeToolData,
    events: &ToolEvents,
    id: &str,
) -> Result<bool, String> {
    Ok(events.has_pending_reminders(host, storage, id)?
        || host
            .bound_installation(id)
            .is_some_and(|i| i.manifest.capabilities.contains(&Capability::Focus))
            && storage
                .plugin_tasks(id, TaskKind::Focus)?
                .focus()
                .has_running_session()?)
}

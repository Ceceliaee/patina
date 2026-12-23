mod archive;
mod directories;
mod layout;
mod locales;
pub use locales::Catalogs;
mod notification;
mod official;
pub use official::{OFFICIAL_PUBLISHER, official_slug};
#[cfg(windows)]
mod cache;
mod package;
#[cfg(any(test, feature = "test-fixtures"))]
pub mod test_fixtures;

use extism::{CompiledPlugin, Plugin, PluginBuilder, Wasm};
pub use package::{Package, identifier as valid_plugin_id, supports_plugin_api};
pub use patina_plugin_sdk::{Capability, Control, Manifest};
use patina_plugin_sdk::{Event, Request, Response, Timer};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

mod bindings;
use bindings::requires_binding;
pub use bindings::{CapabilityData, DataProvider};
pub use patina_plugin_sdk::installation::{Installed, Preview, now_ms};

#[derive(Debug, PartialEq, Eq)]
pub enum InstallError {
    StalePreview,
    Rejected(String),
}
impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StalePreview => f.write_str("Tool changed since preview; open the package again"),
            Self::Rejected(reason) => f.write_str(reason),
        }
    }
}
impl std::error::Error for InstallError {}
impl From<String> for InstallError {
    fn from(reason: String) -> Self {
        Self::Rejected(reason)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TimerNotice {
    pub id: String,
    pub generation: String,
    pub at_ms: i64,
    pub label: String,
    #[serde(default, rename = "focus_task")]
    pub task: Option<(String, i64, i64)>,
}

#[derive(Clone, Serialize, Deserialize)]
struct InstalledFiles {
    manifest: Manifest,
    digest: [u8; 32],
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    names: BTreeMap<String, String>,
}

fn localized_manifest(manifest: &Manifest, names: &BTreeMap<String, String>) -> Manifest {
    let mut display = manifest.clone();
    if !names.is_empty() {
        let presentation =
            display
                .presentation
                .get_or_insert_with(|| patina_plugin_sdk::Presentation {
                    names: Default::default(),
                    order: u16::MAX,
                });
        presentation.names.extend(names.clone());
    }
    display
}

impl InstalledFiles {
    fn display_manifest(&self) -> Manifest {
        localized_manifest(&self.manifest, &self.names)
    }

    fn new(package: &Package) -> Result<Self, String> {
        Ok(Self {
            manifest: package.manifest.clone(),
            digest: package.bundle_digest()?,
            names: package.names(),
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct InstallationRecord {
    #[serde(default)]
    disabled: bool,
    // Disabling and pausing native focus tasks commit in separate stores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_focus_pause_at: Option<i64>,
    #[serde(default)]
    requires_timer_restart: bool,
    #[serde(default)]
    installed_from_file: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    previous_capabilities: Vec<Capability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    files: Option<InstalledFiles>,
    // Retain the official release floor after deleting the plugin's files and data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    removed_release: Option<official::Release>,
    // Present only while migrating a registry that embedded the complete package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    package: Option<Package>,
    state: Value,
    generation: String,
    #[serde(default)]
    timer: Option<Timer>,
    #[serde(default)]
    notice: Option<TimerNotice>,
    #[serde(default)]
    retiring_at: Option<i64>,
    // Older pending removals were confirmed under the keep-data policy.
    #[serde(default)]
    delete_data_on_removal: bool,
    #[serde(default)]
    publisher: String,
}

impl InstallationRecord {
    fn installed(&self) -> Option<Installed> {
        if self.retiring_at.is_some() {
            return None;
        }
        Some(Installed {
            manifest: self.files.as_ref()?.display_manifest(),
            generation: self.generation.clone(),
            disabled: self.disabled,
        })
    }

    // A reminder timer wakes the task database, which owns every resulting
    // alert. A separate host notice would outlive confirmation of those rows.
    fn uses_reminder_queue(&self) -> bool {
        self.files
            .as_ref()
            .is_some_and(|files| files.manifest.capabilities.contains(&Capability::Reminders))
    }
}

pub struct Host {
    root: PathBuf,
    official_publisher: &'static str,
    // Session state belongs to the desktop, never to the persisted plugin record.
    owned_plugins: Option<HashSet<String>>,
    records: BTreeMap<String, InstallationRecord>,
    loaded: BTreeMap<String, LoadedPlugin>,
    retry_at: BTreeMap<String, i64>,
    provider: Option<Box<DataProvider>>,
}

impl Host {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        Self::open_with_publisher(root, OFFICIAL_PUBLISHER)
    }

    fn open_with_publisher(
        root: PathBuf,
        official_publisher: &'static str,
    ) -> Result<Self, String> {
        fs::create_dir_all(root.join("plugins")).map_err(|e| e.to_string())?;
        let records = match fs::read(root.join("tools.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("Read tools: {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e.to_string()),
        };
        let mut host = Self {
            root,
            official_publisher,
            owned_plugins: None,
            records,
            loaded: BTreeMap::new(),
            retry_at: BTreeMap::new(),
            provider: None,
        };
        host.recover_change().map_err(|e| e.to_string())?;
        let embedded: Vec<_> = host
            .records
            .iter()
            .filter(|(_, r)| r.package.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        for id in embedded {
            let mut record = host.records[&id].clone();
            let package = record.package.take().unwrap();
            if package.manifest.id != id || package.publisher != record.publisher {
                return Err("Embedded plugin identity mismatch".into());
            }
            // Retain unsigned legacy data until the user installs a signed replacement.
            if !package.publisher.is_empty() || !package.signature.is_empty() {
                package.verify_signature()?;
            }
            package.validated_wasm()?;
            host.save_installation(&id, record, Some(&package))?;
        }
        // Older hosts also persisted the wake-up itself. Drop that duplicate
        // on load, without touching focus notifications or the reminder rows.
        for record in host.records.values_mut() {
            if record.notice.as_ref().is_some_and(|n| n.task.is_none())
                && record.uses_reminder_queue()
            {
                record.notice = None;
            }
        }
        let pending: Vec<_> = host
            .records
            .iter()
            .filter_map(|(id, record)| {
                let at = record.retiring_at?;
                (!requires_binding(&record.files.as_ref()?.manifest)
                    && record.previous_capabilities.is_empty())
                .then(|| (id.clone(), at))
            })
            .collect();
        for (id, at) in pending {
            host.finish_removal(&id, at)?;
        }
        Ok(host)
    }

    pub fn task_data_directory(&self) -> PathBuf {
        self.root.join("data")
    }

    pub fn list(&self) -> Vec<Installed> {
        self.records
            .values()
            .filter_map(InstallationRecord::installed)
            .collect()
    }

    /// Apply the signed-in account's purchases without changing installation or enable switches.
    pub fn set_owned_plugins(&mut self, ids: &[String]) {
        let pause_at = now_ms();
        let previous = self.owned_plugins.replace(ids.iter().cloned().collect());
        // On first load, native focus clocks may still be running from the last
        // session. Later changes only suspend plugins that just lost ownership.
        let revoked: Vec<_> = self
            .records
            .iter()
            .filter_map(|(id, r)| {
                let manifest = &r.files.as_ref()?.manifest;
                (!self.has_access(manifest) && previous.as_ref().is_none_or(|old| old.contains(id)))
                    .then(|| id.clone())
            })
            .collect();
        for id in revoked {
            self.loaded.remove(&id);
            self.retry_at.remove(&id);
            let record = &self.records[&id];
            if record.disabled
                || record.retiring_at.is_some()
                || !record
                    .files
                    .as_ref()
                    .is_some_and(|f| f.manifest.capabilities.contains(&Capability::Focus))
            {
                continue;
            }
            let mut next = record.clone();
            next.pending_focus_pause_at.get_or_insert(pause_at);
            next.timer = None;
            if let Err(error) = self.save(&id, next.clone()) {
                eprintln!("Record paused plugin {id}: {error}");
                self.records.insert(id.clone(), next);
            }
        }
        for id in self.pending_focus_pauses() {
            self.retry_focus_pause(&id);
        }
    }

    fn has_access(&self, manifest: &Manifest) -> bool {
        !manifest.requires_service
            || self
                .owned_plugins
                .as_ref()
                .is_some_and(|ids| ids.contains(&manifest.id))
    }

    fn check_access(&self, manifest: &Manifest) -> Result<(), String> {
        if !self.has_access(manifest) {
            return Err("Plugin purchase required".into());
        }
        Ok(())
    }

    fn runnable(&self, record: &InstallationRecord) -> bool {
        !record.disabled
            && !record.publisher.is_empty()
            && record.pending_focus_pause_at.is_none()
            && record.retiring_at.is_none()
            && record
                .files
                .as_ref()
                .is_some_and(|f| self.has_access(&f.manifest))
    }

    /// Register trusted bundles shipped by the embedding application. Downloaded
    /// packages must use the preview and install flow, never this bootstrap path.
    pub fn seed(&mut self, package: Package, locale: &str) -> Result<(), String> {
        self.seed_if_idle(package, locale, false)
    }

    /// Pending native work prevents a version change. Restoring the exact
    /// signed files of a running installation does not replace its instance.
    pub fn seed_if_idle(
        &mut self,
        package: Package,
        locale: &str,
        pending: bool,
    ) -> Result<(), String> {
        use official::Change;
        let digest = package.verified_digest()?;
        package.validated_wasm()?;
        let id = package.manifest.id.clone();
        let official = self.matches_official(&id, &package.publisher);
        let change = if official {
            Some(self.compare_release(&package.manifest, digest)?)
        } else {
            None
        };
        if let Some(record) = self.records.get(&id) {
            if !record.publisher.is_empty()
                || (record.installed_from_file && record.files.is_some())
            {
                self.check_publisher(&package)?;
            }
            if matches!(change, Some(Change::Older | Change::Conflicting)) {
                return Ok(());
            }
            if record.files.is_none()
                && (record.publisher.is_empty() || change == Some(Change::Newer))
            {
                // A newer bundled release advances the floor without undoing a removal.
                return self.save(
                    &id,
                    InstallationRecord {
                        publisher: package.publisher.clone(),
                        removed_release: official.then(|| official::Release {
                            version: package.manifest.version.clone(),
                            digest,
                        }),
                        ..record.clone()
                    },
                );
            }
        }
        if let Some(record) = self.records.get(&id)
            && !record.installed_from_file
            && let Some(previous) = &record.files
        {
            if record.publisher == package.publisher && previous.digest == digest {
                return self.repair_files(&package);
            }
            if (!pending || record.publisher.is_empty())
                && (!self.matches_official(&id, &record.publisher)
                    || record.can_replace_in_background(&id))
                && !official::adds_capabilities(&previous.manifest, &package.manifest)
            {
                self.activate(package, locale, false)?;
            }
            return Ok(());
        }
        if !self.records.contains_key(&id) {
            self.check_access(&package.manifest)?;
            self.save_installation(
                &id,
                InstallationRecord {
                    package: None,
                    files: None,
                    removed_release: None,
                    disabled: false,
                    pending_focus_pause_at: None,
                    requires_timer_restart: false,
                    installed_from_file: false,
                    previous_capabilities: Vec::new(),
                    state: Value::Null,
                    generation: uuid::Uuid::new_v4().to_string(),
                    timer: None,
                    notice: None,
                    retiring_at: None,
                    delete_data_on_removal: false,
                    publisher: package.publisher.clone(),
                },
                Some(&package),
            )?;
        }
        Ok(())
    }

    /// Both callers have verified the signature, publisher and recorded digest.
    /// Do not invoke the guest or invalidate pending actions for a file repair.
    fn repair_files(&mut self, package: &Package) -> Result<(), String> {
        let id = &package.manifest.id;
        let record = &self.records[id];
        if record
            .files
            .as_ref()
            .is_none_or(|files| files.manifest != package.manifest)
        {
            return Err("Repair would change the installed manifest".into());
        }
        if record.retiring_at.is_none() && self.read_installed(id).is_err() {
            self.save_installation(id, record.clone(), Some(package))?;
            self.retry_at.remove(id);
        }
        Ok(())
    }

    pub fn restore_default(&mut self, package: Package, locale: &str) -> Result<Installed, String> {
        package.verify_signature()?;
        if self
            .records
            .get(&package.manifest.id)
            .is_some_and(|r| r.files.is_some())
        {
            return Err("Tool already installed".into());
        }
        self.check_candidate(&package)?;
        self.activate(package, locale, false)
    }

    fn check_publisher(&self, package: &Package) -> Result<(), String> {
        let id = &package.manifest.id;
        if self.records.get(id).map_or_else(
            || official::reserved(id) && package.publisher != self.official_publisher,
            |p| {
                p.publisher != package.publisher
                    && !(p.legacy_default(id) && package.publisher == self.official_publisher)
            },
        ) {
            return Err("This tool ID belongs to another publisher".into());
        }
        Ok(())
    }

    pub fn inspect(&self, path: &Path) -> Result<Preview, String> {
        let (p, digest) = Package::read_verified(path)?;
        self.check_candidate(&p)?;
        if requires_binding(&p.manifest) && self.provider.is_none() {
            return Err("Task capability unavailable".into());
        }
        let replaces = self
            .records
            .get(&p.manifest.id)
            .map(|r| r.generation.clone());
        Ok(Preview {
            manifest: p.display_manifest(),
            release_notes: p.release_notes(),
            digest,
            replaces,
            publisher: p.publisher,
        })
    }

    pub fn install(
        &mut self,
        path: &Path,
        preview: &Preview,
        locale: &str,
    ) -> Result<Installed, InstallError> {
        self.install_checked(path, preview, locale, true)
    }

    fn install_checked(
        &mut self,
        path: &Path,
        preview: &Preview,
        locale: &str,
        installed_from_file: bool,
    ) -> Result<Installed, InstallError> {
        let (p, digest) = Package::read_verified(path)?;
        self.check_candidate(&p)?;
        self.check_access(&p.manifest)?;
        if requires_binding(&p.manifest) && self.provider.is_none() {
            return Err("Task capability unavailable".to_owned().into());
        }
        let id = p.manifest.id.clone();
        let previous = self.records.get(&id);
        if digest != preview.digest
            || p.display_manifest() != preview.manifest
            || p.publisher != preview.publisher
            || previous.map(|r| &r.generation) != preview.replaces.as_ref()
        {
            return Err(InstallError::StalePreview);
        }
        if let Some(record) = previous
            && record.retiring_at.is_none()
            && record.publisher == p.publisher
            && let Some(files) = &record.files
            && files.digest == p.bundle_digest()?
        {
            let installed = record.installed().unwrap();
            self.repair_files(&p)?;
            return Ok(installed);
        }
        Ok(self.activate(p, locale, installed_from_file)?)
    }

    fn activate(
        &mut self,
        p: Package,
        locale: &str,
        installed_from_file: bool,
    ) -> Result<Installed, String> {
        self.check_access(&p.manifest)?;
        let id = p.manifest.id.clone();
        if self
            .records
            .get(&id)
            .is_some_and(|r| r.retiring_at.is_some())
        {
            return Err("Tool removal is still pending".into());
        }
        let requires_timer_restart = self
            .records
            .get(&id)
            .is_some_and(|r| r.files.is_none() || r.requires_timer_restart);
        let state = self
            .records
            .get(&id)
            .map(|r| r.state.clone())
            .unwrap_or_default();
        let mut previous_capabilities = Vec::new();
        let mut notice = None;
        if let Some(record) = self.records.get(&id)
            && let Some(files) = &record.files
        {
            previous_capabilities = record.previous_capabilities.clone();
            for cap in &files.manifest.capabilities {
                if matches!(cap, Capability::Focus | Capability::Reminders)
                    && !previous_capabilities.contains(cap)
                {
                    previous_capabilities.push(*cap);
                }
            }
            notice = record.notice.clone();
        }
        let disabled = self.records.get(&id).is_some_and(|r| r.disabled);
        // Replacing a disabled plugin must not run it or grant it task access.
        let (plugin, state, timer) = if disabled {
            validate_dormant_guest(&p)?;
            self.pause_pending_focus(&id)?;
            (None, state, None)
        } else {
            let (plugin, response) = self.open_guest(&p, state, locale, requires_timer_restart)?;
            (Some(plugin), response.state, response.timer)
        };
        let installed = Installed {
            manifest: p.display_manifest(),
            generation: uuid::Uuid::new_v4().to_string(),
            disabled,
        };
        if let Some(n) = &mut notice {
            n.generation.clone_from(&installed.generation);
        }
        let publisher = p.publisher.clone();
        if self.matches_official(&id, &publisher)
            && let Some(previous) = self.records.get(&id).and_then(|r| r.timer.as_ref())
            && timer.as_ref() != Some(previous)
        {
            return Err("Update would change a scheduled timer".into());
        }
        self.save_installation(
            &id,
            InstallationRecord {
                files: None,
                removed_release: None,
                package: None,
                disabled,
                pending_focus_pause_at: None,
                requires_timer_restart,
                installed_from_file,
                previous_capabilities,
                state,
                generation: installed.generation.clone(),
                timer,
                notice,
                retiring_at: None,
                delete_data_on_removal: false,
                publisher,
            },
            Some(&p),
        )?;
        self.retry_at.remove(&id);
        if let Some(plugin) = plugin {
            self.loaded.insert(id, plugin.commit());
        } else {
            #[cfg(windows)]
            cache::remove(&self.root, &id);
        }
        Ok(installed)
    }

    // Dispatch and notifications check access and the installation generation first.
    fn ensure_loaded(&mut self, id: &str) -> Result<(), String> {
        if !self.loaded.contains_key(id) {
            let package = self.read_installed(id)?;
            self.loaded
                .insert(id.into(), PreparedPlugin::new(self, &package)?.commit());
        }
        Ok(())
    }

    fn open_guest(
        &self,
        package: &Package,
        state: Value,
        locale: &str,
        requires_timer_restart: bool,
    ) -> Result<(PreparedPlugin, Response), String> {
        let mut plugin = PreparedPlugin::new(self, package)?;
        let mut response = invoke(
            &mut plugin.loaded,
            &package.manifest,
            state,
            Event::Open,
            locale,
            now_ms(),
            self.data_for(&package.manifest)?.as_deref(),
        )?;
        if requires_timer_restart {
            response.timer = None;
        }
        Ok((plugin, response))
    }

    fn installation(&self, id: &str, generation: &str) -> Result<&InstallationRecord, String> {
        self.records
            .get(id)
            .filter(|r| {
                r.generation == generation
                    && r.retiring_at.is_none()
                    && r.files.as_ref().is_some_and(|p| p.manifest.id == id)
            })
            .ok_or_else(|| "Tool installation has changed".into())
    }

    fn current(&self, id: &str, generation: &str) -> Result<&InstallationRecord, String> {
        let record = self.installation(id, generation)?;
        if record.publisher.is_empty() {
            return Err("A signed plugin update is required".into());
        }
        if record.disabled || record.pending_focus_pause_at.is_some() {
            return Err("Plugin is disabled".into());
        }
        self.check_access(&record.files.as_ref().unwrap().manifest)?;
        Ok(record)
    }

    pub fn set_enabled(
        &mut self,
        id: &str,
        generation: &str,
        enabled: bool,
        locale: &str,
    ) -> Result<(), String> {
        let record = self.installation(id, generation)?;
        if enabled {
            self.check_access(&record.files.as_ref().unwrap().manifest)?;
        }
        let disabled = !enabled;
        if record.disabled == disabled {
            if disabled {
                self.retry_focus_pause(id);
            }
            return Ok(());
        }
        let mut next = record.clone();
        next.disabled = disabled;
        if enabled {
            // Verify and initialize before publishing any new deadlines or bindings.
            let package = self.read_installed(id)?;
            self.pause_pending_focus(id)?;
            next.pending_focus_pause_at = None;
            let (guest, response) =
                self.open_guest(&package, next.state, locale, next.requires_timer_restart)?;
            next.state = response.state;
            next.timer = response.timer;
            self.save(id, next)?;
            self.loaded.insert(id.into(), guest.commit());
        } else {
            // Persist the pause instant before touching the task database.
            // A failed task write must never restart timers or notifications.
            if record
                .files
                .as_ref()
                .unwrap()
                .manifest
                .capabilities
                .contains(&Capability::Focus)
            {
                next.pending_focus_pause_at = Some(now_ms());
            }
            next.timer = None;
            next.notice = None;
            self.save(id, next)?;
            self.loaded.remove(id);
            self.retry_focus_pause(id);
        }
        self.retry_at.remove(id);
        Ok(())
    }

    pub fn dispatch_panel_event(
        &mut self,
        id: &str,
        generation: &str,
        action: Option<String>,
        locale: &str,
    ) -> Result<Vec<Control>, String> {
        self.dispatch(
            id,
            generation,
            action.map_or(Event::Open, Event::Action),
            locale,
            now_ms(),
        )
    }

    pub fn select_tab(
        &mut self,
        id: &str,
        generation: &str,
        tab: String,
        locale: &str,
    ) -> Result<Vec<Control>, String> {
        let record = self.current(id, generation)?;
        if !package::identifier(&tab) || !record.files.as_ref().is_some_and(|p| p.manifest.api >= 4)
        {
            return Err("Unsupported plugin tab selection".into());
        }
        self.dispatch(id, generation, Event::SelectTab(tab), locale, now_ms())
    }

    pub fn submit(
        &mut self,
        id: &str,
        generation: &str,
        button: String,
        fields: BTreeMap<String, String>,
        locale: &str,
    ) -> Result<Vec<Control>, String> {
        if fields.len() > 32
            || fields
                .iter()
                .any(|(key, v)| !package::identifier(key) || v.len() > 4096)
        {
            return Err("Invalid tool form".into());
        }
        self.dispatch(
            id,
            generation,
            Event::Submit { id: button, fields },
            locale,
            now_ms(),
        )
    }

    fn dispatch(
        &mut self,
        id: &str,
        generation: &str,
        event: Event,
        locale: &str,
        now: i64,
    ) -> Result<Vec<Control>, String> {
        self.current(id, generation)?;
        let r = &self.records[id];
        let p = r.files.as_ref().unwrap();
        let due = matches!(event, Event::Due);
        let due_notice = if due
            && let Some(timer) = &r.timer
            && (timer.task.is_some() || !r.uses_reminder_queue())
        {
            Some(TimerNotice {
                id: id.into(),
                generation: generation.into(),
                at_ms: timer.at_ms,
                label: timer.label.clone(),
                task: timer
                    .task
                    .as_ref()
                    .map(|(kind, id)| (kind.clone(), *id, now)),
            })
        } else {
            None
        };
        let manifest = p.manifest.clone();
        let data = self.data_for(&p.manifest)?;
        let state = r.state.clone();
        let explicit_action = matches!(
            event,
            Event::Action(_)
                | Event::Submit { .. }
                | Event::Notification {
                    action: Some(_),
                    ..
                }
        );
        let handled_timer = matches!(
            &event,
            Event::Notification { notice, action: Some(_) }
                if matches!(notice.target, patina_plugin_sdk::notification::NoticeTarget::Timer | patina_plugin_sdk::notification::NoticeTarget::Focus { .. })
                    && r.notice.as_ref().is_some_and(|pending| pending.at_ms == notice.at_ms)
        );
        self.ensure_loaded(id)?;
        let result = invoke(
            self.loaded.get_mut(id).unwrap(),
            &manifest,
            state,
            event,
            locale,
            now,
            data.as_deref(),
        );
        let mut response = match result {
            Ok(response) => response,
            Err(e) => {
                self.loaded.remove(id);
                return Err(e);
            }
        };
        let current = &self.records[id];
        let requires_timer_restart =
            current.requires_timer_restart && !(explicit_action && response.timer.is_some());
        if requires_timer_restart {
            response.timer = None;
        }
        if due && response.timer.as_ref().is_some_and(|t| t.at_ms <= now) {
            return Err("A tool must advance its expired timer".into());
        }
        if requires_timer_restart != current.requires_timer_restart
            || response.state != current.state
            || response.timer != current.timer
            || due_notice.is_some()
            || handled_timer
        {
            let updated = InstallationRecord {
                requires_timer_restart,
                state: response.state,
                timer: response.timer,
                notice: if handled_timer {
                    None
                } else {
                    due_notice.or_else(|| current.notice.clone())
                },
                ..current.clone()
            };
            if let Err(e) = self.save(id, updated) {
                self.loaded.remove(id);
                return Err(e);
            }
        }
        Ok(response.panel)
    }

    pub fn uninstall(&mut self, id: &str, generation: &str) -> Result<(), String> {
        if let Some(at) = self
            .records
            .get(id)
            .filter(|r| r.generation == generation)
            .and_then(|r| r.retiring_at)
        {
            return self.finish_removal(id, at);
        }
        let record = self.installation(id, generation)?;
        let now = now_ms();
        self.save(
            id,
            InstallationRecord {
                retiring_at: Some(now),
                delete_data_on_removal: true,
                timer: None,
                notice: None,
                ..record.clone()
            },
        )?;
        self.finish_removal(id, now)
    }

    fn finish_removal(&mut self, id: &str, now: i64) -> Result<(), String> {
        let record = &self.records[id];
        let mut state = record.state.clone();
        let files = record
            .files
            .as_ref()
            .ok_or("Missing retiring installation")?;
        if files.manifest.id != id {
            return Err("Retiring plugin identity mismatch".into());
        }
        let mut owned = files.manifest.clone();
        for cap in &record.previous_capabilities {
            if !owned.capabilities.contains(cap) {
                owned.capabilities.push(*cap);
            }
        }
        let data = self.data_for(&files.manifest)?;
        if !record.delete_data_on_removal
            && let Some(data) = &data
        {
            data.suspend(now)?;
        }
        // A broken timer must still be removable.
        if !record.disabled
            && self.check_access(&files.manifest).is_ok()
            && files.manifest.capabilities.contains(&Capability::Timer)
            && let Ok(p) = self.read_installed(id)
            && let Ok(mut guest) = PreparedPlugin::new(self, &p)
            && let Ok(response) = invoke(
                &mut guest.loaded,
                &p.manifest,
                state.clone(),
                Event::Uninstall,
                "en-US",
                now,
                data.as_deref(),
            )
        {
            state = response.state;
        }
        if record.delete_data_on_removal {
            if let Some(data) = self.data_for(&owned)? {
                data.delete_data()?;
            }
            state = Value::Null;
        }
        self.save_installation(
            id,
            InstallationRecord {
                files: None,
                removed_release: self.matches_official(id, &record.publisher).then(|| {
                    official::Release {
                        version: files.manifest.version.clone(),
                        digest: files.digest,
                    }
                }),
                package: None,
                disabled: false,
                pending_focus_pause_at: None,
                requires_timer_restart: true,
                installed_from_file: record.installed_from_file,
                previous_capabilities: Vec::new(),
                generation: uuid::Uuid::new_v4().to_string(),
                state,
                timer: None,
                notice: None,
                retiring_at: None,
                delete_data_on_removal: false,
                publisher: record.publisher.clone(),
            },
            None,
        )?;
        #[cfg(windows)]
        cache::remove(&self.root, id);
        self.loaded.remove(id);
        self.retry_at.remove(id);
        Ok(())
    }

    pub fn next_deadline(&self) -> Option<i64> {
        self.records
            .iter()
            .filter(|(_, record)| self.runnable(record))
            .filter_map(|(id, record)| {
                record
                    .timer
                    .as_ref()
                    .map(|timer| timer.at_ms.max(*self.retry_at.get(id).unwrap_or(&0)))
            })
            .min()
    }

    pub fn notices(&self) -> Vec<TimerNotice> {
        self.records
            .iter()
            .filter_map(|(id, record)| {
                let notice = record.notice.as_ref()?;
                (notice.id == *id && self.current(id, &notice.generation).is_ok())
                    .then(|| notice.clone())
            })
            .collect()
    }

    pub fn uninstall_impact_labels(
        &self,
        id: &str,
        generation: &str,
        locale: &str,
    ) -> Result<Vec<String>, String> {
        let r = self.installation(id, generation)?;
        let manifest = &r.files.as_ref().unwrap().manifest;
        // Removal stays available while locked, but private task names stay hidden.
        if self.check_access(manifest).is_err() {
            return Ok(Vec::new());
        }
        let mut labels = Vec::new();
        if let Some(timer) = &r.timer {
            labels.push(timer.label.clone());
        }
        if let Some(notice) = &r.notice {
            labels.push(notice.label.clone());
        }
        if let Some(data) = self.data_for(manifest)? {
            labels.extend(data.uninstall_impact(locale, now_ms(), &manifest.name)?);
        }
        labels.sort();
        labels.dedup();
        Ok(labels)
    }

    pub fn acknowledge(&mut self, id: &str, generation: &str, at_ms: i64) -> Result<(), String> {
        let current = self.current(id, generation)?;
        if !current.notice.as_ref().is_some_and(|n| n.at_ms == at_ms) {
            return Err("Notification is no longer current".into());
        }
        self.save(
            id,
            InstallationRecord {
                notice: None,
                ..current.clone()
            },
        )
    }

    pub fn fire_due(&mut self, now: i64, locale: &str) -> Vec<(String, String)> {
        let due: Vec<_> = self
            .records
            .iter()
            .filter(|(_, record)| self.runnable(record))
            .filter_map(|(id, r)| {
                let timer = r.timer.as_ref()?;
                (timer.at_ms <= now && self.retry_at.get(id).is_none_or(|at| *at <= now))
                    .then(|| (id.clone(), r.generation.clone()))
            })
            .collect();
        let mut failures = Vec::new();
        for (id, generation) in due {
            if let Err(error) = self.dispatch(&id, &generation, Event::Due, locale, now) {
                self.retry_at.insert(id.clone(), now.saturating_add(5000));
                failures.push((id, error));
            } else {
                self.retry_at.remove(&id);
            }
        }
        failures
    }

    fn save(&mut self, id: &str, record: InstallationRecord) -> Result<(), String> {
        let old = self.records.insert(id.to_owned(), record);
        let result = (|| -> Result<(), String> {
            let mut tmp = tempfile::NamedTempFile::new_in(&self.root).map_err(|e| e.to_string())?;
            serde_json::to_writer(tmp.as_file_mut(), &self.records).map_err(|e| e.to_string())?;
            tmp.flush()
                .and_then(|_| tmp.as_file().sync_all())
                .map_err(|e| e.to_string())?;
            tmp.persist(self.root.join("tools.json"))
                .map_err(|e| e.to_string())?;
            Ok(())
        })();
        if result.is_err() {
            match old {
                Some(r) => {
                    self.records.insert(id.to_owned(), r);
                }
                None => {
                    self.records.remove(id);
                }
            }
        }
        result
    }
}

// Validate the module and panel export without linking or instantiating it.
// A module can have a start function that runs during instantiation.
fn validate_dormant_guest(package: &Package) -> Result<(), String> {
    let mut config = wasmtime::Config::new();
    config
        .cranelift_opt_level(wasmtime::OptLevel::None)
        .parallel_compilation(false);
    let engine = wasmtime::Engine::new(&config).map_err(|e| e.to_string())?;
    let module = wasmtime::Module::from_binary(&engine, package.validated_wasm()?)
        .map_err(|e| e.to_string())?;
    if let Some(wasmtime::ExternType::Func(entry)) = module.get_export(&package.manifest.entry) {
        let mut results = entry.results();
        if entry.params().next().is_none()
            && matches!(results.next(), None | Some(wasmtime::ValType::I32))
            && results.next().is_none()
        {
            return Ok(());
        }
    }
    Err("Invalid plugin entry point".into())
}

fn compile(package: &Package, cache_config: Option<&Path>) -> Result<CompiledPlugin, String> {
    let mut config = wasmtime::Config::new();
    config.cranelift_opt_level(wasmtime::OptLevel::None);
    let manifest = extism::Manifest::new([Wasm::data(package.validated_wasm()?)])
        .with_memory_max(256)
        .with_timeout(Duration::from_millis(250));
    // The temporary pool exits after compilation, including a Wasmtime cache miss.
    let workers = rayon::ThreadPoolBuilder::new()
        .thread_name(|index| format!("patina-wasm-{index}"))
        .build();
    if workers.is_err() {
        config.parallel_compilation(false);
    }
    let builder = PluginBuilder::new(manifest)
        .with_wasmtime_config(config)
        .with_wasi(false)
        .with_fuel_limit(5_000_000);
    let builder = match cache_config {
        Some(path) => builder.with_cache_config(path),
        None => builder.with_cache_disabled(),
    };
    match workers {
        Ok(pool) => pool.install(|| builder.compile()),
        Err(_) => builder.compile(),
    }
    .map_err(|error| error.to_string())
}

struct LoadedPlugin {
    wasm: Plugin,
    locales: Catalogs,
}

// Publish the disk entry only after the host accepts the installation.
// Failed upgrades and temporary uninstall guests drop their staged files.
struct PreparedPlugin {
    loaded: LoadedPlugin,
    #[cfg(windows)]
    pending: Option<cache::Pending>,
}

impl PreparedPlugin {
    fn new(_host: &Host, package: &Package) -> Result<Self, String> {
        #[cfg(windows)]
        let (compiled, pending) = match cache::load(_host, package) {
            Some(result) => result,
            None => (compile(package, None)?, None),
        };
        #[cfg(not(windows))]
        let compiled = compile(package, None)?;
        let wasm = Plugin::new_from_compiled(&compiled).map_err(|error| error.to_string())?;
        Ok(Self {
            loaded: LoadedPlugin {
                wasm,
                locales: package.locales.clone(),
            },
            #[cfg(windows)]
            pending,
        })
    }

    fn commit(self) -> LoadedPlugin {
        #[cfg(windows)]
        if let Some(pending) = self.pending {
            pending.commit();
        }
        self.loaded
    }
}

fn invoke(
    plugin: &mut LoadedPlugin,
    manifest: &Manifest,
    state: Value,
    event: Event,
    locale: &str,
    now_ms: i64,
    data: Option<&dyn CapabilityData>,
) -> Result<Response, String> {
    let can_mutate = matches!(
        event,
        Event::Action(_)
            | Event::Submit { .. }
            | Event::Due
            | Event::Notification {
                action: Some(_),
                ..
            }
    );
    let request = Request {
        messages: locales::select(&plugin.locales, locale),
        data: match data {
            Some(store) => store.read(locale, now_ms, &state)?,
            None => Value::Null,
        },
        state,
        event,
        locale: locale.into(),
        now_ms,
    };
    let input = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
    let bytes = plugin
        .wasm
        .call::<_, &[u8]>(&manifest.entry, input)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 256 * 1024 {
        return Err("Tool output exceeds 256 KiB".into());
    }
    let mut response: Response = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if let Some(timer) = &response.timer
        && (!manifest.capabilities.contains(&Capability::Timer)
            || timer.at_ms <= 0
            || !package::display_text(&timer.label, 256))
    {
        return Err("Invalid tool timer or missing timer capability".into());
    }
    let mut ids = HashSet::new();
    let mut has_page = false;
    if response.panel.len() > 256
        || !response.panel.iter().all(|c| match c {
            Control::Page(page) => {
                manifest.api >= 2
                    && !std::mem::replace(&mut has_page, true)
                    && layout::valid(
                        page,
                        &response.panel,
                        manifest.api,
                        manifest.capabilities.contains(&Capability::Reminders),
                    )
            }
            Control::Text(s) => s.len() <= 8192,
            Control::ListRow {
                id,
                title,
                detail,
                actions,
                ..
            } => {
                package::identifier(id)
                    && ids.insert(id)
                    && title.len() <= 4096
                    && detail.len() <= 4096
                    && actions.len() <= 8
                    && actions.iter().all(|(id, label)| {
                        package::identifier(id)
                            && ids.insert(id)
                            && package::display_text(label, 256)
                    })
            }
            Control::Clock { label, .. } => package::display_text(label, 256),
            Control::Select {
                id,
                label,
                value,
                choices,
            } => {
                package::identifier(id)
                    && ids.insert(id)
                    && package::display_text(label, 256)
                    && choices.len() <= 32
                    && choices.iter().any(|(v, _)| v == value)
                    && choices
                        .iter()
                        .all(|(v, n)| package::identifier(v) && package::display_text(n, 256))
            }
            Control::Input { id, label, value } => {
                package::identifier(id)
                    && ids.insert(id)
                    && package::display_text(label, 256)
                    && value.len() <= 4096
            }
            Control::Button { id, label } | Control::Submit { id, label } => {
                package::identifier(id) && ids.insert(id) && package::display_text(label, 256)
            }
        })
    {
        return Err("Invalid tool panel".into());
    }
    if response.reload && !can_mutate {
        return Err("Invalid recursive panel request".into());
    }
    if let Some(command) = response.command.take() {
        if !can_mutate {
            return Err("Tool reads cannot change task data".into());
        }
        let store = data.ok_or("Tool lacks task data access")?;
        store.apply(command, now_ms)?;
        return invoke(
            plugin,
            manifest,
            response.state,
            Event::Open,
            locale,
            now_ms,
            data,
        );
    }
    if response.reload {
        return invoke(
            plugin,
            manifest,
            response.state,
            Event::Open,
            locale,
            now_ms,
            data,
        );
    }
    Ok(response)
}

#[cfg(test)]
mod limits;

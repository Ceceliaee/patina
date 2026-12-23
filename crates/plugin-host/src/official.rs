use super::{
    Host, InstallError, InstallationRecord, Installed, Manifest, Package, Preview, now_ms,
    requires_binding,
};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{cmp::Ordering, path::Path};

/// Pinned Ed25519 key for all official Patina plugins.
pub const OFFICIAL_PUBLISHER: &str = "B68ddDEjMrBs60riTYK7CuLngVQM9pwxi+JpB/a/0x0=";

/// A single safe path and tag component. The ID alone never proves authorship.
pub fn official_slug(id: &str) -> Option<&str> {
    let slug = id.strip_prefix("patina.")?;
    if slug.len() > 48
        || !slug.as_bytes().first()?.is_ascii_lowercase()
        || slug.ends_with('-')
        || !slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || matches!(slug, "aux" | "con" | "nul" | "prn")
        || matches!(
            slug.as_bytes(),
            [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
        )
    {
        return None;
    }
    Some(slug)
}

// Only the preinstalled IDs were historically reserved. Existing local plugins
// keep their original publisher even if their ID later appears in the catalog.
pub(super) fn reserved(id: &str) -> bool {
    matches!(id, "patina.focus" | "patina.reminders")
}

pub(super) fn adds_capabilities(previous: &Manifest, candidate: &Manifest) -> bool {
    (candidate.requires_service && !previous.requires_service)
        || candidate
            .capabilities
            .iter()
            .any(|cap| !previous.capabilities.contains(cap))
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Release {
    pub version: String,
    pub digest: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Older,
    Conflicting,
    Identical,
    Newer,
}

fn parse(version: &str) -> Result<Version, String> {
    Version::parse(version).map_err(|_| "Invalid official plugin version".into())
}

impl InstallationRecord {
    // Only the two historical defaults can migrate an unclaimed record.
    // Never take over an installed local package or a publisher's tombstone.
    pub(super) fn legacy_default(&self, id: &str) -> bool {
        reserved(id)
            && self.publisher.is_empty()
            && (self.files.is_none() || !self.installed_from_file)
    }

    pub(super) fn can_replace_in_background(&self, id: &str) -> bool {
        self.retiring_at.is_none()
            && self.notice.is_none()
            && self.timer.as_ref().is_none_or(|timer| {
                id == "patina.reminders" && timer.task.is_none() && timer.at_ms > now_ms()
            })
    }
}

impl Host {
    pub(super) fn matches_official(&self, id: &str, publisher: &str) -> bool {
        publisher == self.official_publisher && official_slug(id).is_some()
    }

    /// Never offer a catalog entry over another publisher's installation or removal record.
    pub fn accepts_official(&self, id: &str) -> bool {
        official_slug(id).is_some()
            && self.records.get(id).is_none_or(|record| {
                record.publisher == self.official_publisher || record.legacy_default(id)
            })
    }

    /// A missing or unsigned installation needs an explicit signed download.
    /// A removal record never counts as an installation to repair.
    pub fn needs_official_repair(&self, id: &str) -> bool {
        self.records.get(id).is_some_and(|record| {
            record.files.is_some()
                && record.retiring_at.is_none()
                && (record.legacy_default(id)
                    || (self.matches_official(id, &record.publisher)
                        && self.read_installed(id).is_err()))
        })
    }

    fn release_floor(&self, id: &str) -> Option<(&str, &[u8; 32])> {
        let record = self.records.get(id)?;
        if !self.matches_official(id, &record.publisher) {
            return None;
        }
        if let Some(files) = &record.files {
            return Some((&files.manifest.version, &files.digest));
        }
        let removed = record.removed_release.as_ref()?;
        Some((&removed.version, &removed.digest))
    }

    /// Also covers a removed plugin. Equal versions still require a matching signed payload.
    pub fn official_version_floor(&self, id: &str) -> Option<&str> {
        self.release_floor(id).map(|(version, _)| version)
    }

    pub(super) fn compare_release(
        &self,
        manifest: &Manifest,
        candidate_digest: [u8; 32],
    ) -> Result<Change, String> {
        let candidate = parse(&manifest.version)?;
        let Some((previous, digest)) = self.release_floor(&manifest.id) else {
            return Ok(Change::Newer);
        };
        Ok(match candidate.cmp_precedence(&parse(previous)?) {
            Ordering::Less => Change::Older,
            Ordering::Equal if candidate_digest != *digest => Change::Conflicting,
            Ordering::Equal => Change::Identical,
            Ordering::Greater => Change::Newer,
        })
    }

    pub(super) fn check_candidate(&self, package: &Package) -> Result<(), String> {
        self.check_publisher(package)?;
        if !self.matches_official(&package.manifest.id, &package.publisher) {
            return Ok(());
        }
        match self.compare_release(&package.manifest, package.bundle_digest()?)? {
            Change::Older => Err("An older official plugin cannot replace a newer release".into()),
            Change::Conflicting => Err("Official plugin version has conflicting contents".into()),
            Change::Identical | Change::Newer => Ok(()),
        }
    }

    fn tracked_official(&self, id: &str) -> Option<&InstallationRecord> {
        let record = self.records.get(id)?;
        let manifest = &record.files.as_ref()?.manifest;
        (!record.installed_from_file
            && record.retiring_at.is_none()
            && manifest.id == id
            && self.matches_official(id, &record.publisher)
            && (!requires_binding(manifest) || self.provider.is_some()))
        .then_some(record)
    }

    /// Local development overrides and removed plugins stay out of scheduled checks.
    pub fn tracks_official_updates(&self, id: &str) -> bool {
        self.tracked_official(id).is_some()
    }

    /// Panel-only plugins do not need a task data provider to receive updates.
    pub fn official_installation(&self, id: &str) -> Option<Installed> {
        self.tracked_official(id)?.installed()
    }

    /// Eligibility is checked again at install time. The caller also checks persisted tasks.
    pub fn can_auto_update(&self, id: &str) -> bool {
        self.tracked_official(id)
            .is_some_and(|record| record.can_replace_in_background(id))
    }

    pub fn install_official(
        &mut self,
        path: &Path,
        preview: &Preview,
        locale: &str,
        automatic: bool,
    ) -> Result<Installed, InstallError> {
        let id = &preview.manifest.id;
        if !self.matches_official(id, &preview.publisher) {
            return Err(InstallError::Rejected("Unknown official plugin".into()));
        }
        if automatic
            && (!self.can_auto_update(id)
                || self.records[id]
                    .files
                    .as_ref()
                    .is_none_or(|old| adds_capabilities(&old.manifest, &preview.manifest)))
        {
            return Err(InstallError::Rejected(
                "Automatic update unavailable".into(),
            ));
        }
        // This re-opens the ZIP and compares its proof, manifest, hash and installation
        // generation with the exact preview that passed the checks above.
        self.install_checked(path, preview, locale, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{open as open_fixture_host, package as bundle};
    use crate::{Capability, CapabilityData, Timer, TimerNotice};
    use serde_json::Value;
    use std::{
        fs::{self, File},
        sync::Arc,
    };

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    struct Tasks(Value);

    fn bind(host: &mut Host, data: Value) -> Result<(), String> {
        host.set_data_provider(Box::new(move |_| Ok(Arc::new(Tasks(data.clone())))))
    }

    impl CapabilityData for Tasks {
        fn read(&self, _: &str, _: i64, _: &Value) -> Result<Value, String> {
            Ok(self.0.clone())
        }

        fn apply(&self, _: Value, _: i64) -> Result<(), String> {
            panic!("installation cannot mutate tasks")
        }

        fn suspend(&self, _: i64) -> Result<(), String> {
            panic!("installation cannot suspend tasks")
        }

        fn delete_data(&self) -> Result<(), String> {
            Ok(())
        }

        fn uninstall_impact(&self, _: &str, _: i64, _: &str) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn catalog_ids_are_single_portable_route_components() {
        for slug in ["a", "focus", "daily-notes2", "a--b", "com0", "lpt10"] {
            assert_eq!(official_slug(&format!("patina.{slug}")), Some(slug));
        }
        assert!(official_slug(&format!("patina.{}", "a".repeat(48))).is_some());
        assert!(official_slug(&format!("patina.{}", "a".repeat(49))).is_none());
        for id in [
            "",
            "patina",
            "patina.",
            "other.focus",
            "Patina.notes",
            "patina.A",
            "patina.1a",
            "patina.-a",
            "patina.a-",
            "patina.便签",
            "patina.a_b",
            "patina.a.b",
            "patina.a/b",
            "patina.a\\b",
            "patina.a%2f",
            "patina.a?b",
            "patina.a#b",
            "patina.a\n",
            "patina.con",
            "patina.nul",
            "patina.prn",
            "patina.aux",
            "patina.com1",
            "patina.lpt9",
        ] {
            assert_eq!(official_slug(id), None, "{id:?}");
        }
    }

    #[test]
    fn test_publisher_is_not_trusted_by_a_normal_host() -> TestResult {
        let dir = tempfile::tempdir()?;
        let zip = dir.path().join("focus.zip");
        let package = bundle("focus")?;
        assert_ne!(package.publisher, OFFICIAL_PUBLISHER);
        package.write_zip(File::create(&zip)?)?;

        let mut fixture = open_fixture_host(dir.path().join("fixture"))?;
        bind(&mut fixture, Value::Null)?;
        let preview = fixture.inspect(&zip)?;
        assert_eq!(preview.publisher, package.publisher);

        let mut host = Host::open(dir.path().join("normal"))?;
        bind(&mut host, Value::Null)?;
        assert!(matches!(host.inspect(&zip), Err(reason) if reason.contains("publisher")));
        assert!(
            host.install_official(&zip, &preview, "en-US", false)
                .is_err()
        );
        assert!(host.list().is_empty());
        Ok(())
    }

    #[test]
    fn non_bundled_panel_tracks_updates_and_keeps_its_publisher_after_removal() -> TestResult {
        let dir = tempfile::tempdir()?;
        let id = "patina.daily-notes";
        let mut host = Host::open(dir.path().into())?;
        assert!(host.accepts_official(id));
        assert!(!host.accepts_official("example.counter"));
        assert!(!host.tracks_official_updates(id));

        // Simulate a previous installation without generating a publisher signature.
        let mut manifest = bundle("focus")?.manifest;
        manifest.id = id.into();
        manifest.capabilities = vec![Capability::Panel];
        manifest.version = "1.1.0".into();
        let record = serde_json::from_value(serde_json::json!({
            "publisher": OFFICIAL_PUBLISHER, "generation": "previous", "state": 17,
            "files": {"manifest": manifest, "digest": vec![7u8; 32]}
        }))?;
        host.records.insert(id.into(), record);
        assert!(host.bound_installation(id).is_none());
        assert!(host.tracks_official_updates(id));
        assert!(host.can_auto_update(id));
        let installed = host.official_installation(id).unwrap();
        assert_eq!(installed.generation, "previous");
        assert_eq!(installed.manifest, manifest);
        assert_eq!(host.compare_release(&manifest, [7; 32])?, Change::Identical);
        assert_eq!(
            host.compare_release(&manifest, [8; 32])?,
            Change::Conflicting
        );
        manifest.version = "1.2.0".into();
        manifest.capabilities.push(Capability::Timer);
        let preview = Preview {
            manifest,
            release_notes: Default::default(),
            publisher: OFFICIAL_PUBLISHER.into(),
            replaces: Some(installed.generation.clone()),
            digest: String::new(),
        };
        assert!(matches!(
            host.install_official(dir.path(), &preview, "en-US", true),
            Err(InstallError::Rejected(reason)) if reason.contains("Automatic update")
        ));
        assert_eq!(host.records[id].state, 17);
        host.records.get_mut(id).unwrap().installed_from_file = true;
        assert!(host.accepts_official(id));
        assert!(!host.tracks_official_updates(id));
        host.uninstall(id, &installed.generation)?;
        drop(host);

        let mut host = Host::open(dir.path().into())?;
        assert!(host.accepts_official(id));
        assert_eq!(host.official_version_floor(id), Some("1.1.0"));
        assert!(!host.tracks_official_updates(id));
        let mut older = installed.manifest;
        older.version = "1.0.0".into();
        assert_eq!(host.compare_release(&older, [7; 32])?, Change::Older);
        host.records.get_mut(id).unwrap().publisher = "local-author".into();
        assert!(!host.accepts_official(id));
        assert!(host.official_version_floor(id).is_none());
        Ok(())
    }

    #[test]
    fn explicit_install_restores_the_same_signed_release_after_removal() -> TestResult {
        let dir = tempfile::tempdir()?;
        let zip = dir.path().join("focus.zip");
        let package = bundle("focus")?;
        let id = &package.manifest.id;
        package.write_zip(File::create(&zip)?)?;
        let mut host = open_fixture_host(dir.path().into())?;
        bind(&mut host, Value::Null)?;
        let preview = host.inspect(&zip)?;
        assert!(
            host.install_official(&zip, &preview, "en-US", true)
                .is_err()
        );
        let first = host.install_official(&zip, &preview, "en-US", false)?;
        assert!(host.can_auto_update(id));
        #[cfg(windows)]
        let artifact = dir.path().join("wasm-cache/plugin-patina.focus.bin");
        #[cfg(windows)]
        assert!(artifact.is_file());
        let mut stale = host.inspect(&zip)?;
        stale.digest.clear();
        assert!(matches!(
            host.install_official(&zip, &stale, "en-US", true),
            Err(InstallError::StalePreview)
        ));
        host.uninstall(id, &first.generation)?;
        #[cfg(windows)]
        assert!(!artifact.exists());
        drop(host);
        let mut host = open_fixture_host(dir.path().into())?;
        bind(&mut host, Value::Null)?;
        host.seed(package.clone(), "en-US")?;
        assert_eq!(
            host.official_version_floor(id),
            Some(package.manifest.version.as_str())
        );
        let preview = host.inspect(&zip)?;
        assert!(
            host.install_official(&zip, &preview, "en-US", true)
                .is_err()
        );
        assert!(host.list().is_empty());
        let restored = host.install_official(&zip, &preview, "en-US", false)?;
        assert_ne!(restored.generation, first.generation);
        Ok(())
    }

    #[test]
    fn official_floor_checks_semver_and_payload_without_restricting_other_plugins() -> TestResult {
        let dir = tempfile::tempdir()?;
        let mut host = open_fixture_host(dir.path().into())?;
        let package = bundle("focus")?;
        let id = &package.manifest.id;
        let mut candidate = package.clone();
        candidate.publisher = "unexpected".into();
        assert!(host.check_candidate(&candidate).is_err());
        candidate.manifest.id = "example.focus".into();
        candidate.manifest.version = "custom".into();
        host.check_candidate(&candidate)?;
        host.seed(package.clone(), "en-US")?;
        host.check_candidate(&package)?;
        candidate = package.clone();
        candidate.manifest.name.push('!');
        assert!(host.check_candidate(&candidate).is_err());
        candidate.manifest.version.push_str("+repacked");
        assert!(host.check_candidate(&candidate).is_err());
        candidate.manifest.version = "custom".into();
        assert!(host.check_candidate(&candidate).is_err());

        // A changed bundle at the same version may not silently replace a prior release.
        let record = host.records.get_mut(id).unwrap();
        record.files.as_mut().unwrap().digest = [9; 32];
        let generation = record.generation.clone();
        host.seed(package.clone(), "en-US")?;
        assert_eq!(host.records[id].generation, generation);
        assert!(host.check_candidate(&package).is_err());

        // Simulate a newer signed installation followed by a restart with the older desktop.
        let record = host.records.get_mut(id).unwrap();
        record.files.as_mut().unwrap().manifest.version = "99.0.0".into();
        host.seed(package.clone(), "en-US")?;
        assert_eq!(host.official_version_floor(id), Some("99.0.0"));
        assert!(host.check_candidate(&package).is_err());
        bind(&mut host, Value::Null)?;
        host.uninstall(id, &generation)?;
        drop(host);
        let mut host = open_fixture_host(dir.path().into())?;
        host.seed(package.clone(), "en-US")?;
        assert_eq!(host.official_version_floor(id), Some("99.0.0"));
        assert!(host.restore_default(package, "en-US").is_err());
        assert!(host.list().is_empty());
        Ok(())
    }

    #[test]
    fn identical_bundle_repairs_files_without_replacing_a_running_instance() -> TestResult {
        let dir = tempfile::tempdir()?;
        let id = "patina.focus";
        let package = bundle("focus")?;
        let mut host = open_fixture_host(dir.path().into())?;
        host.seed(package.clone(), "en-US")?;
        let mut record = host.records[id].clone();
        record.state = serde_json::json!({"task": 17});
        record.timer = Some(Timer {
            at_ms: i64::MAX,
            label: "in progress".into(),
            task: Some(("pomodoro".into(), 17)),
        });
        record.notice = Some(TimerNotice {
            id: id.into(),
            generation: record.generation.clone(),
            at_ms: 12,
            label: "earlier focus notification".into(),
            task: Some(("pomodoro".into(), 12, 12)),
        });
        let expected = serde_json::to_value(&record)?;
        host.save(id, record)?;
        drop(host);

        let installed = dir.path().join("plugins").join(id);
        fs::remove_file(installed.join("plugin.wasm"))?;
        let mut host = open_fixture_host(dir.path().into())?;
        bind(&mut host, Value::Null)?;
        assert!(!host.can_auto_update(id));
        assert!(host.read_installed(id).is_err());
        let mut invalid = package.clone();
        invalid.signature.clear();
        assert!(host.seed_if_idle(invalid, "en-US", true).is_err());
        assert!(host.read_installed(id).is_err());
        host.seed_if_idle(package.clone(), "en-US", true)?;
        assert_eq!(host.read_installed(id)?.wasm, package.wasm);
        assert_eq!(serde_json::to_value(&host.records[id])?, expected);
        drop(host);

        // Interrupted same-generation repair, between moving the old folder
        // aside and renaming the prepared copy into its final destination.
        let pending = dir.path().join(".plugin-change");
        fs::create_dir(&pending)?;
        fs::create_dir(pending.join("new"))?;
        fs::write(
            pending.join("change.json"),
            serde_json::to_vec(&serde_json::json!({
                "id":id, "generation":expected["generation"], "had_directory":true
            }))?,
        )?;
        fs::rename(installed, pending.join("old"))?;
        let host = open_fixture_host(dir.path().into())?;
        assert_eq!(host.read_installed(id)?.wasm, package.wasm);
        assert_eq!(serde_json::to_value(&host.records[id])?, expected);
        assert!(!pending.exists());
        Ok(())
    }

    #[test]
    fn stale_reminder_wake_does_not_block_a_future_update_after_restart() -> TestResult {
        let dir = tempfile::tempdir()?;
        let id = "patina.reminders";
        let package = bundle("reminders")?;
        let mut host = open_fixture_host(dir.path().into())?;
        host.seed(package.clone(), "en-US")?;
        let mut record = host.records[id].clone();
        let generation = record.generation.clone();
        record.notice = Some(TimerNotice {
            id: id.into(),
            generation: generation.clone(),
            at_ms: 1,
            label: "already confirmed".into(),
            task: None,
        });
        let old = record.files.as_mut().unwrap();
        old.manifest.version = "0.0.1".into();
        old.digest = [1; 32];
        host.save(id, record)?;
        drop(host);

        let mut host = open_fixture_host(dir.path().into())?;
        bind(&mut host, Value::Null)?;
        assert!(host.notices().is_empty());
        assert!(
            host.uninstall_impact_labels(id, &generation, "en-US")?
                .is_empty()
        );
        assert!(host.can_auto_update(id));
        host.seed_if_idle(package.clone(), "en-US", true)?;
        assert_eq!(host.records[id].generation, generation);
        host.seed_if_idle(package, "en-US", false)?;
        assert_ne!(host.records[id].generation, generation);
        Ok(())
    }

    #[test]
    fn purchase_gate_keeps_installation_and_preferences_without_running_the_plugin() -> TestResult {
        use ring::{rand::SystemRandom, signature::Ed25519KeyPair};
        let dir = tempfile::tempdir()?;
        let mut host = Host::open(dir.path().into())?;
        let scheduled = now_ms() + 600_000;
        let bind_tasks = |host: &mut Host| {
            bind(
                host,
                serde_json::json!({
                    "reminders": [{"id":1, "label":"scheduled", "status":"scheduled", "scheduled_at":scheduled}]
                }),
            )
        };
        bind_tasks(&mut host)?;
        let mut package = bundle("reminders")?;
        let id = "example.service";
        package.manifest.id = id.into();
        package.manifest.requires_service = true;
        let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        package.sign(&Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap())?;
        let zip = dir.path().join("paid.zip");
        package.write_zip(File::create(&zip)?)?;
        let preview = host.inspect(&zip)?;
        assert!(preview.manifest.requires_service);
        assert!(host.install(&zip, &preview, "en-US").is_err());
        host.set_owned_plugins(&["example.service-pro".into()]);
        assert!(host.install(&zip, &preview, "en-US").is_err());
        host.set_owned_plugins(&[id.into()]);
        let tool = host.install(&zip, &preview, "en-US")?;
        let generation = &tool.generation;
        assert_eq!(host.next_deadline(), Some(scheduled));
        assert!(host.loaded.contains_key(id));
        host.set_owned_plugins(&[id.into(), "example.other".into()]);
        assert!(host.loaded.contains_key(id));
        let before = fs::read(dir.path().join("tools.json"))?;
        host.set_owned_plugins(&["example.other".into()]);
        assert!(!host.loaded.contains_key(id));
        assert!(!host.list()[0].disabled);
        assert!(host.bound_installation(id).is_none());
        assert!(host.next_deadline().is_none());
        assert!(host.fire_due(scheduled, "en-US").is_empty());
        assert!(
            host.uninstall_impact_labels(id, generation, "en-US")?
                .is_empty()
        );
        assert!(
            host.dispatch_panel_event(id, generation, None, "en-US")
                .is_err()
        );
        assert!(host.set_enabled(id, generation, true, "en-US").is_err());
        assert_eq!(fs::read(dir.path().join("tools.json"))?, before);
        assert!(
            host.installation_directory(id, generation)?
                .join("manifest.json")
                .is_file()
        );
        assert!(host.installation_directory(id, "stale").is_err());
        assert!(host.installation_directory("..", generation).is_err());
        drop(host);
        let mut host = Host::open(dir.path().into())?;
        bind_tasks(&mut host)?;
        assert!(
            host.dispatch_panel_event(id, generation, None, "en-US")
                .is_err()
        );
        host.set_owned_plugins(&[id.into()]);
        host.dispatch_panel_event(id, generation, None, "en-US")?;
        assert!(host.bound_installation(id).is_some());
        host.set_enabled(id, generation, false, "en-US")?;
        host.set_owned_plugins(&[]);
        host.set_owned_plugins(&[id.into()]);
        assert!(host.list()[0].disabled);
        host.set_enabled(id, generation, true, "en-US")?;
        host.set_owned_plugins(&[]);
        assert!(
            host.dispatch_panel_event(id, generation, None, "en-US")
                .is_err()
        );
        host.uninstall_impact_labels(id, generation, "en-US")?;
        host.uninstall(id, generation)?;
        assert!(host.installation_directory(id, generation).is_err());
        Ok(())
    }

    #[test]
    fn revoking_one_purchase_only_pauses_its_native_focus_tasks() -> TestResult {
        let dir = tempfile::tempdir()?;
        let mut host = Host::open(dir.path().into())?;
        // Keep pending pauses visible, as when the task database is temporarily busy.
        host.set_data_provider(Box::new(|_| Err("Task database unavailable".into())))?;
        let package = bundle("focus")?;
        let mut manifest = package.manifest;
        for (id, at) in [("example.a", 10), ("example.b", 20), ("example.free", 30)] {
            manifest.id = id.into();
            manifest.requires_service = id != "example.free";
            let record = serde_json::from_value(serde_json::json!({
                "publisher": package.publisher, "generation": id, "state": null,
                "files": {"manifest": manifest, "digest": vec![7u8; 32]},
                "timer": {"at_ms": at, "label": "focus"},
            }))?;
            host.records.insert(id.into(), record);
        }
        host.set_owned_plugins(&["example.a".into(), "example.b".into()]);
        assert_eq!(host.providers(Capability::Focus).count(), 3);
        assert_eq!(host.next_deadline(), Some(10));
        host.set_owned_plugins(&["example.b".into()]);
        assert_eq!(host.pending_focus_pauses(), ["example.a"]);
        assert!(host.bound_installation("example.a").is_none());
        assert!(host.bound_installation("example.b").is_some());
        assert!(host.bound_installation("example.free").is_some());
        assert_eq!(host.next_deadline(), Some(20));
        host.set_owned_plugins(&[]);
        assert_eq!(host.pending_focus_pauses(), ["example.a", "example.b"]);
        assert_eq!(host.next_deadline(), Some(30));
        assert!(host.list().iter().all(|tool| !tool.disabled));
        Ok(())
    }

    #[test]
    fn disabled_reminders_keep_their_state_across_restart_update_and_enable() -> TestResult {
        let dir = tempfile::tempdir()?;
        let id = "patina.reminders";
        let package = bundle("reminders")?;
        let zip = dir.path().join("reminders.zip");
        package.write_zip(File::create(&zip)?)?;
        let mut host = open_fixture_host(dir.path().into())?;
        host.seed(package.clone(), "en-US")?;
        bind(&mut host, Value::Null)?;
        let record = host.records.get_mut(id).unwrap();
        let old = record.files.as_mut().unwrap();
        old.manifest.version = "0.0.1".into();
        old.digest = [7; 32];
        let original = record.generation.clone();
        record.state = serde_json::json!({"draft": 17});
        record.timer = Some(Timer {
            at_ms: 1,
            label: "scheduled".into(),
            task: None,
        });
        assert!(!host.list()[0].disabled);
        assert!(host.set_enabled(id, "stale", false, "en-US").is_err());
        assert_eq!(host.next_deadline(), Some(1));
        host.set_enabled(id, &original, false, "en-US")?;
        drop(host);

        let mut host = open_fixture_host(dir.path().into())?;
        host.set_data_provider(Box::new(|_| Err("Task data unavailable".into())))?;
        host.seed_if_idle(package.clone(), "en-US", true)?;
        assert!(host.list()[0].disabled);
        assert!(host.bound_installation(id).is_none());
        assert_eq!(host.providers(Capability::Reminders).count(), 0);
        assert_eq!(host.next_deadline(), None);
        assert!(host.fire_due(2, "en-US").is_empty());
        assert!(
            host.dispatch_panel_event(id, &original, None, "en-US")
                .is_err()
        );
        let preview = host.inspect(&zip)?;
        let updated = host.install_official(&zip, &preview, "en-US", false)?;
        assert!(updated.disabled);
        assert_ne!(updated.generation, original);
        assert_eq!(host.records[id].state["draft"], 17);
        assert!(!host.loaded.contains_key(id));
        assert!(host.set_enabled(id, &original, true, "en-US").is_err());
        assert!(
            host.set_enabled(id, &updated.generation, true, "en-US")
                .is_err()
        );
        assert!(host.list()[0].disabled);

        bind(
            &mut host,
            serde_json::json!({
                "reminders": [{"id":1, "label":"scheduled", "status":"scheduled", "scheduled_at":i64::MAX}]
            }),
        )?;
        host.set_enabled(id, &updated.generation, true, "en-US")?;
        assert!(!host.list()[0].disabled);
        assert_eq!(host.next_deadline(), Some(i64::MAX));
        assert!(host.bound_installation(id).is_some());
        host.set_enabled(id, &updated.generation, false, "en-US")?;
        assert!(!host.loaded.contains_key(id));
        host.uninstall_impact_labels(id, &updated.generation, "en-US")?;
        host.uninstall(id, &updated.generation)?;
        assert!(host.list().is_empty());
        assert!(!host.restore_default(package, "en-US")?.disabled);
        Ok(())
    }

    #[test]
    fn automatic_update_rechecks_the_current_installation_and_pending_work() -> TestResult {
        let dir = tempfile::tempdir()?;
        let mut host = open_fixture_host(dir.path().into())?;
        bind(&mut host, Value::Null)?;
        let future = Timer {
            at_ms: i64::MAX,
            label: "scheduled".into(),
            task: None,
        };
        host.seed(bundle("focus")?, "en-US")?;
        host.records.get_mut("patina.focus").unwrap().timer = Some(future.clone());
        assert!(!host.can_auto_update("patina.focus"));
        let package = bundle("reminders")?;
        let id = "patina.reminders";
        let zip = dir.path().join("reminders.zip");
        package.write_zip(File::create(&zip)?)?;
        host.seed(package.clone(), "en-US")?;
        let preview = host.inspect(&zip)?;
        let record = host.records.get_mut(id).unwrap();
        let generation = record.generation.clone();
        let previous = record.files.as_mut().unwrap();
        previous.digest = [0; 32];
        previous.manifest.version = "0.0.1".into();
        previous
            .manifest
            .capabilities
            .retain(|c| *c != Capability::Timer);
        host.seed(package, "en-US")?;
        assert_eq!(host.official_version_floor(id), Some("0.0.1"));
        assert!(matches!(
            host.install_official(&zip, &preview, "en-US", true),
            Err(InstallError::Rejected(reason)) if reason.contains("Automatic update")
        ));
        let record = host.records.get_mut(id).unwrap();
        record
            .files
            .as_mut()
            .unwrap()
            .manifest
            .capabilities
            .push(Capability::Timer);
        record.timer = Some(future);
        assert!(host.can_auto_update(id));
        #[cfg(windows)]
        let artifact = dir.path().join("wasm-cache/plugin-patina.reminders.bin");
        #[cfg(windows)]
        {
            fs::create_dir_all(artifact.parent().unwrap())?;
            fs::write(&artifact, b"previous version")?;
        }
        // The new guest sees no scheduled tasks. Losing the registered deadline must abort.
        assert!(matches!(
            host.install_official(&zip, &preview, "en-US", true),
            Err(InstallError::Rejected(reason)) if reason.contains("scheduled timer")
        ));
        assert_eq!(host.records[id].generation, generation);
        #[cfg(windows)]
        assert_eq!(fs::read(&artifact)?, b"previous version");
        assert_eq!(host.records[id].timer.as_ref().unwrap().at_ms, i64::MAX);
        bind(
            &mut host,
            serde_json::json!({
                "reminders": [{"id": 1, "label": "scheduled", "status": "scheduled", "scheduled_at": i64::MAX}]
            }),
        )?;
        let updated = host.install_official(&zip, &preview, "en-US", true)?;
        assert_ne!(updated.generation, generation);
        #[cfg(windows)]
        assert_ne!(fs::read(&artifact)?, b"previous version");
        assert_eq!(host.records[id].timer.as_ref().unwrap().at_ms, i64::MAX);
        let record = host.records.get_mut(id).unwrap();
        record.timer.as_mut().unwrap().at_ms = 1;
        assert!(!host.can_auto_update(id));
        let record = host.records.get_mut(id).unwrap();
        record.timer = None;
        record.notice = Some(TimerNotice {
            id: id.into(),
            generation: updated.generation,
            at_ms: 1,
            label: "pending".into(),
            task: None,
        });
        assert!(!host.can_auto_update(id));
        let record = host.records.get_mut(id).unwrap();
        record.notice = None;
        record.retiring_at = Some(1);
        assert!(!host.can_auto_update(id));
        let record = host.records.get_mut(id).unwrap();
        record.retiring_at = None;
        record.publisher = "other".into();
        assert!(!host.can_auto_update(id));
        Ok(())
    }
}

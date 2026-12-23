use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

pub(super) fn fixture() -> (Config, Value, Vec<u8>) {
    let config = serde_json::from_str(include_str!("../tests/fixtures/feed/config.json")).unwrap();
    let manifest =
        serde_json::from_str(include_str!("../tests/fixtures/feed/manifest.json")).unwrap();
    let payload = include_bytes!("../tests/fixtures/feed/payload.bin").to_vec();
    (config, manifest, payload)
}
fn parse(value: &Value, config: &Config, current: &str, target: Target) -> Result<Option<Release>> {
    manifest::parse(&serde_json::to_vec(value).unwrap(), config, current, target)
}

#[test]
fn desktop_progress_snapshot_keeps_its_wire_fields() {
    let mut wire = json!({
        "installed_version": "1.10.0",
        "phase": "Downloading",
        "release": null,
        "received": 4096,
        "error": null,
    });
    let legacy: Snapshot = serde_json::from_value(wire.clone()).unwrap();
    assert!(!legacy.automatic);
    assert_eq!(legacy.received_bytes, 4096);
    wire["automatic"] = json!(false);
    wire["background_install_supported"] = json!(false);
    assert_eq!(serde_json::to_value(legacy).unwrap(), wire);

    wire["automatic"] = json!(true);
    let automatic: Snapshot = serde_json::from_value(wire.clone()).unwrap();
    assert!(automatic.automatic);
    assert_eq!(serde_json::to_value(automatic).unwrap(), wire);
}

#[test]
fn verifies_bytes_and_binds_signed_identity() {
    let (config, mut value, payload) = fixture();
    let release = parse(&value, &config, "0.1.0", Target::X64)
        .unwrap()
        .unwrap();
    verify(&mut &payload[..], &release, &config).unwrap();
    let mut tampered = payload.clone();
    tampered[0] ^= 1;
    assert!(verify(&mut &tampered[..], &release, &config).is_err());
    assert!(verify(&mut &payload[..payload.len() - 1], &release, &config).is_err());
    let mut oversized = payload.clone();
    oversized.push(0);
    assert!(verify(&mut &oversized[..], &release, &config).is_err());
    value["version"] = json!("9.0.0");
    assert!(parse(&value, &config, "0.1.0", Target::X64).is_err());
    // Editing the cleartext trusted comment cannot forge its global signature.
    let signature = String::from_utf8(STANDARD.decode(&release.signature).unwrap())
        .unwrap()
        .replace("0.2.0", "9.0.0");
    value["platforms"]["windows-x86_64"]["signature"] = json!(STANDARD.encode(signature));
    let forged = parse(&value, &config, "0.1.0", Target::X64)
        .unwrap()
        .unwrap();
    assert!(verify(&mut &payload[..], &forged, &config).is_err());
}

#[test]
fn manifest_rejects_wrong_product_architecture_and_unsafe_sources() {
    let (config, value, _) = fixture();
    assert!(
        parse(&value, &config, "0.2.0", Target::X64)
            .unwrap()
            .is_none()
    );
    assert!(
        parse(&value, &config, "1.0.0", Target::X64)
            .unwrap()
            .is_none()
    );
    let mut x64_only = value.clone();
    x64_only["platforms"]
        .as_object_mut()
        .unwrap()
        .remove(Target::Arm64.key());
    assert!(parse(&x64_only, &config, "0.1.0", Target::Arm64).is_err());
    for (key, wrong) in [
        ("schema", json!(2)),
        ("application", json!("unrelated-application")),
        ("version", json!("garbage")),
    ] {
        let mut bad = value.clone();
        bad[key] = wrong;
        assert!(parse(&bad, &config, "0.1.0", Target::X64).is_err());
    }
    for url in [
        "http://updates.invalid/setup.exe",
        "https://user:password@updates.invalid/setup.exe",
        "file:///setup.exe",
        "https://updates.invalid/setup.exe#fragment",
    ] {
        let mut bad = value.clone();
        bad["platforms"]["windows-x86_64"]["url"] = json!(url);
        assert!(parse(&bad, &config, "0.1.0", Target::X64).is_err());
    }
    let mut prerelease = value.clone();
    prerelease["version"] = json!("0.3.0-beta.1");
    assert!(
        parse(&prerelease, &config, "0.1.0", Target::X64)
            .unwrap()
            .is_none()
    );
    for size in [0, manifest::MAX_INSTALLER + 1] {
        let mut bad = value.clone();
        bad["platforms"]["windows-x86_64"]["size"] = json!(size);
        assert!(parse(&bad, &config, "0.1.0", Target::X64).is_err());
    }
}

struct FixtureTransport {
    manifest: Vec<u8>,
    payload: Vec<u8>,
    calls: AtomicUsize,
}
impl Transport for FixtureTransport {
    fn get(
        &self,
        url: &str,
        limit: u64,
        output: &mut dyn Write,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if url.ends_with("unavailable") {
            return Err("fixture unavailable".into());
        }
        let data = if url.ends_with("manifest") || url.ends_with("/latest.json") {
            &self.manifest
        } else {
            &self.payload
        };
        if data.len() as u64 > limit {
            return Err("size limit".into());
        }
        // Keep requests in flight long enough to exercise duplicate-request handling.
        std::thread::sleep(Duration::from_millis(30));
        output.write_all(data).map_err(|e| e.to_string())?;
        progress(data.len() as u64);
        Ok(())
    }
}
pub(super) fn settled(service: &Service) -> Snapshot {
    let start = Instant::now();
    loop {
        let snapshot = service.snapshot();
        if !matches!(snapshot.phase, Phase::Checking | Phase::Downloading) {
            return snapshot;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "updater did not settle"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(debug_assertions)]
#[test]
fn local_window_fixture_downloads_offline() {
    let root = tempfile::tempdir().unwrap();
    let feed = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/feed");
    let service = crate::fixture::service(root.path().into(), &feed).unwrap();
    service.request(Request::Check).unwrap();
    let available = settled(&service);
    assert_eq!(available.phase, Phase::Available, "{:?}", available.error);
    assert_eq!(available.release.unwrap().version, "0.2.0");
    service.request(Request::Download).unwrap();
    let ready = settled(&service);
    assert_eq!(ready.phase, Phase::Ready, "{:?}", ready.error);
}

#[test]
fn checking_the_published_tauri_manifest_reports_current_without_a_download() {
    let root = tempfile::tempdir().unwrap();
    let config = Config::bundled();
    assert_eq!(
        config.endpoints,
        [
            "https://github.com/Ceceliaee/patina/releases/latest/download/latest.json",
            "https://downloads.ceceliaee.com/latest.json"
        ]
    );
    let published = include_bytes!("../tests/fixtures/tauri-1.10.0.json");
    for target in [Target::X64, Target::Arm64] {
        let transport = Arc::new(FixtureTransport {
            manifest: published.to_vec(),
            payload: vec![],
            calls: AtomicUsize::new(0),
        });
        let service = Service::new(
            "1.10.0",
            target,
            config.clone(),
            root.path().into(),
            transport.clone(),
        )
        .unwrap();
        service.request(Request::Check).unwrap();
        let snapshot = settled(&service);
        assert_eq!(snapshot.phase, Phase::Current, "{:?}", snapshot.error);
        assert!(snapshot.release.is_none());
        assert!(service.request(Request::Download).is_err());
        assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn tauri_check_never_offers_an_installer_or_accepts_a_broken_desktop_manifest() {
    let published: Value =
        serde_json::from_slice(include_bytes!("../tests/fixtures/tauri-1.10.0.json")).unwrap();
    let config = Config::bundled();
    let target = Target::X64;
    assert!(parse(&published, &config, "1.9.11", target).is_err());
    assert!(
        parse(&published, &config, "1.11.0", target)
            .unwrap()
            .is_none()
    );
    for (field, wrong) in [
        ("version", json!("1.11.0")),
        ("schema", json!(1)),
        ("application", json!("other")),
    ] {
        let mut manifest = published.clone();
        manifest[field] = wrong;
        assert!(parse(&manifest, &config, "1.10.0", target).is_err());
    }
    for (field, wrong) in [
        ("url", json!("https://example.com/other.exe")),
        ("signature", json!("broken")),
        ("size", json!(42)),
    ] {
        let mut manifest = published.clone();
        manifest["platforms"][target.key()][field] = wrong;
        assert!(parse(&manifest, &config, "1.10.0", target).is_err());
    }
}

#[test]
fn fallback_deduplicates_and_preserves_verified_download() {
    let root = tempfile::tempdir().unwrap();
    let (mut config, manifest, payload) = fixture();
    config
        .endpoints
        .insert(0, "https://updates.invalid/unavailable".into());
    let transport = Arc::new(FixtureTransport {
        manifest: serde_json::to_vec(&manifest).unwrap(),
        payload,
        calls: AtomicUsize::new(0),
    });
    let service = Service::new(
        "0.1.0",
        Target::X64,
        config,
        root.path().into(),
        transport.clone(),
    )
    .unwrap();
    assert!(service.request(Request::Download).is_err());
    service.request(Request::Check).unwrap();
    service.request(Request::Check).unwrap();
    assert_eq!(settled(&service).phase, Phase::Available);
    assert_eq!(transport.calls.load(Ordering::SeqCst), 2);
    service.request(Request::Download).unwrap();
    service.request(Request::Download).unwrap();
    let ready = settled(&service);
    assert_eq!(ready.phase, Phase::Ready);
    assert_eq!(ready.installed_version, "0.1.0");
    assert_eq!(ready.received_bytes, ready.release.unwrap().size);
    assert_eq!(transport.calls.load(Ordering::SeqCst), 3);
    assert_eq!(
        service.clone().request(Request::Status).unwrap().phase,
        Phase::Ready
    );
}

#[test]
fn only_missing_installer_responses_trigger_recovery() {
    assert!(matches!(
        InstallerFetch::from_status(200),
        Ok(InstallerFetch::Downloaded)
    ));
    for status in [404, 410] {
        assert!(matches!(
            InstallerFetch::from_status(status),
            Ok(InstallerFetch::Missing)
        ));
    }
    for status in [206, 403, 429, 503] {
        assert!(InstallerFetch::from_status(status).is_err());
    }
}

#[test]
fn retired_mirror_offer_refreshes_once_and_preserves_confirmation_on_restart() {
    struct Mirror {
        old: Vec<u8>,
        new: Vec<u8>,
        current: Vec<u8>,
        payload: Vec<u8>,
        checks: AtomicUsize,
        downloads: AtomicUsize,
        stays_stale: bool,
        offline: bool,
    }
    impl Transport for Mirror {
        fn get(
            &self,
            url: &str,
            _: u64,
            output: &mut dyn Write,
            _: &mut dyn FnMut(u64),
        ) -> Result<()> {
            if url.ends_with("unavailable") {
                return Err("primary offline".into());
            }
            assert!(url.ends_with("manifest"));
            let check = self.checks.fetch_add(1, Ordering::SeqCst);
            let manifest = match (self.stays_stale, check) {
                (_, 0) | (true, 1..=3) => &self.old,
                (false, 2) => &self.current,
                _ => &self.new,
            };
            output.write_all(manifest).map_err(|e| e.to_string())
        }
        fn get_installer(
            &self,
            url: &str,
            _: u64,
            output: &mut dyn Write,
            _: &mut dyn FnMut(u64),
        ) -> Result<InstallerFetch> {
            self.downloads.fetch_add(1, Ordering::SeqCst);
            if self.offline {
                return Err("offline".into());
            }
            if url.ends_with("retired.exe") {
                return Ok(InstallerFetch::Missing);
            }
            assert!(url.ends_with("setup.exe"));
            output.write_all(&self.payload).map_err(|e| e.to_string())?;
            Ok(InstallerFetch::Downloaded)
        }
    }
    for (stays_stale, offline) in [(false, false), (true, false), (false, true)] {
        let root = tempfile::tempdir().unwrap();
        let (mut config, mut manifest, payload) = fixture();
        config
            .endpoints
            .insert(0, "https://fixture.invalid/unavailable".into());
        // Both addresses use the signed test asset. The retired URL never returns bytes.
        let new = serde_json::to_vec(&manifest).unwrap();
        let mut current = manifest.clone();
        current["version"] = json!("0.1.0");
        manifest["platforms"]["windows-x86_64"]["url"] =
            json!("https://fixture.invalid/retired.exe");
        let mirror = Arc::new(Mirror {
            old: serde_json::to_vec(&manifest).unwrap(),
            new,
            current: serde_json::to_vec(&current).unwrap(),
            payload,
            checks: AtomicUsize::new(0),
            downloads: AtomicUsize::new(0),
            stays_stale,
            offline,
        });
        let open = || {
            Service::new(
                "0.1.0",
                Target::X64,
                config.clone(),
                root.path().into(),
                mirror.clone(),
            )
            .unwrap()
        };
        let service = open();
        service.check_when_due();
        assert_eq!(settled(&service).phase, Phase::Available);
        drop(service);

        let service = open();
        assert!(
            service
                .request(Request::Check)
                .unwrap()
                .release
                .unwrap()
                .url
                .ends_with("retired.exe")
        );
        assert_eq!(mirror.checks.load(Ordering::SeqCst), 1);
        service.request(Request::Download).unwrap();
        let result = settled(&service);
        assert_eq!(mirror.downloads.load(Ordering::SeqCst), 1);
        if offline {
            assert_eq!(result.phase, Phase::Failed);
            assert!(result.release.unwrap().url.ends_with("retired.exe"));
            assert_eq!(mirror.checks.load(Ordering::SeqCst), 1);
            service.request(Request::Recheck).unwrap();
            let manual = settled(&service);
            assert_eq!(manual.phase, Phase::Available);
            assert!(manual.release.unwrap().url.ends_with("setup.exe"));
            assert_eq!(mirror.checks.load(Ordering::SeqCst), 2);
            continue;
        }
        assert_eq!(mirror.checks.load(Ordering::SeqCst), 2);
        if stays_stale {
            assert_eq!(result.phase, Phase::Failed);
            assert!(result.release.is_none());
            assert!(service.request(Request::Download).is_err());
            service.request(Request::Recheck).unwrap();
            assert_eq!(settled(&service).phase, Phase::Failed);
            assert!(service.request(Request::Download).is_err());
            drop(service);
            let restarted = open();
            restarted.check_when_due();
            assert_eq!(restarted.snapshot().phase, Phase::Idle);
            assert!(restarted.snapshot().release.is_none());
            restarted.request(Request::Recheck).unwrap();
            assert_eq!(settled(&restarted).phase, Phase::Failed);
            assert!(restarted.request(Request::Download).is_err());
            restarted.request(Request::Recheck).unwrap();
            let manual = settled(&restarted);
            assert_eq!(manual.phase, Phase::Available);
            assert!(manual.confirmation_required);
            assert_eq!(mirror.checks.load(Ordering::SeqCst), 5);
            assert_eq!(mirror.downloads.load(Ordering::SeqCst), 1);
            continue;
        }
        assert_eq!(result.phase, Phase::Available);
        assert!(result.confirmation_required);
        assert!(result.release.unwrap().url.ends_with("setup.exe"));
        drop(service);

        let service = open();
        service.set_automatic(true);
        service.resume_background_download();
        assert!(service.snapshot().confirmation_required);
        assert_eq!(service.snapshot().phase, Phase::Available);
        assert_eq!(mirror.downloads.load(Ordering::SeqCst), 1);
        // A lagging mirror reporting Current must not release the hold across a restart.
        service.request(Request::Recheck).unwrap();
        assert_eq!(settled(&service).phase, Phase::Current);
        drop(service);
        let service = open();
        service.set_automatic(true);
        service.request(Request::Recheck).unwrap();
        assert!(settled(&service).confirmation_required);
        service.resume_background_download();
        assert_eq!(service.snapshot().phase, Phase::Available);
        assert_eq!(mirror.downloads.load(Ordering::SeqCst), 1);
        service.request(Request::Download).unwrap();
        assert_eq!(settled(&service).phase, Phase::Ready);
        assert!(
            service
                .begin_background_install(
                    std::path::Path::new("test.exe"),
                    BackgroundWindows::Tray,
                    || panic!("must wait for confirmation")
                )
                .is_err()
        );
        service.check_when_due();
        assert_eq!(service.snapshot().phase, Phase::Ready);
        assert_eq!(mirror.checks.load(Ordering::SeqCst), 4);
        assert_eq!(mirror.downloads.load(Ordering::SeqCst), 2);
    }
}

#[test]
fn invalid_download_never_becomes_installable_and_cleans_staging() {
    let root = tempfile::tempdir().unwrap();
    let (config, manifest, mut payload) = fixture();
    payload[0] ^= 1;
    let transport = Arc::new(FixtureTransport {
        manifest: serde_json::to_vec(&manifest).unwrap(),
        payload,
        calls: AtomicUsize::new(0),
    });
    let service = Service::new(
        "0.1.0",
        Target::X64,
        config,
        root.path().into(),
        transport.clone(),
    )
    .unwrap();
    service.request(Request::Check).unwrap();
    settled(&service);
    service.request(Request::Download).unwrap();
    assert_eq!(settled(&service).phase, Phase::Failed);
    assert_eq!(transport.calls.load(Ordering::SeqCst), 2);
    assert!(service.snapshot().release.is_some());
    assert!(
        service
            .begin_install(std::path::Path::new("test.exe"))
            .is_err()
    );
    assert!(std::fs::read_dir(root.path()).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("pending-")
    }));
}

#[test]
fn a_successful_check_survives_restart_and_manual_check_bypasses_the_day_limit() {
    let root = tempfile::tempdir().unwrap();
    let (config, manifest, payload) = fixture();
    let transport = Arc::new(FixtureTransport {
        manifest: serde_json::to_vec(&manifest).unwrap(),
        payload,
        calls: AtomicUsize::new(0),
    });
    let service = |current| {
        Service::new(
            current,
            Target::X64,
            config.clone(),
            root.path().into(),
            transport.clone(),
        )
        .unwrap()
    };
    let first = service("0.1.0");
    first.check_when_due();
    first.check_when_due();
    assert_eq!(settled(&first).phase, Phase::Available);
    drop(first);
    let reopened = service("0.1.0");
    assert_eq!(reopened.snapshot().release.unwrap().version, "0.2.0");
    reopened.check_when_due();
    assert_eq!(reopened.snapshot().phase, Phase::Available);
    assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
    reopened.request(Request::Check).unwrap();
    assert_eq!(settled(&reopened).phase, Phase::Available);
    assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
    drop(reopened);
    let upgraded = service("0.2.0");
    upgraded.check_when_due();
    assert_eq!(upgraded.snapshot().phase, Phase::Current);
    assert!(upgraded.snapshot().release.is_none());
    upgraded.request(Request::Check).unwrap();
    assert_eq!(settled(&upgraded).phase, Phase::Current);
    assert_eq!(transport.calls.load(Ordering::SeqCst), 2);
}

#[test]
fn enabling_automatic_updates_downloads_one_verified_package_for_new_and_cached_offers() {
    for cached in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let (config, manifest, payload) = fixture();
        let transport = Arc::new(FixtureTransport {
            manifest: serde_json::to_vec(&manifest).unwrap(),
            payload,
            calls: AtomicUsize::new(0),
        });
        let open = || {
            Service::new(
                "0.1.0",
                Target::X64,
                config.clone(),
                root.path().into(),
                transport.clone(),
            )
            .unwrap()
        };
        if cached {
            let service = open();
            service.check_when_due();
            assert_eq!(settled(&service).phase, Phase::Available);
        }
        let service = open();
        service.set_automatic(true);
        service.check_when_due();
        let deadline = Instant::now() + Duration::from_secs(5);
        while service.snapshot().phase != Phase::Ready {
            assert!(Instant::now() < deadline, "{:?}", service.snapshot());
            std::thread::sleep(Duration::from_millis(5));
        }
        service.set_automatic(false);
        assert!(
            service
                .begin_background_install(
                    std::path::Path::new("test.exe"),
                    BackgroundWindows::Tray,
                    || true
                )
                .is_err()
        );
        assert_eq!(service.snapshot().phase, Phase::Ready);
        assert_eq!(transport.calls.load(Ordering::SeqCst), 2);
    }
}

pub(super) fn ready_service(root: &std::path::Path) -> Service {
    let (config, manifest, payload) = fixture();
    let transport = Arc::new(FixtureTransport {
        manifest: serde_json::to_vec(&manifest).unwrap(),
        payload,
        calls: AtomicUsize::new(0),
    });
    let service = Service::new("0.1.0", Target::X64, config, root.into(), transport).unwrap();
    service.request(Request::Check).unwrap();
    settled(&service);
    service.request(Request::Download).unwrap();
    assert_eq!(settled(&service).phase, Phase::Ready);
    service
}

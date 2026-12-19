use super::catalog::{Index, eligible, r2_base};
use super::official::Official;
use super::*;
use crate::bundled_tools::package;
use crate::tool_events::ToolEvents;
use patina_plugin_host::Preview;
use patina_updater::Transport;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};
use std::sync::Mutex;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn plugin_root() -> String {
    format!("{}/plugins", r2_base())
}

fn catalog_url() -> String {
    format!("{}/catalog.json", plugin_root())
}

#[test]
fn plugins_use_the_dedicated_download_origin() {
    assert_eq!(
        catalog_url(),
        "https://downloads.ceceliaee.com/plugins/catalog.json"
    );
}

#[derive(Clone)]
struct Sources {
    index: Vec<u8>,
    archive: Vec<u8>,
    urls: Arc<Mutex<Vec<String>>>,
}

impl Sources {
    fn fixture(id: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let package = package(id)?;
        let mut bytes = Cursor::new(Vec::new());
        package.write_zip(&mut bytes)?;
        let archive = bytes.into_inner();
        let manifest = &package.manifest;
        let index = json!({
            "schema":2, "revision":2, "withdrawn":[],
            "plugins":[{"id":id, "version":manifest.version, "api":manifest.api,
                "name":manifest.name, "sha256":format!("{:x}", Sha256::digest(&archive))}]
        });
        Ok(Self {
            index: serde_json::to_vec(&index)?,
            archive,
            urls: Default::default(),
        })
    }

    fn withdraw(&mut self, id: &str) {
        let mut next: serde_json::Value = serde_json::from_slice(&self.index).unwrap();
        let entries = next["plugins"].as_array_mut().unwrap();
        let position = entries.iter().position(|entry| entry["id"] == id).unwrap();
        let old = entries.remove(position);
        next["withdrawn"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":id,"through":old["version"]}));
        next["revision"] = (next["revision"].as_u64().unwrap() + 1).into();
        self.index = serde_json::to_vec(&next).unwrap();
    }

    fn preview(
        &self,
        updates: &mut Official,
        host: &Host,
        id: &str,
    ) -> Result<Preview, RequestError> {
        let (tx, rx) = mpsc::sync_channel(1);
        let jobs = Arc::new(tx);
        let (reply, channel) = async_channel::bounded(1);
        updates.prepare(host, id, &Arc::downgrade(&jobs), reply, self.clone())?;
        let Message::Prepared(result) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
            panic!("expected a completed plugin download")
        };
        updates.prepared(host, *result);
        let Reply::Preview(preview) = channel.try_recv().unwrap()? else {
            panic!("expected a plugin preview")
        };
        Ok(preview)
    }
}

impl Transport for Sources {
    fn get(
        &self,
        url: &str,
        limit: u64,
        out: &mut dyn Write,
        _: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        self.urls.lock().unwrap().push(url.to_owned());
        let bytes = if url == catalog_url() {
            assert_eq!(limit, 128 * 1024);
            &self.index
        } else {
            assert!(url.starts_with(&format!("{}/", plugin_root())) && url.ends_with(".zip"));
            assert_eq!(limit, 8 * 1024 * 1024);
            &self.archive
        };
        if bytes.is_empty() {
            return Err("R2 object unavailable".into());
        }
        out.write_all(bytes).map_err(|e| e.to_string())
    }
}

#[test]
fn signed_downloads_use_only_stable_pinned_routes() -> TestResult {
    for (id, slug) in [("patina.focus", "focus"), ("patina.reminders", "reminders")] {
        let fixture = Sources::fixture(id)?;
        let index = Index::parse(&fixture.index)?;
        let entry = index.compatible().find(|e| e.id == id).unwrap();
        let version = &entry.version;
        assert!(!eligible(version, Some(version), true));
        assert!(eligible(version, Some(version), false));
        assert!(eligible(version, Some("0.0.1"), true));
        assert!(!eligible(version, Some("99.0.0"), false));
        let offer = entry.download(&fixture)?;
        assert_eq!(offer.manifest.id, id);
        assert_eq!(
            *fixture.urls.lock().unwrap(),
            [format!("{}/{slug}/{version}/{id}.zip", plugin_root())]
        );
    }
    Ok(())
}

#[test]
fn unavailable_or_invalid_r2_objects_never_trigger_a_fallback() -> TestResult {
    let id = "patina.reminders";
    let mut sources = Sources::fixture(id)?;
    let index = Index::fetch(&sources, None)?;
    assert_eq!(*sources.urls.lock().unwrap(), [catalog_url()]);
    let entry = index.compatible().find(|e| e.id == id).unwrap();
    let url = format!("{}/reminders/{}/{id}.zip", plugin_root(), entry.version);
    for archive in [vec![], Sources::fixture("patina.focus")?.archive] {
        sources.archive = archive;
        sources.urls.lock().unwrap().clear();
        assert!(entry.download(&sources).is_err());
        assert_eq!(
            sources.urls.lock().unwrap().as_slice(),
            std::slice::from_ref(&url)
        );
    }
    let mut stale = index.clone();
    stale.revision -= 1;
    stale.plugins.retain(|e| e.id != id);
    for bytes in [vec![], b"{}".to_vec(), serde_json::to_vec(&stale)?] {
        sources.index = bytes;
        sources.urls.lock().unwrap().clear();
        assert!(Index::fetch(&sources, Some(&index)).is_err());
        assert_eq!(*sources.urls.lock().unwrap(), [catalog_url()]);
    }
    sources.index = serde_json::to_vec(&index)?;
    assert_eq!(Index::fetch(&sources, Some(&stale))?, index);
    assert_eq!(Index::fetch(&sources, Some(&index))?, index);
    Ok(())
}

#[test]
fn snapshots_reject_legacy_and_invalid_withdrawals() -> TestResult {
    let valid = json!({"schema":2, "revision":1, "plugins":[], "withdrawn":[]});
    let parse = |v: &serde_json::Value| Index::parse(&serde_json::to_vec(v).unwrap());
    assert!(parse(&valid)?.plugins.is_empty());
    assert!(parse(&json!({"schema":1,"plugins":[]})).is_err());
    for (key, value) in [
        ("schema", json!(1)),
        ("revision", json!(0)),
        ("revision", json!(-1)),
        ("revision", json!(1.5)),
        ("extra", json!(true)),
        (
            "withdrawn",
            json!([{"id":"patina.a","through":"1.0.0","url":"bad"}]),
        ),
        ("withdrawn", json!([{"id":"patina.aux","through":"1.0.0"}])),
        (
            "withdrawn",
            json!([{"id":"patina.a","through":"1.0.0-dev"}]),
        ),
        (
            "withdrawn",
            json!([{"id":"patina.a","through":"1.0.0"},{"id":"patina.a","through":"2.0.0"}]),
        ),
        (
            "withdrawn",
            json!(
                (0..257)
                    .map(|n| json!({"id":format!("patina.a{n}"), "through":"1.0.0"}))
                    .collect::<Vec<_>>()
            ),
        ),
    ] {
        let mut bad = valid.clone();
        bad[key] = value;
        assert!(parse(&bad).is_err(), "unexpectedly accepted {key}");
    }
    Ok(())
}

#[test]
fn snapshots_pin_versions_and_keep_withdrawals_across_repairs() -> TestResult {
    let id = "patina.focus";
    let mut sources = Sources::fixture(id)?;
    let published = Index::parse(&sources.index)?;
    let mut next = published.clone();
    next.plugins[0].sha256 = "0".repeat(64);
    let mut upgraded = published.clone();
    upgraded.revision += 1;
    upgraded.plugins[0].version = "99.0.0".into();
    let mut upgrade = sources.clone();
    upgrade.index = serde_json::to_vec(&upgraded)?;
    assert_eq!(Index::fetch(&upgrade, Some(&published))?, upgraded);
    let mut bad = vec![next.clone()];
    next.revision += 1;
    bad.push(next.clone());
    next.plugins[0].version = "0.0.1".into();
    bad.push(next.clone());
    next.plugins.clear();
    bad.push(next);
    for invalid in bad {
        let mut invalid_source = sources.clone();
        invalid_source.index = serde_json::to_vec(&invalid)?;
        assert!(Index::fetch(&invalid_source, Some(&published)).is_err());
    }
    sources.withdraw(id);
    let withdrawn = Index::fetch(&sources, Some(&published))?;
    assert!(withdrawn.plugins.is_empty());
    assert!(withdrawn.withdraws(id, "0.0.1"));
    assert!(withdrawn.withdraws(id, &published.plugins[0].version));
    let mut repair = withdrawn.clone();
    repair.revision += 1;
    repair.plugins = published.plugins.clone();
    assert!(Index::parse(&serde_json::to_vec(&repair)?).is_err());
    repair.plugins[0].version = "99.0.0".into();
    sources.index = serde_json::to_vec(&repair)?;
    assert_eq!(Index::fetch(&sources, Some(&withdrawn))?, repair);
    let mut invalid = serde_json::to_value(&repair)?;
    invalid["revision"] = (repair.revision + 1).into();
    for removals in [json!([]), json!([{"id":id,"through":"0.0.1"}])] {
        invalid["withdrawn"] = removals;
        sources.index = serde_json::to_vec(&invalid)?;
        assert!(Index::fetch(&sources, Some(&repair)).is_err());
    }
    Ok(())
}

#[test]
fn catalog_rejects_untrusted_routes_and_never_substitutes_a_different_package() -> TestResult {
    let base = json!({"id":"patina.notes", "version":"1.0.0", "name":"Notes", "api":8, "sha256":"a".repeat(64)});
    let parse = |items| {
        Index::parse(
            &serde_json::to_vec(&json!({"schema":2,"revision":1,"plugins":items,"withdrawn":[]}))
                .unwrap(),
        )
    };
    for (field, bad) in [
        ("id", "patina.a/../../b"),
        ("id", "patina.com2"),
        ("version", "1.2.3?url=bad"),
        ("version", "0.0.1-rc"),
        ("version", "1.0.0+meta"),
        ("version", "01.0.0"),
        ("sha256", "bad"),
        ("url", "https://example.com"),
        ("name", "x\u{202e}a"),
        ("name", "a\nb"),
    ] {
        let mut item = base.clone();
        item[field] = bad.into();
        assert!(parse(vec![item]).is_err());
    }
    for hash in [
        "A".repeat(64),
        "g".repeat(64),
        "a".repeat(63),
        "a".repeat(65),
    ] {
        let mut item = base.clone();
        item["sha256"] = hash.into();
        assert!(parse(vec![item]).is_err());
    }
    assert!(parse(vec![base.clone(), base.clone()]).is_err());
    assert!(Index::parse(&vec![b' '; 128 * 1024 + 1]).is_err());
    let items: Vec<_> = (0..257)
        .map(|i| {
            let mut item = base.clone();
            item["id"] = format!("patina.notes{i}").into();
            item
        })
        .collect();
    assert!(parse(items).is_err());
    let mut sources = Sources::fixture("patina.focus")?;
    let mut unknown = base.clone();
    unknown["api"] = 9.into();
    assert_eq!(parse(vec![unknown])?.compatible().count(), 0);
    assert!(parse(vec![base])?.plugins[0].download(&sources).is_err());
    let mut item = Index::parse(&sources.index)?
        .plugins
        .into_iter()
        .find(|e| e.id == "patina.focus")
        .unwrap();
    let digest = item.sha256.clone();
    item.sha256 = "0".repeat(64);
    assert!(
        item.download(&sources).is_err(),
        "a valid signature alone cannot substitute a different ZIP"
    );
    item.sha256 = digest;
    assert!(!item.requires_service);
    item.requires_service = true;
    assert!(
        item.download(&sources).is_err(),
        "the service flag must agree with the signed manifest"
    );
    item.requires_service = false;
    item.name = "Fake".into();
    assert!(item.download(&sources).is_err());
    sources.archive.truncate(100);
    assert!(item.download(&sources).is_err());
    Ok(())
}

#[test]
fn first_market_selection_must_still_match_the_online_listing_before_download() -> TestResult {
    let id = "patina.focus";
    let source = Sources::fixture(id)?;
    let changed_api = if package(id)?.manifest.api == 7 { 8 } else { 7 };
    for (field, replacement) in [
        ("id", json!("patina.other")),
        ("version", json!("99.0.0")),
        ("name", json!("Other")),
        ("api", json!(changed_api)),
        ("requires_service", json!(true)),
    ] {
        let tmp = tempfile::tempdir()?;
        let host = open_fixture_host(tmp.path().to_owned())?;
        let mut updates = Official::open(tmp.path());
        let mut changed = source.clone();
        changed.urls.lock().unwrap().clear();
        let mut index: serde_json::Value = serde_json::from_slice(&changed.index)?;
        assert_ne!(index["plugins"][0][field], replacement);
        index["plugins"][0][field] = replacement;
        changed.index = serde_json::to_vec(&index)?;
        assert!(
            matches!(
                changed.preview(&mut updates, &host, id),
                Err(RequestError::Conflict(_))
            ),
            "changed {field}"
        );
        assert_eq!(*changed.urls.lock().unwrap(), [catalog_url()]);
        assert!(host.list().is_empty());
    }
    Ok(())
}

#[test]
fn matching_catalog_digest_does_not_authorize_another_publisher() -> TestResult {
    use ring::{rand::SystemRandom, signature::Ed25519KeyPair};
    let id = "patina.focus";
    let mut source = Sources::fixture(id)?;
    let mut other = package(id)?;
    let private = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    other.sign(&Ed25519KeyPair::from_pkcs8(private.as_ref()).unwrap())?;
    let mut out = Cursor::new(Vec::new());
    other.write_zip(&mut out)?;
    source.archive = out.into_inner();
    let mut index = Index::parse(&source.index)?;
    index.plugins[0].sha256 = format!("{:x}", Sha256::digest(&source.archive));
    assert!(index.plugins[0].download(&source).is_err());
    assert_eq!(source.urls.lock().unwrap().len(), 1);
    Ok(())
}

#[test]
fn new_plugins_are_discovered_without_fetching_zips_or_requiring_an_account() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let host = open_fixture_host(tmp.path().into())?;
    let mut official = Official::open(tmp.path());
    let mut source = Sources::fixture("patina.focus")?;
    let mut data: serde_json::Value = serde_json::from_slice(&source.index)?;
    let digest = data["plugins"][0]["sha256"].clone();
    data["plugins"].as_array_mut().unwrap().push(json!({
        "id":"patina.notes", "name":"Notes", "version":"1.0.0", "api":8, "sha256":digest
    }));
    source.index = serde_json::to_vec(&data)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let tx = Arc::new(tx);
    let jobs = Arc::downgrade(&tx);
    let check = |official: &mut Official, source: Sources| -> ResultValue {
        let (reply, channel) = async_channel::bounded(1);
        official.check(&jobs, reply, source)?;
        let Message::Checked(res) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
            panic!()
        };
        official.finish(&host, res);
        channel.try_recv().unwrap()
    };
    let Reply::OfficialStatus(status) = check(&mut official, source.clone())? else {
        panic!()
    };
    assert!(!status.account.configured);
    assert!(status.last_checked_ms.is_some());
    assert!(status.available.iter().any(|s| s.id == "patina.notes"));
    assert_eq!(*source.urls.lock().unwrap(), [catalog_url()]);
    let mut reopened = Official::open(tmp.path());
    source.index = b"bad data".to_vec();
    assert!(check(&mut reopened, source.clone()).is_err());
    let Reply::OfficialStatus(cached) = reopened.status(&host)? else {
        panic!()
    };
    assert!(cached.available.iter().any(|s| s.id == "patina.notes"));
    assert_eq!(cached.last_checked_ms, status.last_checked_ms);
    let prepare_notes = |official: &mut Official, source: &Sources| {
        source.urls.lock().unwrap().clear();
        source.preview(official, &host, "patina.notes")
    };
    assert!(
        prepare_notes(&mut reopened, &source).is_err(),
        "browsing a cached entry cannot authorize a download while R2 is unavailable"
    );
    assert_eq!(*source.urls.lock().unwrap(), [catalog_url()]);
    source.index = serde_json::to_vec(&data)?;
    assert!(
        prepare_notes(&mut reopened, &source).is_err(),
        "another plugin's valid signature is insufficient"
    );
    assert_eq!(
        *source.urls.lock().unwrap(),
        [
            catalog_url(),
            format!("{}/notes/1.0.0/patina.notes.zip", plugin_root())
        ]
    );
    assert!(host.list().is_empty());
    source.withdraw("patina.notes");
    assert!(
        matches!(
            prepare_notes(&mut reopened, &source),
            Err(RequestError::Conflict(_))
        ),
        "withdrawn after browsing"
    );
    assert_eq!(*source.urls.lock().unwrap(), [catalog_url()]);
    let Reply::OfficialStatus(after_click) = Official::open(tmp.path()).status(&host)? else {
        panic!()
    };
    assert!(!after_click.available.iter().any(|s| s.id == "patina.notes"));
    let Reply::OfficialStatus(removed) = check(&mut reopened, source)? else {
        panic!()
    };
    assert!(!removed.available.iter().any(|s| s.id == "patina.notes"));
    std::fs::write(tmp.path().join("official-catalog.json"), b"{}")?;
    let Reply::OfficialStatus(offline) = Official::open(tmp.path()).status(&host)? else {
        panic!()
    };
    assert_eq!(offline.available.len(), 1);
    assert_eq!(offline.available[0].id, "patina.focus");
    Ok(())
}

#[test]
fn legacy_opt_in_does_not_prevent_manual_checks_or_trigger_a_retry() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let host = open_fixture_host(root.to_owned())?;
    let legacy = root.join("automatic-plugin-updates");
    std::fs::write(&legacy, b"")?;
    let mut updates = Official::open(root);
    let Reply::OfficialStatus(initial) = updates.status(&host)? else {
        panic!()
    };
    assert!(initial.last_checked_ms.is_none());
    let source = Sources::fixture("patina.focus")?;
    let mut offline = source.clone();
    offline.index.clear();
    let (tx, rx) = mpsc::sync_channel(1);
    let tx = Arc::new(tx);
    let jobs = Arc::downgrade(&tx);
    let (reply, responses) = async_channel::bounded(1);
    updates.check(&jobs, reply.clone(), offline)?;
    assert!(matches!(
        updates.check(&jobs, reply.clone(), source.clone()),
        Err(RequestError::Busy)
    ));
    let Message::Checked(result) = rx.recv_timeout(Duration::from_secs(5))? else {
        panic!()
    };
    updates.finish(&host, result);
    assert!(responses.try_recv()?.is_err());
    assert_eq!(*source.urls.lock().unwrap(), [catalog_url()]);
    updates.check(&jobs, reply, source.clone())?;
    let Message::Checked(result) = rx.recv_timeout(Duration::from_secs(5))? else {
        panic!()
    };
    updates.finish(&host, result);
    let Reply::OfficialStatus(status) = responses.try_recv()?? else {
        panic!()
    };
    assert!(status.last_checked_ms.is_some());
    assert_eq!(*source.urls.lock().unwrap(), [catalog_url(), catalog_url()]);
    assert!(legacy.is_file());
    Ok(())
}

// Model an older signed registry without minting a new publisher signature.
fn seed_previous_version(
    root: &std::path::Path,
    id: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut host = open_fixture_host(root.to_owned())?;
    host.seed(package(id)?, "en-US")?;
    let generation = host.list()[0].generation.clone();
    drop(host);
    let registry = root.join("tools.json");
    let mut data: serde_json::Value = serde_json::from_slice(&std::fs::read(&registry)?)?;
    data[id]["files"]["manifest"]["version"] = "0.0.1".into();
    data[id]["files"]["digest"] = json!(vec![0u8; 32]);
    std::fs::write(&registry, serde_json::to_vec(&data)?)?;
    Ok(generation)
}

#[test]
fn manual_update_fetches_one_verified_package_and_requires_the_exact_preview() -> TestResult {
    let events = ToolEvents::default();
    let tmp = tempfile::tempdir()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
    let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
    let root = tmp.path().join("tools");
    let id = "patina.focus";
    let previous = seed_previous_version(&root, id)?;
    let mut host = open_fixture_host(root.clone())?;
    crate::bundled_tools::configure(&mut host, &storage)?;
    let source = Sources::fixture(id)?;
    Index::parse(&source.index)?.save(&root.join("official-catalog.json"))?;
    let mut updates = Official::open(&root);
    let (tx, rx) = mpsc::sync_channel(1);
    let jobs = Arc::new(tx);
    // Model an expired catalog waiting behind a long package transfer or
    // queue backlog. The ZIP remains signed, but its preview cannot be issued.
    let (expired, rejected) = async_channel::bounded(1);
    updates.prepare(&host, id, &Arc::downgrade(&jobs), expired, source.clone())?;
    let Message::Prepared(mut stale) = rx.recv_timeout(Duration::from_secs(5))? else {
        panic!()
    };
    stale.as_mut().as_mut().unwrap().0.checked_at -= Duration::from_secs(901);
    updates.prepared(&host, *stale);
    assert!(matches!(
        rejected.try_recv()?,
        Err(RequestError::Conflict(_))
    ));
    source.urls.lock().unwrap().clear();
    let preview = source.preview(&mut updates, &host, id)?;
    assert_eq!(
        *source.urls.lock().unwrap(),
        [
            catalog_url(),
            format!(
                "{}/focus/{}/{id}.zip",
                plugin_root(),
                preview.manifest.version
            )
        ]
    );
    assert_eq!(preview.manifest.id, id);
    assert_eq!(preview.replaces.as_ref(), Some(&previous));
    assert_eq!(host.official_version_floor(id), Some("0.0.1"));
    let mut altered = preview.clone();
    altered.manifest.capabilities.clear();
    assert!(
        updates
            .install(&mut host, &storage, &altered, "en-US", &events)
            .is_err()
    );
    let installed = updates.install(&mut host, &storage, &preview, "en-US", &events)?;
    assert_eq!(installed.manifest, preview.manifest);
    assert_ne!(installed.generation, previous);
    assert!(host.tracks_official_updates(id));
    Ok(())
}

#[test]
fn manual_checks_only_fetch_the_catalog_and_leave_the_installation_untouched() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
    let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
    let root = tmp.path().join("tools");
    let id = "patina.focus";
    let mut host = open_fixture_host(root.clone())?;
    crate::bundled_tools::configure(&mut host, &storage)?;
    host.seed(package(id)?, "en-US")?;
    let original = host.list().pop().unwrap();
    let mut updates = Official::open(&root);
    let mut source = Sources::fixture(id)?;
    let mut catalog = Index::parse(&source.index)?;
    catalog.plugins[0].version = "99.0.0".into();
    source.index = serde_json::to_vec(&catalog)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let tx = Arc::new(tx);
    let jobs = Arc::downgrade(&tx);
    let now = now_ms();
    let (reply, channel) = async_channel::bounded(1);
    updates.check(&jobs, reply, source.clone())?;
    let Message::Checked(result) = rx.recv_timeout(Duration::from_secs(5))? else {
        panic!()
    };
    updates.finish(&host, result);
    assert_eq!(*source.urls.lock().unwrap(), [catalog_url()]);
    let Reply::OfficialStatus(status) = channel.try_recv()?? else {
        panic!()
    };
    assert!(status.last_checked_ms.unwrap() >= now);
    assert_eq!(status.official_installed, [id]);
    assert!(
        status
            .available
            .iter()
            .any(|s| s.id == id && s.version == "99.0.0")
    );
    assert!(updates.inspect(&host, id).is_err());
    assert_eq!(host.list()[0].generation, original.generation);
    assert_eq!(host.list()[0].manifest.version, original.manifest.version);

    let (reply, channel) = async_channel::bounded(1);
    updates.check(&jobs, reply, source)?;
    let Message::Checked(result) = rx.recv_timeout(Duration::from_secs(5))? else {
        panic!()
    };
    host.uninstall(id, &original.generation)?;
    updates.finish(&host, result);
    let Reply::OfficialStatus(status) = channel.try_recv()?? else {
        panic!()
    };
    assert!(status.official_installed.is_empty());
    assert!(host.list().is_empty());
    Ok(())
}

#[test]
fn desktop_upgrade_keeps_the_installed_version_even_with_a_newer_catalog() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
    let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
    let root = tmp.path().join("tools");
    let id = "patina.focus";
    let generation = seed_previous_version(&root, id)?;
    let source = Sources::fixture(id)?;
    let mut remote = Index::parse(&source.index)?;
    remote.plugins[0].version = "99.0.0".into();
    remote.save(&root.join("official-catalog.json"))?;
    let (sender, _receiver) = async_channel::unbounded();
    let (tools, worker) = ToolService::start(
        root,
        storage,
        "en-US".into(),
        sender,
        Arc::new(AtomicBool::new(false)),
    )?;
    let request = |q| runtime.block_on(tools.request(q, "en-US"));
    let Reply::OfficialStatus(status) = request(ToolRequest::OfficialStatus)? else {
        panic!()
    };
    assert_eq!(status.last_checked_ms, None);
    assert_eq!(status.available.len(), 1);
    assert_eq!(status.available[0].id, id);
    assert_eq!(status.available[0].version, "99.0.0");
    assert_eq!(status.official_installed, [id]);
    let Reply::Tools((listed, _, _)) = request(ToolRequest::List)? else {
        panic!()
    };
    let old = listed.iter().find(|item| item.manifest.id == id).unwrap();
    assert_eq!(old.manifest.version, "0.0.1");
    assert_eq!(old.generation, generation);
    assert_eq!(listed.len(), 1);
    worker.stop()?;
    Ok(())
}

#[test]
fn same_version_repair_waits_for_confirmation_and_keeps_the_disabled_installation() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let runtime = tokio::runtime::Runtime::new()?;
    let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
    let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
    let root = tmp.path().join("tools");
    let id = "patina.reminders";
    let mut host = open_fixture_host(root.clone())?;
    crate::bundled_tools::configure(&mut host, &storage)?;
    host.seed(package(id)?, "en-US")?;
    let original = host.list().pop().unwrap();
    host.set_enabled(id, &original.generation, false, "en-US")?;
    let path = host
        .installation_directory(id, &original.generation)?
        .join("plugin.wasm");
    drop(host);
    std::fs::remove_file(&path)?;

    let mut host = open_fixture_host(root.clone())?;
    crate::bundled_tools::configure(&mut host, &storage)?;
    let mut updates = Official::open(&root);
    let source = Sources::fixture(id)?;
    let preview = source.preview(&mut updates, &host, id)?;
    assert_eq!(preview.replaces.as_ref(), Some(&original.generation));
    assert_eq!(preview.manifest.version, original.manifest.version);
    assert!(!path.exists());
    let installed = updates.install(
        &mut host,
        &storage,
        &preview,
        "en-US",
        &ToolEvents::default(),
    )?;
    assert_eq!(installed.generation, original.generation);
    assert!(installed.disabled);
    assert!(path.is_file());
    let Reply::OfficialStatus(status) = updates.status(&host)? else {
        panic!()
    };
    assert!(status.available.is_empty());
    Ok(())
}

#[test]
fn disabling_reminders_keeps_pending_confirmations_blocking_updates() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
    let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
    let root = tmp.path().join("tools");
    let id = "patina.reminders";
    let generation = seed_previous_version(&root, id)?;
    let mut host = open_fixture_host(root.clone())?;
    crate::bundled_tools::configure(&mut host, &storage)?;
    let source = Sources::fixture(id)?;
    Index::parse(&source.index)?.save(&root.join("official-catalog.json"))?;
    let mut updates = Official::open(&root);
    let preview = source.preview(&mut updates, &host, id)?;
    let now = now_ms();
    storage.reminders().apply(
        json!({"kind":"create","at":now-60_000,"label":"Pending","recurrence":null}),
        now - 120_000,
    )?;
    storage.reminders().apply(json!({"kind":"due"}), now)?;
    host.set_enabled(id, &generation, false, "en-US")?;
    drop(host);

    let mut host = open_fixture_host(root)?;
    crate::bundled_tools::configure(&mut host, &storage)?;
    let events = ToolEvents::default();
    assert!(events.list(&host, &storage)?.is_empty());
    assert!(matches!(
        updates.install(&mut host, &storage, &preview, "en-US", &events),
        Err(RequestError::Busy)
    ));
    assert_eq!(storage.reminders().pending()?.len(), 1);
    let installed = host.list().pop().unwrap();
    assert!(installed.disabled);
    assert_eq!(installed.generation, generation);
    Ok(())
}

#[test]
fn startup_respects_a_withdrawal_even_after_desktop_upgrade() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("tools");
    let id = "patina.focus";
    let generation = seed_previous_version(&root, id)?;
    let mut source = Sources::fixture(id)?;
    source.withdraw(id);
    Index::parse(&source.index)?.save(&root.join("official-catalog.json"))?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
    let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
    let (sender, _receiver) = async_channel::unbounded();
    let (tools, worker) = ToolService::start(
        root,
        storage,
        "en-US".into(),
        sender,
        Arc::new(AtomicBool::new(false)),
    )?;
    let listed = runtime.block_on(tools.request(ToolRequest::List, "en-US"));
    worker.stop()?;
    let Reply::Tools((installed, _, _)) = listed? else {
        panic!()
    };
    let focus = installed.iter().find(|p| p.manifest.id == id).unwrap();
    assert_eq!(focus.generation, generation);
    assert_eq!(focus.manifest.version, "0.0.1");
    assert_eq!(installed.len(), 1, "upgrading must not add Reminder");
    Ok(())
}

#[test]
fn dismissed_manual_check_keeps_withdrawal_across_cache_damage() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut host = open_fixture_host(root.to_owned())?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let pool = runtime.block_on(patina_activity::open_database(&root.join("db")))?;
    let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
    crate::bundled_tools::configure(&mut host, &storage)?;
    let id = "patina.reminders";
    let mut updates = Official::open(root);
    let mut source = Sources::fixture(id)?;
    source.preview(&mut updates, &host, id)?;
    assert!(updates.inspect(&host, id).is_ok());
    source.withdraw(id);
    let (tx, rx) = mpsc::sync_channel(1);
    let jobs = Arc::new(tx);
    let (reply, channel) = async_channel::bounded(1);
    updates.check(&Arc::downgrade(&jobs), reply, source)?;
    drop(channel);
    let Message::Checked(result) = rx.recv_timeout(Duration::from_secs(5))? else {
        panic!()
    };
    updates.finish(&host, result);
    assert!(updates.inspect(&host, id).is_err());
    std::fs::write(root.join("official-catalog.json"), b"invalid")?;
    let reopened = Official::open(root);
    let Reply::OfficialStatus(recovered) = reopened.status(&host)? else {
        panic!()
    };
    assert!(recovered.available.is_empty());
    assert!(reopened.inspect(&host, id).is_err());
    std::fs::write(root.join("official-catalog.recovery.json"), b"invalid")?;
    let unknown = Official::open(root);
    let Reply::OfficialStatus(list) = unknown.status(&host)? else {
        panic!()
    };
    assert!(list.available.is_empty());
    assert!(unknown.inspect(&host, id).is_err());
    assert!(host.list().is_empty());
    Ok(())
}

#[test]
fn withdrawal_invalidates_prepared_zip_and_does_not_resurface_after_restart() -> TestResult {
    let events = ToolEvents::default();
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut host = open_fixture_host(root.into())?;
    let mut updates = Official::open(root);
    let id = "patina.reminders";
    let mut source = Sources::fixture(id)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let jobs = Arc::new(tx);
    let (reply, channel) = async_channel::bounded(1);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let pool = runtime.block_on(patina_activity::open_database(&root.join("db")))?;
    let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
    crate::bundled_tools::configure(&mut host, &storage)?;
    let preview = source.preview(&mut updates, &host, id)?;
    source.withdraw(id);
    let mut focus = Sources::fixture("patina.focus")?;
    let mut next = Index::parse(&source.index)?;
    next.plugins = Index::parse(&focus.index)?.plugins;
    source.index = serde_json::to_vec(&next)?;
    updates.check(&Arc::downgrade(&jobs), reply, source)?;
    let Message::Checked(res) = rx.recv_timeout(Duration::from_secs(5))? else {
        panic!()
    };
    updates.finish(&host, res);
    let Reply::OfficialStatus(status) = channel.try_recv()?? else {
        panic!()
    };
    assert_eq!(status.available.len(), 1);
    assert_eq!(status.available[0].id, "patina.focus");
    assert!(
        updates
            .install(&mut host, &storage, &preview, "en-US", &events)
            .is_err()
    );
    let mut reopened = Official::open(root);
    let Reply::OfficialStatus(status) = reopened.status(&host)? else {
        panic!()
    };
    assert_eq!(status.available.len(), 1);
    assert_eq!(status.available[0].id, "patina.focus");
    assert!(reopened.inspect(&host, id).is_err());
    assert!(reopened.inspect(&host, "patina.focus").is_err());
    focus.index = serde_json::to_vec(&next)?;
    let preview = focus.preview(&mut reopened, &host, "patina.focus")?;
    assert!(host.list().is_empty());
    assert_eq!(
        reopened
            .install(&mut host, &storage, &preview, "en-US", &events)?
            .manifest
            .id,
        "patina.focus"
    );
    Ok(())
}

#[test]
fn first_install_and_reinstall_require_a_verified_download_and_explicit_confirmation() -> TestResult
{
    let tmp = tempfile::tempdir()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let pool = runtime.block_on(patina_activity::open_database(
        &tmp.path().join("patina.db"),
    ))?;
    let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
    let root = tmp.path().join("tools");
    let id = "patina.focus";
    let events = ToolEvents::default();
    let source = Sources::fixture(id)?;
    let mut host = open_fixture_host(root.clone())?;
    crate::bundled_tools::configure(&mut host, &storage)?;
    host.set_owned_plugins(&[]);
    let mut updates = Official::open(&root);
    let Reply::OfficialStatus(initial) = updates.status(&host)? else {
        panic!()
    };
    assert!(initial.official_installed.is_empty());
    assert_eq!(initial.available.len(), 2);
    assert!(initial.available.iter().any(|p| p.id == "patina.reminders"));
    let hint = initial.available.iter().find(|p| p.id == id).unwrap();
    assert!(!hint.requires_service);
    assert!(initial.last_checked_ms.is_none());
    assert!(updates.inspect(&host, id).is_err());
    assert!(source.urls.lock().unwrap().is_empty());
    assert!(!root.join("tools.json").exists());

    let preview = source.preview(&mut updates, &host, id)?;
    assert_eq!(preview.manifest.id, hint.id);
    assert_eq!(preview.manifest.version, hint.version);
    assert!(preview.replaces.is_none());
    assert!(!preview.manifest.requires_service);
    let expected_download = [
        catalog_url(),
        format!("{}/focus/{}/{id}.zip", plugin_root(), hint.version),
    ];
    assert_eq!(*source.urls.lock().unwrap(), expected_download);
    assert!(host.list().is_empty());
    assert!(!root.join("tools.json").exists());
    assert!(std::fs::read_dir(root.join("plugins"))?.next().is_none());
    let installed = updates.install(&mut host, &storage, &preview, "en-US", &events)?;
    assert_eq!(installed.manifest, preview.manifest);
    assert!(!installed.disabled);
    assert_eq!(host.list().len(), 1);
    assert_eq!(source.urls.lock().unwrap().len(), 2);
    assert!(matches!(
        updates.install(&mut host, &storage, &preview, "en-US", &events),
        Err(RequestError::Conflict(_))
    ));
    drop(updates);
    drop(host);

    for first_boot in [true, false] {
        let (sender, _receiver) = async_channel::unbounded();
        let (tools, worker) = ToolService::start(
            root.clone(),
            storage.clone(),
            "en-US".into(),
            sender,
            Arc::new(AtomicBool::new(false)),
        )?;
        let request = |q| runtime.block_on(tools.request(q, "en-US"));
        let Reply::Tools((items, _, _)) = request(ToolRequest::List)? else {
            panic!()
        };
        if first_boot {
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].generation, installed.generation);
            request(ToolRequest::Uninstall {
                id: id.into(),
                generation: installed.generation.clone(),
            })?;
        } else {
            assert!(
                items.is_empty(),
                "a removed plugin must stay removed on restart"
            );
        }
        assert!(matches!(
            request(ToolRequest::Restore(id.into())),
            Err(RequestError::Rejected(_))
        ));
        let Reply::OfficialStatus(status) = request(ToolRequest::OfficialStatus)? else {
            panic!()
        };
        assert!(status.official_installed.is_empty());
        assert_eq!(status.available.len(), 1);
        assert_eq!(status.available[0].id, id);
        assert_eq!(status.available[0].version, installed.manifest.version);
        if cfg!(feature = "distribution") {
            assert!(matches!(
                request(ToolRequest::Inspect(tmp.path().join("unused.zip"))),
                Err(RequestError::Rejected(reason)) if reason.contains("disabled")
            ));
        }
        worker.stop()?;
    }

    let mut host = open_fixture_host(root.clone())?;
    crate::bundled_tools::configure(&mut host, &storage)?;
    host.set_owned_plugins(&[]);
    let mut reopened = Official::open(&root);
    let mut offline = source.clone();
    offline.index.clear();
    source.urls.lock().unwrap().clear();
    assert!(offline.preview(&mut reopened, &host, id).is_err());
    assert_eq!(*source.urls.lock().unwrap(), [catalog_url()]);
    assert!(
        reopened
            .install(&mut host, &storage, &preview, "en-US", &events)
            .is_err()
    );
    source.urls.lock().unwrap().clear();
    let restore = source.preview(&mut reopened, &host, id)?;
    assert_eq!(*source.urls.lock().unwrap(), expected_download);
    assert!(restore.replaces.is_some());
    assert!(host.list().is_empty());
    let reinstalled = reopened.install(&mut host, &storage, &restore, "en-US", &events)?;
    assert_ne!(reinstalled.generation, installed.generation);
    assert_eq!(reinstalled.manifest, installed.manifest);
    Ok(())
}

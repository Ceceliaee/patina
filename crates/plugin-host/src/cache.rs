//! Only the host's authenticated cache record survives a load. Never let Wasmtime
//! interpret files from the plugin directory or an imported profile as native code.
use super::{CompiledPlugin, Host, Package, archive::plain_path, compile, valid_plugin_id};
use ring::{
    digest::{self, SHA256},
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    fs,
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
const MAX_ENTRY: usize = 16 * 1024 * 1024;
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
const MAX_FILES: usize = 128;

fn directory(root: &Path) -> Option<PathBuf> {
    let dir = root.join("wasm-cache");
    plain_path(&dir).ok()?.is_dir().then_some(dir)
}

fn entry(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("plugin-{id}.bin"))
}

pub(super) fn remove(root: &Path, id: &str) {
    if valid_plugin_id(id)
        && let Some(dir) = directory(root)
    {
        let _ = fs::remove_file(entry(&dir, id));
    }
}

// Keep the authentication key and Wasmtime scratch space outside any
// configurable/roaming profile. A profile backup cannot supply its own key.
fn private_directory(_host: &Host) -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-fixtures"))]
    if _host.official_publisher != super::OFFICIAL_PUBLISHER {
        // Signed fixtures always use a disposable profile and a test identity.
        return checked_dir(&_host.root.join(".test-local"));
    }
    let base = dirs_sys_next::known_folder_local_app_data()?;
    if !plain_path(&base).ok()?.is_dir() {
        return None;
    }
    checked_dir(&base.join("Patina.Wasm"))
}

fn checked_dir(dir: &Path) -> Option<PathBuf> {
    let _ = fs::create_dir(dir);
    plain_path(dir).ok()?.is_dir().then(|| dir.to_owned())
}

fn user_key(private: &Path) -> Option<hmac::Key> {
    let path = private.join("cache-v1.key");
    if !path.try_exists().ok()? {
        let mut secret = [0u8; 32];
        SystemRandom::new().fill(&mut secret).ok()?;
        let mut tmp = tempfile::NamedTempFile::new_in(private).ok()?;
        tmp.write_all(&secret).ok()?;
        // If two profiles started together, both must use the winning key.
        let _ = tmp.persist_noclobber(&path);
    }
    let secret = read_bounded(&path, 32)?;
    (secret.len() == 32).then(|| hmac::Key::new(hmac::HMAC_SHA256, &secret))
}

// Authenticate the complete record before parsing names or exposing any
// native code to Wasmtime. Also bind it to the just-verified Wasm source.
fn verified_payload<'a>(key: &hmac::Key, wasm: &[u8], bytes: &'a [u8]) -> Option<&'a [u8]> {
    let (tag, body) = bytes.split_at_checked(32)?;
    hmac::verify(key, body, tag).ok()?;
    body.strip_prefix(digest::digest(&SHA256, wasm).as_ref())
}

// Wasmtime 48 caches the Extism kernel and guest separately under
// modules/wasmtime-<compiler version>/<base64url key>. Exclude worker metadata.
// Wasmtime's own key also includes CPU features and compiler settings.
fn module_name(version: &str, key: &str) -> bool {
    version.starts_with("wasmtime-")
        && version.len() <= 128
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        && key.len() == 43
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

fn read_bounded(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let meta = plain_path(path).ok()?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return None;
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    fs::File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut buf)
        .ok()?;
    (buf.len() <= limit).then_some(buf)
}

type Module = (String, String, usize);

fn restore(auth: &hmac::Key, path: &Path, wasm: &[u8], modules: &Path) -> Option<Vec<Module>> {
    let bytes = read_bounded(path, MAX_ENTRY)?;
    let payload = verified_payload(auth, wasm, &bytes)?;
    let newline = payload.iter().position(|b| *b == b'\n')?;
    let names: Vec<Module> = serde_json::from_slice(&payload[..newline]).ok()?;
    let mut data = &payload[newline + 1..];
    for (version, key, size) in &names {
        if !module_name(version, key) {
            return None;
        }
        let (module, rest) = data.split_at_checked(*size)?;
        let dir = modules.join(version);
        fs::create_dir_all(&dir).ok()?;
        // Temporary files are normally served from the Windows file cache.
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .attributes(0x100) // FILE_ATTRIBUTE_TEMPORARY
            .open(dir.join(key))
            .ok()?
            .write_all(module)
            .ok()?;
        data = rest;
    }
    data.is_empty().then_some(names)
}

fn inventory(modules: &Path) -> Option<Vec<Module>> {
    let mut names = Vec::new();
    for folder in fs::read_dir(modules).ok()? {
        let folder = folder.ok()?;
        let version = folder.file_name().into_string().ok()?;
        if !plain_path(&folder.path()).ok()?.is_dir() {
            continue;
        }
        for file in fs::read_dir(folder.path()).ok()? {
            let file = file.ok()?;
            let key = file.file_name().into_string().ok()?;
            if module_name(&version, &key) {
                let meta = plain_path(&file.path()).ok()?;
                names.push((version.clone(), key, meta.len().try_into().ok()?));
            }
        }
    }
    names.sort_unstable();
    Some(names)
}

pub(super) struct Pending {
    file: tempfile::NamedTempFile,
    path: PathBuf,
}

impl Pending {
    pub(super) fn commit(self) {
        if self.file.persist(&self.path).is_ok()
            && let Some(dir) = self.path.parent()
        {
            trim(dir, &self.path);
        }
    }
}

fn stage(
    auth: &hmac::Key,
    dir: &Path,
    path: &Path,
    wasm: &[u8],
    modules: &Path,
    old: &[Module],
) -> Option<Pending> {
    let mut names = inventory(modules)?;
    if names == old || names.is_empty() {
        return None;
    }
    // A new engine version or new CPU settings can produce different keys.
    if names.iter().filter(|n| !old.contains(n)).count() >= 2 {
        names.retain(|n| !old.contains(n));
    }
    if names.len() > 4 {
        return None;
    }
    let mut payload = digest::digest(&SHA256, wasm).as_ref().to_vec();
    serde_json::to_writer(&mut payload, &names).ok()?;
    payload.push(b'\n');
    for (version, key, size) in names {
        let data = read_bounded(
            &modules.join(version).join(key),
            MAX_ENTRY.checked_sub(payload.len())?,
        )?;
        if data.len() != size {
            return None;
        }
        payload.extend_from_slice(&data);
    }
    let tag = hmac::sign(auth, &payload);
    if tag.as_ref().len() + payload.len() > MAX_ENTRY {
        return None;
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir).ok()?;
    tmp.write_all(tag.as_ref()).ok()?;
    tmp.write_all(&payload).ok()?;
    Some(Pending {
        file: tmp,
        path: path.to_owned(),
    })
}

// Run only on a new entry, never on startup or on a timer.
fn trim(dir: &Path, keep: &Path) {
    let Ok(files) = fs::read_dir(dir) else { return };
    let mut entries = Vec::new();
    let mut total = 0u64;
    for file in files.flatten() {
        let path = file.path();
        let Some(id) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("plugin-"))
            .and_then(|s| s.strip_suffix(".bin"))
        else {
            continue;
        };
        if !valid_plugin_id(id) {
            continue;
        }
        let Ok(meta) = plain_path(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        total = total.saturating_add(meta.len());
        if path != keep {
            entries.push((meta.modified().ok(), meta.len(), path));
        }
    }
    entries.sort_unstable();
    let mut count = entries.len() + 1;
    for (_, size, path) in entries {
        if total <= MAX_TOTAL && count <= MAX_FILES {
            break;
        }
        if fs::remove_file(path).is_ok() {
            count -= 1;
            total -= size;
        }
    }
}

pub(super) fn load(host: &Host, package: &Package) -> Option<(CompiledPlugin, Option<Pending>)> {
    let id = &package.manifest.id;
    if !valid_plugin_id(id) {
        return None;
    }
    let private = private_directory(host)?;
    let dir = checked_dir(&host.root.join("wasm-cache"))?;
    let auth = user_key(&private)?;
    let path = entry(&dir, id);
    // The worker may clean unknown files. Its private scratch directory can
    // never contain user data, the persistent cache or its own TOML config.
    let scratch = tempfile::tempdir_in(&private).ok()?;
    let runtime = scratch.path().join("runtime");
    let modules = runtime.join("modules");
    let config = scratch.path().join("cache.toml");
    let old = restore(&auth, &path, &package.wasm, &modules).unwrap_or_default();
    let target = serde_json::to_string(&runtime).ok()?;
    fs::write(&config, format!("[cache]\ndirectory = {target}\nbaseline-compression-level = 1\noptimized-compression-level = 1\n")).ok()?;
    let plugin = compile(package, Some(&config)).ok()?;
    let pending = if host
        .records
        .get(id)
        .is_some_and(|r| r.retiring_at.is_some())
    {
        None
    } else {
        stage(&auth, &dir, &path, &package.wasm, &modules, &old)
    };
    Some((plugin, pending))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{open, package};

    #[test]
    fn disk_cache_requires_the_original_wasm_and_the_local_key()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let mut host = open(tmp.path().into())?;
        let id = "patina.reminders";
        host.seed(package("reminders")?, "en-US")?;
        assert!(!tmp.path().join("wasm-cache").exists());
        host.ensure_loaded(id)?;
        let source = host.read_installed(id)?;
        let path = entry(&directory(tmp.path()).unwrap(), id);
        let auth = user_key(&private_directory(&host).unwrap()).unwrap();
        let bytes = fs::read(&path)?;
        let modified = path.metadata()?.modified()?;
        assert!(verified_payload(&auth, &source.wasm, &bytes).is_some());
        assert!(verified_payload(&auth, b"changed", &bytes).is_none());
        let other = tempfile::tempdir()?;
        assert!(verified_payload(&user_key(other.path()).unwrap(), &source.wasm, &bytes).is_none());
        drop(host);

        let reopen = || open(tmp.path().into());
        reopen()?.ensure_loaded(id)?;
        assert_eq!(
            modified,
            path.metadata()?.modified()?,
            "a hit must not rewrite the cache"
        );
        let mut damaged = bytes;
        *damaged.last_mut().unwrap() ^= 1;
        assert!(verified_payload(&auth, &source.wasm, &damaged).is_none());
        fs::write(&path, damaged)?;
        let mut repaired = reopen()?;
        repaired.ensure_loaded(id)?;
        assert!(verified_payload(&auth, &source.wasm, &fs::read(&path)?).is_some());

        let file = repaired
            .installation_directory(id, &repaired.records[id].generation)?
            .join("plugin.wasm");
        fs::write(file, b"broken")?;
        assert!(
            reopen()?.ensure_loaded(id).is_err(),
            "cached code cannot bypass a damaged installation"
        );
        Ok(())
    }

    #[test]
    fn unavailable_cache_still_loads_the_signed_guest() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let mut host = open(tmp.path().into())?;
        host.seed(package("focus")?, "en-US")?;
        let path = tmp.path().join("wasm-cache");
        fs::write(&path, b"occupied")?;
        host.ensure_loaded("patina.focus")?;
        assert_eq!(fs::read(path)?, b"occupied");
        Ok(())
    }

    #[test]
    fn eviction_leaves_the_current_record_and_unrelated_files_alone() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let keep = entry(dir, "current");
        fs::write(&keep, b"new")?;
        let unrelated = dir.join("other.bin");
        fs::write(&unrelated, b"keep")?;
        for i in 0..MAX_FILES {
            fs::write(entry(dir, &format!("sample{i}")), [])?;
        }
        trim(dir, &keep);
        assert_eq!(fs::read_dir(dir)?.count(), MAX_FILES + 1);
        fs::File::create(entry(dir, "oversized"))?.set_len(MAX_TOTAL + 1)?;
        trim(dir, &keep);
        assert!(keep.is_file() && unrelated.is_file());
        assert!(!entry(dir, "oversized").exists());
        Ok(())
    }
}

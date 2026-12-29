//! Consent belongs to this installation and Windows account. Restoring a
//! database, importing settings or switching builds must never grant access.
use patina_cli_protocol::pipe::path_id;
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM},
        System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
        UI::WindowsAndMessaging::{
            HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
        },
    },
    core::w,
};
use winreg::{RegKey, enums::*, types::ToRegValue};

pub(super) struct Registration {
    marker: PathBuf,
}
impl Registration {
    pub fn new(root: &Path) -> Self {
        Self {
            marker: root.join("cli.enabled"),
        }
    }
    fn installed() -> io::Result<Option<PathBuf>> {
        let exe = std::env::current_exe()?;
        Ok(patina_updater::Service::installation_directory(&exe)
            .filter(|_| cfg!(feature = "distribution"))
            .map(Path::to_owned))
    }
    pub fn enabled(&self, profile: &str) -> io::Result<bool> {
        match Self::installed()? {
            None => self.marker.try_exists(),
            Some(dir) => Ok(read(&user(), &dir)?.profiles.contains(profile)),
        }
    }
    pub fn save(&self, profile: &str, enabled: bool) -> io::Result<()> {
        if let Some(dir) = Self::installed()? {
            if enabled && !dir.join("patina.com").is_file() {
                return Err(io::ErrorKind::NotFound.into());
            }
            return update(&dir, Some(profile), enabled);
        }
        if enabled {
            std::fs::write(&self.marker, b"1")
        } else if self.marker.try_exists()? {
            std::fs::remove_file(&self.marker)
        } else {
            Ok(())
        }
    }
}

pub fn remove_registration(uninstall: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or(io::ErrorKind::NotFound)?;
    let staged = dir.ends_with(".patina-previous");
    let install = if staged {
        dir.parent().ok_or(io::ErrorKind::NotFound)?
    } else {
        dir
    };
    let remove_cli = || update(install, None, false);
    if !uninstall {
        return remove_cli();
    }
    if !staged || !install.join(".patina-backing").is_file() {
        return Err(io::Error::other("missing uninstall backup"));
    }
    crate::login::uninstall(install, remove_cli)
}

fn user() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}
fn key(dir: &Path) -> io::Result<String> {
    Ok(format!(r"Software\Ceceliaee\Patina\CLI\{}", path_id(dir)?))
}

#[derive(Default, serde::Deserialize, serde::Serialize)]
struct State {
    profiles: BTreeSet<String>,
    owned: bool,
}

fn optional<T>(value: io::Result<T>) -> io::Result<Option<T>> {
    match value {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn read(root: &RegKey, dir: &Path) -> io::Result<State> {
    let raw = optional(
        root.open_subkey(key(dir)?)
            .and_then(|k| k.get_value::<String, _>("Access")),
    )?;
    raw.map(|s| serde_json::from_str(&s).map_err(io::Error::other))
        .transpose()
        .map(Option::unwrap_or_default)
}

fn update(dir: &Path, profile: Option<&str>, enabled: bool) -> io::Result<()> {
    // Serialize read-modify-write across profiles and versions of Patina.
    let changed = unsafe {
        let lock = CreateMutexW(None, false, w!("Local\\Ceceliaee.Patina.UserPath"))?;
        let result = match WaitForSingleObject(lock, 2000) {
            WAIT_ABANDONED | WAIT_OBJECT_0 => {
                let result = store(&user(), dir, profile, enabled);
                let _ = ReleaseMutex(lock);
                result
            }
            _ => Err(io::ErrorKind::TimedOut.into()),
        };
        let _ = CloseHandle(lock);
        result?
    };
    if changed {
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(w!("Environment").as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                500,
                None,
            );
        }
    }
    Ok(())
}

fn edit_path(current: &str, dir: &str, state: &mut State) -> io::Result<Option<String>> {
    if dir.contains([';', '%']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut entries: Vec<_> = current.split(';').collect();
    if state.profiles.is_empty() {
        if state.owned
            && let Some(index) = entries.iter().rposition(|s| *s == dir)
        {
            entries.remove(index);
            return Ok(Some(entries.join(";")));
        }
    } else if !entries.iter().any(|s| {
        s.trim()
            .trim_matches('"')
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(dir)
    }) {
        state.owned = true;
        let value = if current.is_empty() {
            dir.to_owned()
        } else {
            format!("{current};{dir}")
        };
        if value.encode_utf16().count() >= 32767 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        return Ok(Some(value));
    }
    Ok(None)
}

fn store(root: &RegKey, dir: &Path, profile: Option<&str>, enabled: bool) -> io::Result<bool> {
    let mut state = read(root, dir)?;
    match profile {
        Some(id) if enabled => {
            state.profiles.insert(id.to_owned());
        }
        Some(id) => {
            state.profiles.remove(id);
        }
        None if state.profiles.is_empty() => return Ok(false),
        None => state.profiles.clear(),
    }
    let env = root.open_subkey_with_flags("Environment", KEY_READ | KEY_SET_VALUE)?;
    let raw = optional(env.get_raw_value("Path"))?;
    let current = match raw.as_ref() {
        Some(v) if matches!(v.vtype, REG_SZ | REG_EXPAND_SZ) => {
            let (pairs, tail) = v.bytes.as_chunks::<2>();
            let words = pairs
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .collect::<Vec<_>>();
            if !tail.is_empty() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let s = String::from_utf16(&words).map_err(io::Error::other)?;
            let s = s.trim_end_matches('\0');
            if s.contains('\0') {
                return Err(io::ErrorKind::InvalidData.into());
            }
            s.to_owned()
        }
        None => String::new(),
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    let next = edit_path(
        &current,
        dir.to_str().ok_or(io::ErrorKind::InvalidData)?,
        &mut state,
    )?;
    let name = key(dir)?;
    let (access, _) = root.create_subkey(&name)?;
    if let Some(path) = &next {
        let mut value = path.to_reg_value();
        value.vtype = raw.as_ref().map_or(REG_EXPAND_SZ, |v| v.vtype.clone());
        env.set_raw_value("Path", &value)?;
    }
    let saved = if state.profiles.is_empty() {
        optional(access.delete_value("Access")).map(|_| ())
    } else {
        access.set_value("Access", &serde_json::to_string(&state)?)
    };
    if let Err(error) = saved {
        if next.is_some() {
            match raw {
                Some(old) => env.set_raw_value("Path", &old)?,
                None => env.delete_value("Path")?,
            }
        }
        return Err(error);
    }
    if state.profiles.is_empty() {
        let _ = root.delete_subkey(name);
    }
    Ok(next.is_some())
}

#[test]
#[ignore = "temporary Windows registry key, no change to the account PATH"]
fn isolated_registry_round_trip() {
    struct Cleanup(String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = user().delete_subkey_all(&self.0);
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let name = format!(r"Software\Patina.Cli.Test.{}", path_id(path).unwrap());
    assert!(user().open_subkey(&name).is_err());
    let _cleanup = Cleanup(name.clone());
    let (root, _) = user().create_subkey(&name).unwrap();
    assert!(store(&root, path, Some("a"), true).is_err());
    assert!(read(&root, path).unwrap().profiles.is_empty());
    let (env, _) = root.create_subkey("Environment").unwrap();
    let mut initial = r"%LOCALAPPDATA%\example;;D:\tools".to_reg_value();
    initial.vtype = REG_EXPAND_SZ;
    env.set_raw_value("Path", &initial).unwrap();
    assert!(store(&root, path, Some("a"), true).unwrap());
    assert!(!store(&root, path, Some("a"), true).unwrap());
    assert!(!store(&root, path, Some("b"), true).unwrap());
    assert!(!store(&root, path, Some("a"), false).unwrap());
    assert!(read(&root, path).unwrap().profiles.contains("b"));
    assert!(store(&root, path, None, false).unwrap());
    let restored = env.get_raw_value("Path").unwrap();
    assert_eq!(restored.bytes, initial.bytes);
    assert_eq!(restored.vtype, REG_EXPAND_SZ);
    env.set_value("Path", &path.as_os_str()).unwrap();
    assert!(!store(&root, path, Some("a"), true).unwrap());
    assert!(!store(&root, path, None, false).unwrap());
    assert_eq!(
        env.get_value::<String, _>("Path").unwrap(),
        path.to_str().unwrap()
    );
}

#[test]
fn path_removes_only_our_registration_after_last_profile() {
    let mut state = State::default();
    state.profiles.insert("a".into());
    let dir = r"C:\测试 软件";
    assert!(
        edit_path(r"C:\测试 软件\;X", dir, &mut state)
            .unwrap()
            .is_none()
    );
    assert!(!state.owned);
    let old = r"%LOCALAPPDATA%\bin;;X";
    let added = edit_path(old, dir, &mut state).unwrap().unwrap();
    state.profiles.insert("b".into());
    state.profiles.remove("a");
    assert!(edit_path(&added, dir, &mut state).unwrap().is_none());
    state.profiles.clear();
    assert_eq!(edit_path(&added, dir, &mut state).unwrap().unwrap(), old);
}

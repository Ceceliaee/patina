use patina_desktop_protocol::LoginStatus;
use std::{
    env,
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
};
use winreg::{
    RegKey, RegValue,
    enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY, REG_SZ},
    types::FromRegValue,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVAL: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

#[derive(Clone)]
pub(super) struct LoginEntry {
    name: String,
    alternate_name: String,
    command: OsString,
    previous_command: OsString,
    exe: PathBuf,
    profile_parent: Option<PathBuf>,
    retired_command: Option<OsString>,
    pub(super) previous: Vec<(String, bool)>,
}

impl LoginEntry {
    pub(super) fn new(profile_digest: &str, profile_parent: Option<&Path>) -> io::Result<Self> {
        let exe = env::current_exe()?;
        #[cfg(debug_assertions)]
        let exe = if env::var_os("PATINA_DEV_SESSION").is_some()
            && let Some(built) = env::var_os("PATINA_DEV_BINARY")
        {
            built.into()
        } else {
            exe
        };
        let arguments = |compact: bool| {
            let Some(parent) = profile_parent else {
                return OsString::from("\" --autostart");
            };
            let mut args = OsString::from(if compact {
                "\" -a \""
            } else {
                "\" --autostart --profile-parent \""
            });
            args.push(parent);
            // A trailing backslash would escape the closing quote for a drive root.
            if parent.as_os_str().as_encoded_bytes().ends_with(b"\\") {
                args.push(".");
            }
            args.push("\"");
            args
        };
        let quoted = |file: &Path, compact: bool| {
            let mut command = OsString::from("\"");
            command.push(file);
            command.push(arguments(compact));
            command
        };
        let retired_command = (exe
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("patina.exe"))
            && exe.with_file_name("patina-installation").is_file())
        .then(|| quoted(&exe.with_file_name("patina-gpui.exe"), false));
        let alternate_name = format!("Patina-{}", &profile_digest[..10]);
        Ok(Self {
            // Explorer can abandon the rest of Run when a single record is too large.
            name: format!("Patina.{}", &profile_digest[..10]),
            alternate_name: alternate_name.clone(),
            command: quoted(&exe, true),
            previous_command: quoted(&exe, false),
            profile_parent: profile_parent.map(Path::to_owned),
            exe,
            retired_command,
            previous: vec![
                (format!("{}.{profile_digest}", super::APP_ID), false),
                (alternate_name, false),
            ],
        })
    }

    // Preserve an occupied Run value. Keep using our alternate while it exists,
    // including its Windows approval, even after the other program is removed.
    pub(super) fn desktop_entry(&self) -> io::Result<std::borrow::Cow<'_, Self>> {
        use std::borrow::Cow;
        let primary = command(&self.name)?;
        let owned = |cmd: &OsString| self.owns_previous(cmd, self.profile_parent.is_none());
        if primary.as_ref().is_some_and(owned) {
            return Ok(Cow::Borrowed(self));
        }
        let alternate = command(&self.alternate_name)?;
        let alternate_owned = alternate.as_ref().is_some_and(owned);
        let use_alternate = if alternate_owned && primary.is_some() {
            // Only the alternate belongs to Patina in this case.
            true
        } else {
            approval(&self.name)?.is_none()
                && (primary.is_some()
                    || alternate_owned
                    || (alternate.is_none() && approval(&self.alternate_name)?.is_some()))
        };
        if !use_alternate {
            return Ok(Cow::Borrowed(self));
        }
        let mut entry = self.clone();
        entry.name.clone_from(&self.alternate_name);
        entry.previous.retain(|(name, _)| name != &entry.name);
        Ok(Cow::Owned(entry))
    }

    pub(super) fn registered(&self) -> io::Result<bool> {
        match command(&self.name)? {
            None => Ok(false),
            Some(cmd) if cmd.eq_ignore_ascii_case(&self.command) => Ok(true),
            Some(_) => Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "login entry belongs to a different command",
            )),
        }
    }

    fn owns_previous(&self, cmd: &OsStr, tauri: bool) -> bool {
        cmd.eq_ignore_ascii_case(&self.command)
            || cmd.eq_ignore_ascii_case(&self.previous_command)
            || self
                .retired_command
                .as_ref()
                .is_some_and(|old| cmd.eq_ignore_ascii_case(old))
            || (tauri
                && [
                    format!("\"{}\" --autostart", self.exe.display()),
                    format!("{} --autostart", self.exe.display()),
                    format!("\"{}\"", self.exe.display()),
                ]
                .iter()
                .any(|s| cmd.eq_ignore_ascii_case(OsStr::new(s))))
            || self.matches_login_arguments(cmd)
    }

    fn matches_login_arguments(&self, cmd: &OsStr) -> bool {
        let args = command_arguments(cmd);
        let Some((program, arguments)) = args.split_first() else {
            return false;
        };
        let program = Path::new(program);
        let matches_executable = same_path(program, &self.exe)
            || (self.retired_command.is_some()
                && same_path(program, &self.exe.with_file_name("patina-gpui.exe")));
        if !matches_executable {
            return false;
        }
        match (self.profile_parent.as_deref(), arguments) {
            (None, []) => true,
            (None, [flag]) => flag == "--autostart",
            (Some(parent), [flag, path]) => flag == "-a" && same_path(Path::new(path), parent),
            (Some(parent), [first, second, third]) => {
                (first == "--autostart"
                    && second == "--profile-parent"
                    && same_path(Path::new(third), parent))
                    || (first == "--profile-parent"
                        && third == "--autostart"
                        && same_path(Path::new(second), parent))
            }
            _ => false,
        }
    }

    fn system_registration(
        &self,
        registered: bool,
    ) -> io::Result<(bool, Option<RegValue<'static>>)> {
        let mut present = registered;
        let mut disabled = approval(&self.name)?;
        for (name, tauri) in &self.previous {
            let source = command(name)?;
            let owned = source
                .as_ref()
                .filter(|cmd| self.owns_previous(cmd, *tauri));
            if let Some(cmd) = owned {
                present |= !self
                    .retired_command
                    .as_ref()
                    .is_some_and(|old| old.eq_ignore_ascii_case(cmd));
            }
            if owned.is_some() || (source.is_none() && *tauri && !registered) {
                disabled = disabled.or(approval(name)?);
            }
        }
        Ok((present, disabled))
    }

    pub(super) fn status(&self) -> LoginStatus {
        let present = match self.registered() {
            Ok(present) => present,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return match approval(&self.name) {
                    Ok(Some(_)) => LoginStatus::DisabledByWindows,
                    Ok(None) => LoginStatus::Conflict,
                    Err(_) => LoginStatus::Unavailable,
                };
            }
            Err(_) => return LoginStatus::Unavailable,
        };
        match self.system_registration(present) {
            Err(_) => LoginStatus::Unavailable,
            Ok((_, Some(_))) => LoginStatus::DisabledByWindows,
            Ok((true, None)) => LoginStatus::Registered,
            Ok((false, None)) => LoginStatus::Missing,
        }
    }

    pub(super) fn desktop_status(&self) -> LoginStatus {
        self.desktop_entry()
            .map(|entry| entry.status())
            .unwrap_or(LoginStatus::Unavailable)
    }

    pub(super) fn migrate_previous(&self, enabled: bool) -> io::Result<()> {
        self.update_owned_command(enabled)?;
        for (name, tauri) in &self.previous {
            self.migrate(name, *tauri, enabled)?;
        }
        Ok(())
    }

    pub(super) fn reconcile(&self, enabled: bool) -> io::Result<()> {
        let entry = self.desktop_entry()?;
        entry.migrate_previous(enabled)?;
        entry.apply(enabled)?;
        // Tauri's auto-launch plugin wrote this exact enabled marker and left it
        // behind on disable. Retire it only after the new registration is settled.
        for (name, tauri) in &entry.previous {
            if *tauri
                && command(name)?.is_none()
                && raw(APPROVAL, name)?.is_some_and(|value| {
                    value.vtype == REG_BINARY
                        && value.bytes.as_ref() == [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
                })
            {
                delete(APPROVAL, name)?;
            }
        }
        Ok(())
    }

    fn update_owned_command(&self, enabled: bool) -> io::Result<()> {
        if let Some(cmd) = command(&self.name)?
            && !cmd.eq_ignore_ascii_case(&self.command)
            && self.owns_previous(&cmd, self.profile_parent.is_none())
        {
            if enabled {
                if let (_, Some(disabled)) = self.system_registration(true)? {
                    self.preserve_disabled(&disabled)?;
                }
                self.write_command()?;
            } else {
                delete(RUN, &self.name)?;
            }
        }
        Ok(())
    }

    fn write_command(&self) -> io::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        if self.command.encode_wide().count() > 260 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Windows Run commands are limited to 260 UTF-16 characters",
            ));
        }
        if let Some(current) = command(&self.name)?
            && !self.owns_previous(&current, self.profile_parent.is_none())
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "login entry belongs to a different command",
            ));
        }
        let (key, _) =
            RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags(RUN, KEY_SET_VALUE)?;
        key.set_value(&self.name, &self.command)?;
        if !self.registered()? {
            return Err(io::Error::other("failed to verify login command"));
        }
        Ok(())
    }

    pub(super) fn apply(&self, enabled: bool) -> io::Result<()> {
        let present = self.registered()?;
        if enabled == present {
            return Ok(());
        }
        if enabled {
            if let (_, Some(disabled)) = self.system_registration(false)? {
                self.preserve_disabled(&disabled)?;
            }
            return self.write_command();
        }
        delete(RUN, &self.name)?;
        if self.registered()? {
            return Err(io::Error::other("login entry changed before verification"));
        }
        Ok(())
    }

    fn preserve_disabled(&self, disabled: &RegValue<'_>) -> io::Result<()> {
        if approval(&self.name)?.is_none() {
            let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey_with_flags(APPROVAL, KEY_SET_VALUE)?;
            key.set_raw_value(&self.name, disabled)?;
            if approval(&self.name)?.is_none() {
                return Err(io::Error::other("failed to preserve disabled startup item"));
            }
        }
        Ok(())
    }

    // Move only a command owned by this installation. A disabled item must stay
    // disabled throughout the handoff, including between the two Run writes.
    pub(super) fn migrate(&self, old: &str, tauri: bool, enabled: bool) -> io::Result<()> {
        self.transfer(old, tauri, enabled, |name| delete(RUN, name))
    }

    fn transfer(
        &self,
        old: &str,
        tauri: bool,
        enabled: bool,
        remove_source: impl FnOnce(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        if old.eq_ignore_ascii_case(&self.name) {
            return Err(io::Error::other("login identities must be distinct"));
        }
        let old_command = command(old)?;
        let owned = old_command
            .as_ref()
            .is_some_and(|cmd| self.owns_previous(cmd, tauri));
        if old_command.is_some() && !owned {
            return Ok(());
        }
        if !owned && !(tauri && enabled && !self.registered()?) {
            return Ok(());
        }
        let disabled = approval(old)?;
        if !owned && disabled.is_none() {
            return Ok(());
        }
        let present = self.registered()?;
        if let Some(value) = &disabled {
            self.preserve_disabled(value)?;
        } else if enabled {
            approval(&self.name)?;
        }
        self.apply(enabled)?;
        if disabled.is_some() && approval(&self.name)?.is_none() {
            if enabled && !present {
                self.apply(false)?;
            }
            return Err(io::Error::other(
                "startup approval changed during migration",
            ));
        }
        if owned {
            if command(old)? != old_command {
                return Err(io::Error::other(
                    "previous login entry changed during migration",
                ));
            }
            remove_source(old)?;
        }
        // The new identity now owns this decision. A later Windows re-enable
        // must survive the user switching Patina's preference off and on again.
        if let Some(transferred) = disabled
            && command(old)?.is_none()
            && approval(old)?
                .as_ref()
                .is_some_and(|v| v.bytes == transferred.bytes)
        {
            delete(APPROVAL, old)?;
        }
        Ok(())
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    left.is_absolute()
        && (left.as_os_str().eq_ignore_ascii_case(right.as_os_str())
            || matches!((left.canonicalize(), right.canonicalize()), (Ok(a), Ok(b)) if a.as_os_str().eq_ignore_ascii_case(b.as_os_str())))
}

fn command_arguments(command: &OsStr) -> Vec<OsString> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::{
        Win32::{
            Foundation::{HLOCAL, LocalFree},
            UI::Shell::CommandLineToArgvW,
        },
        core::PCWSTR,
    };
    let mut text: Vec<_> = command.encode_wide().collect();
    if text.is_empty() || text.contains(&0) {
        return Vec::new();
    }
    text.push(0);
    let mut count = 0;
    unsafe {
        let arguments = CommandLineToArgvW(PCWSTR(text.as_ptr()), &mut count);
        if arguments.is_null() {
            return Vec::new();
        }
        let result = std::slice::from_raw_parts(arguments, count as usize)
            .iter()
            .map(|arg| OsString::from_wide(arg.as_wide()))
            .collect();
        let _ = LocalFree(Some(HLOCAL(arguments.cast())));
        result
    }
}

#[cfg(all(test, feature = "native-tests"))]
#[path = "../../../crates/test-support/login.rs"]
mod fixture;

#[cfg(all(test, feature = "native-tests"))]
#[test]
#[ignore = "isolated Win32 desktop and temporary registry entries"]
fn interrupted_cleanup_preserves_both_commands_and_can_retry() -> io::Result<()> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let target = fixture::TestLoginEntry::for_profile(root.path())?;
    let digest = super::profile_digest(&root.path().canonicalize()?);
    let entry = LoginEntry::new(&digest, Some(root.path()))?;
    let source = fixture::TestLoginEntry::new(format!("{}.{digest}", super::APP_ID))?;
    assert_eq!(source.name.len(), 81);
    assert_eq!(entry.name.len(), 17);
    assert_eq!(entry.name, target.name);
    assert!(entry.previous.contains(&(source.name.clone(), false)));
    let login_for = |parent: &Path| {
        OsString::from(format!(
            r#""{}" --profile-parent "{}" "--autostart""#,
            entry.exe.display(),
            parent.display()
        ))
    };
    assert!(entry.owns_previous(&login_for(root.path()), false));
    assert!(!entry.owns_previous(&login_for(&root.path().join("other-profile")), false));
    let mut with_extra_argument = login_for(root.path());
    with_extra_argument.push(" --main");
    assert!(!entry.owns_previous(&with_extra_argument, false));
    source
        .key
        .set_value(&source.name, &entry.previous_command)?;
    let disabled = RegValue {
        vtype: REG_BINARY,
        bytes: [3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0].as_slice().into(),
    };
    source.approval.set_raw_value(&source.name, &disabled)?;
    let error = entry
        .transfer(&source.name, false, true, |_| {
            assert!(entry.registered()?);
            assert_eq!(entry.status(), LoginStatus::DisabledByWindows);
            Err(io::ErrorKind::PermissionDenied.into())
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(command(&source.name)?, Some(entry.previous_command.clone()));
    assert!(entry.registered()?);
    entry.migrate(&source.name, false, true)?;
    entry.migrate(&source.name, false, true)?;
    assert!(command(&source.name)?.is_none());
    assert_eq!(entry.status(), LoginStatus::DisabledByWindows);
    target.approval.delete_value(&target.name)?;
    source.key.set_value(&source.name, &entry.command)?;
    source.approval.set_raw_value(&source.name, &disabled)?;
    entry.migrate(&source.name, false, false)?;
    assert!(!entry.registered()?);
    entry.apply(true)?;
    assert_eq!(entry.status(), LoginStatus::DisabledByWindows);
    let alternate = fixture::TestLoginEntry::new(entry.alternate_name.clone())?;
    target.key.set_value(&target.name, &"other.exe")?;
    assert!(entry.reconcile(true).is_err());
    assert_eq!(entry.desktop_status(), LoginStatus::DisabledByWindows);
    assert!(alternate.key.get_raw_value(&alternate.name).is_err());
    assert_eq!(
        target.key.get_value::<String, _>(&target.name)?,
        "other.exe"
    );
    Ok(())
}

fn raw(path: &str, name: &str) -> io::Result<Option<RegValue<'static>>> {
    match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(path, KEY_QUERY_VALUE)
        .and_then(|key| key.get_raw_value(name))
    {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn command(name: &str) -> io::Result<Option<OsString>> {
    raw(RUN, name)?
        .map(|v| {
            if v.vtype != REG_SZ {
                return Err(io::Error::other("unsupported login command type"));
            }
            OsString::from_reg_value(&v)
        })
        .transpose()
}

fn approval(name: &str) -> io::Result<Option<RegValue<'static>>> {
    let Some(v) = raw(APPROVAL, name)? else {
        return Ok(None);
    };
    if v.vtype == REG_BINARY && v.bytes.len() == 12 {
        match &v.bytes[..4] {
            [2 | 6, 0, 0, 0] => return Ok(None),
            [3 | 7, 0, 0, 0] => return Ok(Some(v)),
            _ => {}
        }
    }
    Err(io::Error::other("unknown Windows startup approval state"))
}

fn delete(path: &str, name: &str) -> io::Result<()> {
    match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(path, KEY_SET_VALUE)
        .and_then(|key| key.delete_value(name))
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

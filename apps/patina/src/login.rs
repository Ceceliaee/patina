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
    pub(super) default_profile: bool,
    profile_root: PathBuf,
    retired_exe: Option<PathBuf>,
    pub(super) previous: Vec<(String, bool)>,
}

impl LoginEntry {
    pub(super) fn new(root: &Path, profile_parent: Option<&Path>) -> io::Result<Self> {
        let profile_digest = super::profile_digest(root);
        let profile_parent = profile_parent.filter(|_| {
            cfg!(feature = "local-fix")
                || !super::profile_root(None, super::ProfileUse::Inspect)
                    .is_ok_and(|default| same_path(&default, root))
        });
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
        let retired_exe = (exe
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("patina.exe"))
            && exe.with_file_name("patina-installation").is_file())
        .then(|| exe.with_file_name("patina-gpui.exe"));
        let alternate_name = format!("Patina-{}", &profile_digest[..10]);
        Ok(Self {
            // Explorer can abandon the rest of Run when a single record is too large.
            name: format!("Patina.{}", &profile_digest[..10]),
            alternate_name: alternate_name.clone(),
            command: quoted(&exe, true),
            previous_command: quoted(&exe, false),
            default_profile: profile_parent.is_none(),
            profile_root: root.to_owned(),
            exe,
            retired_exe,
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
        let owned = |cmd: &OsString| self.owns_previous(cmd, self.default_profile);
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
            || (tauri && tauri_command(cmd, &self.exe))
            || self.matches_login_arguments(cmd)
    }

    fn matches_login_arguments(&self, cmd: &OsStr) -> bool {
        let args = command_arguments(cmd);
        let Some((program, arguments)) = args.split_first() else {
            return false;
        };
        let program = Path::new(program);
        let matches_executable = same_path(program, &self.exe)
            || self
                .retired_exe
                .as_ref()
                .is_some_and(|old| same_path(program, old));
        if !matches_executable {
            return false;
        }
        login_arguments(arguments, self.default_profile, |parent| {
            super::profile_root(Some(parent), super::ProfileUse::Inspect)
                .is_ok_and(|root| same_path(&root, &self.profile_root))
        })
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
                present |= !self.is_retired(cmd);
            }
            if owned.is_some() || (source.is_none() && *tauri && !registered) {
                disabled = disabled.or(approval(name)?);
            }
        }
        Ok((present, disabled))
    }

    fn is_retired(&self, cmd: &OsStr) -> bool {
        self.retired_exe.as_ref().is_some_and(|old| {
            command_arguments(cmd)
                .first()
                .is_some_and(|exe| same_path(Path::new(exe), old))
        })
    }

    pub(super) fn status(&self) -> LoginStatus {
        let present = match command(&self.name) {
            Ok(None) => false,
            Ok(Some(cmd)) if self.owns_previous(&cmd, self.default_profile) => {
                !self.is_retired(&cmd)
            }
            Ok(Some(_)) => {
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
            && self.owns_previous(&cmd, self.default_profile)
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
            && !self.owns_previous(&current, self.default_profile)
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
        let source_approval = raw(APPROVAL, old)?;
        let disabled = source_approval
            .as_ref()
            .map(is_disabled)
            .transpose()?
            .unwrap_or(false);
        if !owned && !disabled {
            return Ok(());
        }
        let present = self.registered()?;
        if let Some(value) = source_approval.as_ref().filter(|_| disabled) {
            self.preserve_disabled(value)?;
        } else if enabled {
            approval(&self.name)?;
        }
        self.apply(enabled)?;
        let target_disabled = approval(&self.name)?.is_some();
        if disabled && !target_disabled {
            if enabled && !present {
                self.apply(false)?;
            }
            return Err(io::Error::other(
                "startup approval changed during migration",
            ));
        }
        if self.registered()? != enabled || raw(APPROVAL, old)? != source_approval {
            return Err(io::Error::other(
                "login registration changed during migration",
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
        if command(old)?.is_some() {
            return Err(io::Error::other(
                "previous login entry changed during cleanup",
            ));
        }
        if let Some(remaining) = raw(APPROVAL, old)? {
            if Some(remaining) != source_approval {
                return Err(io::Error::other(
                    "previous startup approval changed during cleanup",
                ));
            }
            delete(APPROVAL, old)?;
        }
        Ok(())
    }
}

fn tauri_command(cmd: &OsStr, exe: &Path) -> bool {
    [
        format!("\"{}\" --autostart", exe.display()),
        format!("{} --autostart", exe.display()),
        format!("\"{}\"", exe.display()),
    ]
    .iter()
    .any(|s| cmd.eq_ignore_ascii_case(OsStr::new(s)))
}

fn login_arguments(
    arguments: &[OsString],
    default_profile: bool,
    matches_parent: impl FnOnce(&Path) -> bool,
) -> bool {
    let parent = match arguments {
        [] => return default_profile,
        [flag] => return flag == "--autostart" && default_profile,
        [flag, path] if flag == "-a" => path,
        [first, second, path] if first == "--autostart" && second == "--profile-parent" => path,
        [first, path, last] if first == "--profile-parent" && last == "--autostart" => path,
        _ => return false,
    };
    matches_parent(Path::new(parent))
}

fn same_path(left: &Path, right: &Path) -> bool {
    left.is_absolute()
        && (left.as_os_str().eq_ignore_ascii_case(right.as_os_str())
            || matches!((left.canonicalize(), right.canonicalize()), (Ok(a), Ok(b)) if a.as_os_str().eq_ignore_ascii_case(b.as_os_str())))
}

// The executable has already moved into .patina-previous. Compare its original
// directory, not a file or profile that may no longer exist.
fn uninstall_owns(install: &Path, name: &str, value: &RegValue<'_>) -> bool {
    let tauri = name.eq_ignore_ascii_case("Patina");
    let managed = name.rsplit_once(['.', '-']).is_some_and(|(prefix, id)| {
        id.bytes().all(|b| b.is_ascii_hexdigit())
            && ((id.len() == 10 && prefix.eq_ignore_ascii_case("Patina"))
                || (id.len() == 64
                    && !name.contains('-')
                    && [
                        super::APP_ID,
                        super::PREVIOUS_DESKTOP_ID,
                        super::PREVIOUS_PROFILE,
                    ]
                    .iter()
                    .any(|app| prefix.eq_ignore_ascii_case(app))))
    });
    if !(managed || tauri) || value.vtype != REG_SZ || !value.bytes.len().is_multiple_of(2) {
        return false;
    }
    let Ok(cmd) = OsString::from_reg_value(value) else {
        return false;
    };
    if tauri && tauri_command(&cmd, &install.join("patina.exe")) {
        return true;
    }
    let args = command_arguments(&cmd);
    let Some((program, arguments)) = args.split_first() else {
        return false;
    };
    let program = Path::new(program);
    program.file_name().is_some_and(|file| {
        file.eq_ignore_ascii_case("patina.exe") || file.eq_ignore_ascii_case("patina-gpui.exe")
    }) && program.parent().is_some_and(|dir| same_path(dir, install))
        && login_arguments(arguments, true, Path::is_absolute)
}

pub(super) fn uninstall(
    install: &Path,
    remove_cli: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let run = match user.open_subkey_with_flags(RUN, KEY_QUERY_VALUE) {
        Ok(run) => run,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return remove_cli(),
        Err(e) => return Err(e),
    };
    // Deletion changes the enumeration indices. Snapshot only our commands,
    // leaving Windows' StartupApproved decisions intact across reinstallation.
    let mut owned = Vec::new();
    for item in run.enum_values_os_string() {
        let (name, value) = item?;
        if let Some(name) = name.to_str()
            && uninstall_owns(install, name, &value)
        {
            owned.push((name.to_owned(), value));
        }
    }
    if owned.is_empty() {
        return remove_cli();
    }
    let run = user.open_subkey_with_flags(RUN, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
    let mut removed = 0;
    let result = (|| {
        for (name, expected) in &owned {
            if run.get_raw_value(name)? != *expected {
                return Err(io::Error::other("login command changed before uninstall"));
            }
            run.delete_value(name)?;
            removed += 1;
            if raw(RUN, name)?.is_some() {
                return Err(io::Error::other("login command changed during uninstall"));
            }
        }
        remove_cli()
    })();
    if result.is_err() {
        // NSIS restores the program files on failure. Never overwrite a new command.
        for (name, value) in &owned[..removed] {
            if raw(RUN, name)?.is_none() {
                run.set_raw_value(name, value)?;
            }
        }
    }
    result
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
    let profile = super::profile_root(Some(root.path()), super::ProfileUse::Launch)?;
    let target = fixture::TestLoginEntry::for_profile(&profile)?;
    let digest = super::profile_digest(&profile);
    let entry = LoginEntry::new(&profile, Some(root.path()))?;
    let source = fixture::TestLoginEntry::new(format!("{}.{digest}", super::APP_ID))?;
    assert_eq!(source.name.len(), 81);
    assert_eq!(entry.name.len(), 17);
    assert_eq!(entry.name, target.name);
    assert!(entry.previous.contains(&(source.name.clone(), false)));
    entry.apply(true)?;
    let zero = RegValue {
        vtype: REG_BINARY,
        bytes: [0; 12].as_slice().into(),
    };
    target.approval.set_raw_value(&target.name, &zero)?;
    assert_eq!(entry.desktop_status(), LoginStatus::Registered);
    entry.reconcile(true)?;
    assert_eq!(target.approval.get_raw_value(&target.name)?, zero);
    entry.apply(false)?;
    target.approval.delete_value(&target.name)?;
    let login_for = |parent: &Path| {
        OsString::from(format!(
            r#""{}" --profile-parent "{}" "--autostart""#,
            entry.exe.display(),
            parent.display()
        ))
    };
    assert!(entry.owns_previous(&login_for(root.path()), false));
    let other = tempfile::tempdir()?;
    assert!(!entry.owns_previous(&login_for(other.path()), false));
    assert!(!other.path().join(super::PROFILE_DIRECTORY).exists());
    super::profile_root(Some(other.path()), super::ProfileUse::Launch)?;
    for foreign in [
        login_for(other.path()),
        format!(
            r#""{}" -a "{}""#,
            other.path().join(entry.exe.file_name().unwrap()).display(),
            root.path().display()
        )
        .into(),
    ] {
        source.key.set_value(&source.name, &foreign)?;
        source
            .approval
            .set_value(&source.name, &"foreign approval")?;
        entry.migrate(&source.name, false, true)?;
        assert_eq!(command(&source.name)?, Some(foreign));
        assert_eq!(
            source.approval.get_value::<String, _>(&source.name)?,
            "foreign approval"
        );
        assert!(!entry.registered()?);
    }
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
    Ok(is_disabled(&v)?.then_some(v))
}

fn is_disabled(v: &RegValue<'_>) -> io::Result<bool> {
    if v.vtype == REG_BINARY && v.bytes.len() == 12 {
        if v.bytes.as_ref() == [0; 12] {
            return Ok(false);
        }
        match &v.bytes[..4] {
            [2 | 6, 0, 0, 0] => return Ok(false),
            [3 | 7, 0, 0, 0] => return Ok(true),
            _ => {}
        }
    }
    Err(io::Error::other("unknown Windows startup approval state"))
}

#[test]
fn startup_approval_requires_a_recognized_binary_record() {
    for flag in 0..=u8::MAX {
        for stamp in [0, 0xa5] {
            let mut bytes = [0; 12];
            bytes[0] = flag;
            bytes[4..].fill(stamp);
            let record = RegValue {
                vtype: REG_BINARY,
                bytes: bytes.as_slice().into(),
            };
            let expected = match flag {
                0 if stamp == 0 => Some(false),
                2 | 6 => Some(false),
                3 | 7 => Some(true),
                _ => None,
            };
            assert_eq!(is_disabled(&record).ok(), expected, "{flag} {stamp}");
        }
    }
    for (bytes, expected) in [
        (vec![0; 12], Some(false)),
        (vec![0; 11], None),
        ([&[0; 11][..], &[1]].concat(), None),
        (vec![8; 12], None),
    ] {
        let record = RegValue {
            vtype: REG_BINARY,
            bytes: bytes.into(),
        };
        assert_eq!(is_disabled(&record).ok(), expected);
    }
    assert!(
        is_disabled(&RegValue {
            vtype: REG_SZ,
            bytes: [0; 12].as_slice().into()
        })
        .is_err()
    );
}

#[test]
fn uninstall_matches_only_managed_commands_from_the_original_directory() -> io::Result<()> {
    use winreg::types::ToRegValue;

    let tmp = tempfile::tempdir()?;
    let install = tmp.path().join("Patina 安装");
    std::fs::create_dir(&install)?;
    let exe = install.join("patina.exe");
    let exe = exe.display();
    let cmd = format!(r#""{exe}" --autostart"#);
    let id = "1234567890abcdef".repeat(4);
    let name = "Patina.1234567890";
    let owns = |name: &str, cmd: &str| uninstall_owns(&install, name, &cmd.to_reg_value());
    assert!(owns("Patina", &format!("{exe} --autostart")));
    assert!(owns("Patina", &format!(r#""{exe}""#)));
    for managed in [
        name.to_owned(),
        "Patina-1234567890".into(),
        format!("Ceceliaee.Patina.{id}"),
        format!("Patina.Desktop.{id}"),
        format!("Patina.GPUI.Experimental.{id}"),
    ] {
        assert!(owns(&managed, &cmd));
        assert!(owns(
            &managed,
            &format!(r#""{exe}" -a "C:\missing profile""#)
        ));
        assert!(owns(
            &managed,
            &format!(r#"{cmd} --profile-parent "C:\old""#)
        ));
        assert!(owns(
            &managed,
            &format!(r#""{}\patina-gpui.exe" --autostart"#, install.display())
        ));
    }
    assert!(!owns("My Patina", &cmd));
    assert!(!owns("Patina.123456789X", &cmd));
    assert!(!owns("Patina.1234567890.extra", &cmd));
    assert!(!owns(
        name,
        &format!(r#""{}\patina.exe" --autostart"#, tmp.path().display())
    ));
    assert!(!owns(name, &format!("{cmd} --main")));
    assert!(!owns(name, &format!(r#""{exe}" --today"#)));
    assert!(!owns(name, &format!(r#""{exe}" -a relative"#)));
    assert!(!uninstall_owns(&install, name, &1_u32.to_reg_value()));
    Ok(())
}

#[test]
fn equivalent_login_commands_require_the_same_installation_and_profile() -> io::Result<()> {
    let scratch = tempfile::tempdir()?;
    for folder in ["short", "Example With Spaces", "资料"] {
        let parent = scratch.path().join(folder);
        std::fs::create_dir_all(parent.join(super::PROFILE_DIRECTORY))?;
        let root = super::profile_root(Some(&parent), super::ProfileUse::Inspect)?;
        let entry = LoginEntry::new(&root, Some(&parent))?;
        let alternate = scratch.path().join("different installation.exe");
        let foreign_parent = scratch.path().join("other profile");
        for (exe, same_executable) in [(&entry.exe, true), (&alternate, false)] {
            for (profile, same_profile) in [(&parent, true), (&foreign_parent, false)] {
                let exe = exe.display();
                let profile = profile.display();
                for arguments in [
                    format!(r#"-a "{profile}""#),
                    format!(r#"--autostart --profile-parent "{profile}""#),
                    format!(r#"--profile-parent "{profile}" "--autostart""#),
                ] {
                    let command = format!(r#""{exe}" {arguments}"#);
                    assert_eq!(
                        entry.owns_previous(OsStr::new(&command), false),
                        same_executable && same_profile
                    );
                    assert!(!entry.owns_previous(OsStr::new(&format!("{command} --main")), false));
                }
            }
        }
        assert!(!foreign_parent.exists());
        assert_eq!(entry.name.encode_utf16().count(), 17);
        assert_eq!(command_arguments(&entry.command).len(), 3);
    }
    Ok(())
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

//! Only the staged host from the registered installation may act on the uninstall choice.
use std::{
    ffi::OsString,
    fs, io,
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
    path::{Path, PathBuf},
};
use windows::Win32::{
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    UI::Shell::{CSIDL_APPDATA, SHGetFolderPathW},
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WOW64_64KEY},
};

pub fn delete_app_data() -> io::Result<()> {
    let registered: OsString = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            format!(r"Software\{}", crate::APP_ID),
            KEY_READ | KEY_WOW64_64KEY,
        )?
        .get_value("InstallLocation")?;
    verify_uninstaller(&std::env::current_exe()?, Path::new(&registered))?;
    if crate::profile_parent_from_env().is_some() {
        return Err(io::Error::other("Custom profiles require manual cleanup"));
    }
    // Resolve the Windows known folder independently of the application's environment.
    let mut path = [0u16; 260];
    unsafe { SHGetFolderPathW(None, CSIDL_APPDATA as i32, None, 0, &mut path)? };
    let end = path
        .iter()
        .position(|&c| c == 0)
        .ok_or(io::ErrorKind::InvalidData)?;
    let roaming = PathBuf::from(OsString::from_wide(&path[..end]));
    let profile = patina_cli_protocol::profile::lookup(None)?;
    remove_profile(&roaming, &profile)
}

fn verify_uninstaller(exe: &Path, registered: &Path) -> io::Result<()> {
    let install = registered.canonicalize()?;
    let staged = install.join(".patina-previous").join("patina.exe");
    if !registered.is_absolute()
        || !exe
            .canonicalize()?
            .as_os_str()
            .eq_ignore_ascii_case(staged.as_os_str())
        || install.join("patina.exe").try_exists()?
        || fs::read(install.join("patina-installation"))? != b"patina-desktop"
        || fs::read(install.join(".patina-backing"))? != b"delete-app-data"
    {
        return Err(io::Error::other("Missing uninstall data selection"));
    }
    Ok(())
}

fn remove_profile(roaming: &Path, selected: &Path) -> io::Result<()> {
    let expected = roaming.canonicalize()?.join(crate::PROFILE_DIRECTORY);
    if !selected.try_exists()? {
        return Ok(());
    }
    let root = selected.canonicalize()?;
    if root != expected
        || fs::symlink_metadata(selected)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
    {
        return Err(io::Error::other("Not the default roaming Patina profile"));
    }
    let _lock = crate::lock_profile(&root)?;
    patina_activity::remove_default_profile_data(&root).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_registered_staged_host_and_explicit_choice() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let install = directory.path();
        let staged = install.join(".patina-previous");
        fs::create_dir(&staged)?;
        let host = staged.join("patina.exe");
        fs::write(&host, [])?;
        fs::write(install.join("patina-installation"), b"patina-desktop")?;
        let choice = install.join(".patina-backing");
        fs::write(&choice, [])?;
        assert!(verify_uninstaller(&host, install).is_err());
        fs::write(choice, b"delete-app-data")?;
        verify_uninstaller(&host, install)?;
        assert!(verify_uninstaller(&host, &staged).is_err());
        let normal = install.join("patina.exe");
        fs::write(&normal, [])?;
        assert!(verify_uninstaller(&normal, install).is_err());
        assert!(verify_uninstaller(&host, install).is_err());
        Ok(())
    }

    #[test]
    fn rejects_other_and_in_use_profiles() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let parent = folder.path();
        let root = parent.join("Patina");
        let other = parent.join("other/Patina");
        fs::create_dir_all(&other)?;
        assert!(remove_profile(parent, &other).is_err());
        assert!(!other.join("instance.lock").exists());
        remove_profile(parent, &root)?;
        assert!(!root.exists());
        fs::create_dir(&root)?;
        let lock = crate::lock_profile(&root)?;
        assert!(remove_profile(parent, &root).is_err());
        drop(lock);
        remove_profile(parent, &root)
    }
}

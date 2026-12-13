//! Default, custom and older installations use the same profile lookup.
//! Never create directories, open a database or start a process here.
use std::{
    env, io,
    path::{Path, PathBuf},
};

pub const PROFILE_DIRECTORY: &str = "Patina";
pub const PREVIOUS_DESKTOP_ID: &str = "Patina.Desktop";
pub const PREVIOUS_PROFILE: &str = "Patina.GPUI.Experimental";

pub fn lookup(parent: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(parent) = parent {
        return select(parent, None, false);
    }
    let roaming = env::var_os("APPDATA").ok_or(io::ErrorKind::NotFound)?;
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    select(Path::new(&roaming), local.as_deref(), false)
}

pub fn select(
    parent: &Path,
    previous_parent: Option<&Path>,
    adopting_tauri: bool,
) -> io::Result<PathBuf> {
    if !parent.is_absolute() || !parent.is_dir() {
        return Err(io::Error::other(
            "profile parent must be an existing absolute directory",
        ));
    }
    let root = parent.join(PROFILE_DIRECTORY);
    let previous_parent = previous_parent.filter(|p| p.is_absolute() && *p != parent);
    for base in [Some(parent), previous_parent].into_iter().flatten() {
        if let Some(profile) = existing_profile(base)? {
            // A Tauri installation has its own production database. Older desktop
            // identities keep their data when the installer first adopts that database.
            if adopting_tauri && !profile.ends_with(PROFILE_DIRECTORY) {
                break;
            }
            return Ok(profile);
        }
        if base != parent && !root.join("patina.db").try_exists()? {
            let local = base.join(PROFILE_DIRECTORY);
            if local.join("patina.db").try_exists()? {
                return Ok(local);
            }
        }
    }
    Ok(root)
}

fn existing_profile(parent: &Path) -> io::Result<Option<PathBuf>> {
    let root = parent.join(PROFILE_DIRECTORY);
    // A previous profile can store its database here while keeping the lock and settings elsewhere.
    if root.is_dir()
        && (root.join("instance.lock").try_exists()?
            || root.join("database-location.json").try_exists()?)
    {
        return Ok(Some(root));
    }
    // Database locations and pending moves can contain absolute paths into the original profile.
    for name in [PREVIOUS_DESKTOP_ID, PREVIOUS_PROFILE] {
        let previous = parent.join(name);
        if previous.try_exists()? {
            if !previous.is_dir() {
                return Err(io::Error::other("previous profile path is not a directory"));
            }
            return Ok(Some(previous));
        }
    }
    Ok(None)
}

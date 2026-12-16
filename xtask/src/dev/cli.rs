use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env,
    ffi::OsString,
    fs, io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};

#[derive(Serialize, Deserialize)]
struct Session {
    workspace: PathBuf,
    profile_parent: PathBuf,
}

pub(super) fn write_session(dir: &Path, root: &Path, profile: &Path) -> io::Result<()> {
    let session = Session {
        workspace: root.to_owned(),
        profile_parent: profile.to_owned(),
    };
    fs::write(dir.join("cli.json"), serde_json::to_vec(&session)?)
}

fn process_image(pid: u32) -> Option<PathBuf> {
    // The process may already have exited since the snapshot.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut buf = vec![0; 32768];
    let mut len = buf.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(
            process.as_raw_handle(),
            PROCESS_NAME_WIN32,
            buf.as_mut_ptr(),
            &mut len,
        )
    } == 0
    {
        return None;
    }
    Some(OsString::from_wide(&buf[..len as usize]).into())
}

fn running_images() -> io::Result<HashSet<PathBuf>> {
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut row = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // The tray host, UI and probe can all use the same executable.
    let mut images = HashSet::new();
    let name: Vec<_> = "patina.exe\0".encode_utf16().collect();
    let mut next = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut row) };
    while next != 0 {
        if row.szExeFile.starts_with(&name)
            && let Some(path) = process_image(row.th32ProcessID)
            && let Ok(path) = path.canonicalize()
        {
            images.insert(path);
        }
        next = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut row) };
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
        return Err(error);
    }
    Ok(images)
}

fn preview(root: &Path, images: &HashSet<PathBuf>) -> io::Result<Command> {
    // Resolve Windows short names on both sides, including TEMP and the checkout.
    let temp = env::temp_dir().canonicalize()?;
    let root = root.canonicalize()?;
    let mut matches = images.iter().filter_map(|image| {
        let bin = image.parent()?;
        let dir = bin.parent()?;
        if dir.parent()? != temp
            || !dir.file_name()?.to_str()?.starts_with("patina-dev-")
            || !bin.file_name()?.to_str()?.starts_with("bin-")
            || image.file_name()? != "patina.exe"
        {
            return None;
        }
        let session: Session =
            serde_json::from_slice(&fs::read(dir.join("cli.json")).ok()?).ok()?;
        (session.workspace.is_absolute() && session.workspace.canonicalize().ok()? == root)
            .then_some((bin.join("patina.com"), session.profile_parent))
    });
    let Some((cli, profile)) = matches.next() else {
        return Err(io::Error::other(
            "No running Patina preview for this checkout.",
        ));
    };
    if matches.next().is_some() {
        return Err(io::Error::other(
            "Multiple Patina previews for this checkout.",
        ));
    }
    if !cli.is_file() || cli.canonicalize()? != cli || !profile.is_absolute() {
        return Err(io::Error::other("Missing preview CLI or invalid profile."));
    }
    let mut command = Command::new(cli);
    command.arg("--profile-parent").arg(profile);
    Ok(command)
}

pub(crate) fn command(root: &Path, args: impl Iterator<Item = OsString>) -> io::Result<Command> {
    let mut command = preview(root, &running_images()?)?;
    for arg in args {
        if arg == "--profile-parent" || arg.as_encoded_bytes().starts_with(b"--profile-parent=") {
            return Err(io::Error::other("The preview selects its own profile."));
        }
        command.arg(arg);
    }
    Ok(command)
}

#[test]
fn only_one_running_pair_from_this_checkout_is_eligible() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    let mut images = HashSet::new();
    let installed = root.path().join("patina.exe");
    fs::write(&installed, [])?;
    images.insert(installed.canonicalize()?);

    let first = tempfile::Builder::new().prefix("patina-dev-").tempdir()?;
    let second = tempfile::Builder::new().prefix("patina-dev-").tempdir()?;
    for session in [&first, &second] {
        let bin = session.path().join("bin-preview");
        fs::create_dir(&bin)?;
        fs::write(bin.join("patina.exe"), [])?;
        fs::write(bin.join("patina.com"), [])?;
        images.insert(bin.join("patina.exe").canonicalize()?);
        write_session(session.path(), other.path(), other.path())?;
    }
    assert!(preview(root.path(), &images).is_err());
    let profile = root.path().join("预览 profile");
    write_session(first.path(), root.path(), &profile)?;
    let command = preview(root.path(), &images)?;
    let cli = first.path().join("bin-preview/patina.com");
    assert_eq!(command.get_program(), cli.canonicalize()?);
    assert_eq!(command.get_args().nth(1), Some(profile.as_os_str()));
    write_session(second.path(), root.path(), &profile)?;
    assert!(preview(root.path(), &images).is_err());
    write_session(second.path(), other.path(), other.path())?;
    write_session(first.path(), root.path(), Path::new(""))?;
    assert!(preview(root.path(), &images).is_err());
    write_session(first.path(), root.path(), &profile)?;
    fs::remove_file(cli)?;
    assert!(preview(root.path(), &images).is_err());
    Ok(())
}

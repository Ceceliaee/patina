//! Native controls on the installer's private test desktop. The only host is fixture.exe.
use super::{Error, HKEY_CURRENT_USER, RegKey, wait_file};
use patina_test_support::polling::wait_observed;
use std::{
    fs,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    Storage::FileSystem::GetShortPathNameW,
    UI::{
        Shell::{CSIDL_DESKTOPDIRECTORY, CSIDL_PROGRAMS, SHGetFolderPathW},
        WindowsAndMessaging::*,
    },
};

fn message(hwnd: HWND, msg: u32, w: usize, l: isize) -> Option<usize> {
    let mut result = 0;
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            msg,
            WPARAM(w),
            LPARAM(l),
            SMTO_ABORTIFHUNG,
            500,
            Some(&mut result),
        )
    };
    (sent.0 != 0).then_some(result)
}

fn find(parent: Option<HWND>, pid: u32, name: &str, labels: &mut Vec<String>) -> Option<HWND> {
    let mut previous = None;
    while let Ok(hwnd) = unsafe { FindWindowExW(parent, previous, None, None) } {
        previous = Some(hwnd);
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner)) };
        if owner != pid || !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            continue;
        }
        // GetWindowTextW cannot retrieve another process's control text.
        let mut text = [0u16; 512];
        if let Some(n) = message(hwnd, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize)
            && (1..text.len()).contains(&n)
        {
            let label = String::from_utf16_lossy(&text[..n]).replace('&', "");
            if label == name
                && unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & WS_DISABLED.0 == 0
            {
                return Some(hwnd);
            }
            // Directory fields and error details can contain the user's Windows path.
            labels.extend(
                label
                    .lines()
                    .filter(|line| !line.contains(['\\', '/']) && !line.is_empty())
                    .map(str::to_owned),
            );
        }
        if let Some(child) = find(Some(hwnd), pid, name, labels) {
            return Some(child);
        }
    }
    None
}

struct Wizard(Child);
impl Drop for Wizard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Wizard {
    fn control(&self, name: &str) -> Result<HWND, Error> {
        let mut last = Vec::new();
        wait_observed(name, || {
            let mut visible = Vec::new();
            if let Some(hwnd) = find(None, self.0.id(), name, &mut visible) {
                return Ok(Ok(hwnd));
            }
            if visible
                .iter()
                .any(|s| matches!(s.as_str(), "OK" | "确定" | "Yes" | "Abort" | "Retry"))
            {
                return Ok(Err(format!(
                    "Unexpected dialog waiting for {name}: {visible:?}"
                )
                .into()));
            }
            if !visible.is_empty() {
                last = visible;
            }
            Err(format!(
                "PID {} last visible controls: {last:?}",
                self.0.id()
            ))
        })?
    }
    fn click(&self, name: &str) -> Result<(), Error> {
        let hwnd = self.control(name)?;
        if name == "Install" {
            let parent = unsafe { GetParent(hwnd)? };
            let id = unsafe { GetDlgCtrlID(hwnd) };
            // The StartMenu plugin runs a nested dialog loop. Send its parent the
            // button notification without relying on the test desktop's focus.
            unsafe {
                PostMessageW(
                    Some(parent),
                    WM_COMMAND,
                    WPARAM(id as usize),
                    LPARAM(hwnd.0 as isize),
                )?
            };
        } else {
            unsafe { PostMessageW(Some(hwnd), BM_CLICK, WPARAM(0), LPARAM(0))? };
        }
        Ok(())
    }
    fn checkbox(&self, name: &str, default: bool, want: bool) -> Result<(), Error> {
        let hwnd = self.control(name)?;
        let state = || message(hwnd, BM_GETCHECK, 0, 0);
        assert_eq!(state(), Some(default as usize), "{name} default");
        if default != want {
            self.click(name)?;
            wait_observed(name, || {
                (state() == Some(want as usize))
                    .then_some(())
                    .ok_or_else(|| "toggle pending".into())
            })?;
        }
        Ok(())
    }
    fn finish(self, name: &str) -> Result<(), Error> {
        self.click(name)?;
        self.exit()
    }
    fn exit(mut self) -> Result<(), Error> {
        let status = wait_observed("wizard exit", || {
            self.0
                .try_wait()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "still running".into())
        })?;
        assert!(status.success(), "wizard exited with {status}");
        Ok(())
    }
}

fn shell_folder(id: u32) -> Result<PathBuf, Error> {
    let mut path = [0u16; 260];
    unsafe { SHGetFolderPathW(None, id as i32, None, 0, &mut path)? };
    let end = path
        .iter()
        .position(|&c| c == 0)
        .ok_or("missing path terminator")?;
    Ok(String::from_utf16(&path[..end])?.into())
}

// An uninstaller can receive an 8.3 alias even when the shell saved a long path.
// On volumes without aliases Windows returns the original spelling.
fn short_path(dir: &Path) -> Result<String, Error> {
    let mut buf = [0u16; 260];
    let path = windows::core::HSTRING::from(dir.as_os_str());
    let len = unsafe { GetShortPathNameW(&path, Some(&mut buf)) } as usize;
    assert!(
        (1..buf.len()).contains(&len),
        "invalid short path length {len}"
    );
    Ok(String::from_utf16(&buf[..len])?)
}

struct Links {
    desktop: PathBuf,
    menu: PathBuf,
}
impl Drop for Links {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.desktop);
        let _ = fs::remove_file(&self.menu);
        let _ = fs::remove_dir(self.menu.parent().unwrap());
    }
}

pub(super) fn exercise(setup: &Path, id: &str, root: &Path) -> Result<(), Error> {
    let desktop = shell_folder(CSIDL_DESKTOPDIRECTORY)?.join(format!("{id}.lnk"));
    let folder = shell_folder(CSIDL_PROGRAMS)?.join(id);
    let legacy_menu = folder.with_file_name(format!("{id}.lnk"));
    assert!(!desktop.try_exists()? && !folder.try_exists()? && !legacy_menu.try_exists()?);
    let links = Links {
        desktop,
        menu: folder.join(format!("{id}.lnk")),
    };
    let mut other_link = None;
    for (menu, run, shortcut, login, delete) in [
        (true, true, true, Some(true), Some(false)),
        (false, false, false, Some(true), Some(true)),
        (false, false, false, Some(false), Some(false)),
        (true, true, false, Some(false), None),
        (true, false, true, None, Some(false)),
    ] {
        let actions = tempfile::tempdir_in(root)?;
        let install = actions.path().join("wizard install");
        if login.is_none() {
            fs::create_dir(actions.path().join("Patina"))?;
            fs::write(actions.path().join("Patina/patina.db"), b"retained")?;
        }
        let start = |file: &Path, destination: String| -> Result<Wizard, Error> {
            Ok(Wizard(
                Command::new(file)
                    .env("PATINA_PROFILE_PARENT", actions.path())
                    .env("PATINA_TEST_WIZARD_ACTIONS", actions.path())
                    .raw_arg(destination)
                    .spawn()?,
            ))
        };
        let wizard = start(setup, format!("/D={}", install.display()))?;
        wizard.control("Welcome to Patina Setup")?;
        wizard.click("Next >")?;
        wizard.control("Choose Install Location")?;
        wizard.click("Next >")?;
        wizard.control("Choose Start Menu Folder")?;
        wizard.checkbox("Do not create shortcuts", false, !menu)?;
        wizard.click("Install")?;
        wizard.control("Completing Patina Setup")?;
        wizard.checkbox("Run Patina", true, run)?;
        wizard.checkbox("Create desktop shortcut", true, shortcut)?;
        let startup = "Run at startup";
        if let Some(enabled) = login {
            wizard.checkbox(startup, true, enabled)?;
        } else {
            assert!(find(None, wizard.0.id(), startup, &mut Vec::new()).is_none());
        }
        let opened = actions.path().join("opened");
        let login_request = actions.path().join("login");
        assert!(!opened.try_exists()?, "Patina ran before Finish");
        assert!(
            !login_request.try_exists()?,
            "startup requested before Finish"
        );
        assert!(
            !links.desktop.try_exists()?,
            "desktop link created before Finish"
        );
        wizard.finish("Finish")?;
        if run {
            wait_file(&opened);
        }
        assert_eq!(opened.is_file(), run);
        assert_eq!(login_request.is_file(), login == Some(true));
        assert_eq!(links.desktop.is_file(), shortcut);
        assert_eq!(links.menu.is_file(), menu);
        assert!(!actions.path().join("delete").exists());
        if !menu {
            // Clear the fixture's record so a repeated setup request is observable.
            if login == Some(true) {
                fs::remove_file(&login_request)?;
            }
            start(setup, format!("/S /D={}", install.display()))?.exit()?;
            wait_file(&opened);
            fs::remove_file(&opened)?;
            assert!(!login_request.try_exists()?, "upgrade repeated login setup");
            assert!(!links.menu.exists() && !legacy_menu.exists() && !links.desktop.exists());
        }

        // _?= keeps NSIS in the observed process instead of restarting from %TEMP%.
        let uninstaller = install.join("Uninstall.exe");
        let destination = if run && shortcut {
            other_link = Some(fs::read(&links.desktop)?);
            format!("_?={}", short_path(&install)?)
        } else {
            format!("_?={}", install.display())
        };
        // A same-name link targeting another installation must survive.
        let foreign = other_link.as_ref().filter(|_| !shortcut && run);
        if let Some(bytes) = foreign {
            fs::write(&links.desktop, bytes)?;
        }
        if let Some(checked) = delete {
            let wizard = start(&uninstaller, destination)?;
            wizard.checkbox("Delete the application data", false, checked)?;
            // Model a shell reader that briefly blocks deletion of the desktop link.
            let reader = if run && shortcut {
                Some(
                    fs::OpenOptions::new()
                        .read(true)
                        .share_mode(1)
                        .open(&links.desktop)?,
                )
            } else {
                None
            };
            wizard.click("Uninstall")?;
            if let Some(reader) = reader {
                wait_observed("Start Menu shortcut removal", || {
                    (!links.menu.exists())
                        .then_some(())
                        .ok_or_else(|| "still present".into())
                })?;
                std::thread::sleep(std::time::Duration::from_millis(100));
                drop(reader);
            }
            wizard.control("Uninstallation Complete")?;
            wizard.finish("Close")?;
        } else {
            // A command-line argument cannot stand in for an interactive selection.
            start(&uninstaller, format!("/S --delete-app-data {destination}"))?.exit()?;
        }
        assert!(actions.path().join("unregistered").is_file());
        assert_eq!(
            actions.path().join("delete").is_file(),
            delete == Some(true)
        );
        assert!(!opened.exists() || run);
        if let Some(bytes) = foreign {
            assert_eq!(&fs::read(&links.desktop)?, bytes);
            fs::remove_file(&links.desktop)?;
        }
        assert!(
            !links.desktop.try_exists()?,
            "desktop shortcut left behind (run={run}, login={login:?})"
        );
        assert!(!links.menu.try_exists()?, "Start Menu shortcut left behind");
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for key in [
            format!(r"Software\{id}"),
            format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{id}"),
        ] {
            let result = hkcu.open_subkey(&key);
            assert!(
                matches!(result, Err(e) if e.kind() == std::io::ErrorKind::NotFound),
                "registration left behind: {key}"
            );
        }
        assert!(!install.join("patina.exe").exists());
    }
    Ok(())
}

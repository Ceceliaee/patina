#[cfg(test)]
mod tests;
mod watch;

use std::{
    env, fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};
use windows_sys::Win32::System::{
    Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler},
    Threading::CREATE_NO_WINDOW,
};

static STOP: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn interrupt(event: u32) -> i32 {
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        STOP.store(true, Ordering::Relaxed);
        return 1;
    }
    0
}

#[derive(PartialEq)]
struct Version {
    desktop: SystemTime,
    cli: SystemTime,
}

struct Preview {
    dir: tempfile::TempDir,
    binary: PathBuf,
    version: Version,
}

fn prepare(root: &Path, session: &Path, running: Option<&Preview>) -> io::Result<Option<Preview>> {
    let mut command = crate::desktop::command(root);
    // Isolate fixture outputs from any shared Cargo target directory.
    if cfg!(test) {
        command.arg("--target-dir").arg(root.join("target"));
    }
    let binaries = crate::desktop::build(command)?;
    let version = Version {
        desktop: fs::metadata(&binaries.desktop)?.modified()?,
        cli: fs::metadata(&binaries.cli)?.modified()?,
    };
    if running.is_some_and(|preview| preview.version == version) || STOP.load(Ordering::Relaxed) {
        return Ok(None);
    }
    // Windows locks running executables. Stage the complete pair before asking
    // the previous host to quit. Both programs derive their pipe from this directory.
    let dir = tempfile::Builder::new()
        .prefix("bin-")
        .tempdir_in(session)?;
    fs::copy(&binaries.desktop, dir.path().join("patina.exe"))?;
    fs::copy(&binaries.cli, dir.path().join("patina.com"))?;
    Ok(Some(Preview {
        dir,
        binary: binaries.desktop,
        version,
    }))
}

fn stop(preview: &mut Option<Child>) -> io::Result<()> {
    if let Some(mut child) = preview.take() {
        // EOF asks the tray host to flush the recorder and close its window process.
        drop(child.stdin.take());
        child.wait()?;
    }
    Ok(())
}

pub(super) fn run(root: &Path, mut args: Vec<String>) -> io::Result<()> {
    if args.is_empty() {
        args.push("--main".into());
    }
    if args
        .iter()
        .any(|arg| !matches!(arg.as_str(), "--main" | "--today" | "--mini"))
    {
        return Err(io::Error::other(
            "Usage: cargo xtask dev [--main | --today | --mini]",
        ));
    }
    let profile = if let Some(parent) =
        env::var_os("PATINA_PROFILE_PARENT").or_else(|| env::var_os("PATINA_GPUI_PROFILE_PARENT"))
    {
        PathBuf::from(parent)
    } else {
        let local =
            env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("missing LOCALAPPDATA"))?;
        let local = PathBuf::from(local);
        let path = local.join("Patina.Dev");
        let previous = local.join("Patina.GPUI.Dev");
        if !path.try_exists()? && previous.join("Patina.GPUI.Experimental").try_exists()? {
            previous
        } else {
            fs::create_dir_all(&path)?;
            path
        }
    };
    if unsafe { SetConsoleCtrlHandler(Some(interrupt), 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    develop(root, &profile, &args)
}

fn develop(root: &Path, profile: &Path, args: &[String]) -> io::Result<()> {
    let watcher = watch::SourceWatcher::new(root)?;
    let session = tempfile::Builder::new().prefix("patina-dev-").tempdir()?;
    fs::write(
        session.path().join("cli.json"),
        serde_json::to_vec(&serde_json::json!({
            "workspace": root,
            "profile_parent": profile,
        }))?,
    )?;
    let mut running = None;
    let mut preview: Option<Child> = None;
    let mut changed = true;
    eprintln!(
        "Watching Patina sources. Ctrl+C to exit. Profile: {}",
        profile.display()
    );
    while !STOP.load(Ordering::Relaxed) {
        let staged = if changed {
            // Exit 75 requests a fresh host even if neither binary changed.
            let active = preview.as_ref().and(running.as_ref());
            prepare(root, session.path(), active).unwrap_or_else(|error| {
                eprintln!(
                    "Could not prepare Patina and CLI: {error}. Save a source file to retry."
                );
                None
            })
        } else {
            None
        };
        if let Some(child) = &mut preview
            && let Some(status) = child.try_wait()?
        {
            if status.code() == Some(75) {
                preview = None;
                changed = true;
                continue;
            }
            if !status.success() {
                return Err(io::Error::other(format!(
                    "Patina exited with {status} (profile {})",
                    profile.display()
                )));
            }
            break;
        }
        if let Some(staged) = staged
            && !STOP.load(Ordering::Relaxed)
        {
            stop(&mut preview)?;
            let next = Command::new(staged.dir.path().join("patina.exe"))
                .args(args)
                .env("PATINA_PROFILE_PARENT", profile)
                .env("PATINA_DEV_SESSION", session.path())
                .env("PATINA_DEV_LAUNCHER_PID", std::process::id().to_string())
                .env("PATINA_DEV_BINARY", &staged.binary)
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::piped())
                .spawn()?;
            if running.is_some() {
                // The outgoing foreground UI granted the launcher permission before closing.
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(next.id())
                };
            }
            preview = Some(next);
            running = Some(staged);
            eprintln!("Patina started. PowerShell: .\\patina.ps1 tracking status");
        }
        changed = watcher.wait_for_change(250)?;
        if changed {
            while !STOP.load(Ordering::Relaxed) {
                if !watcher.wait_for_change(150)? {
                    break;
                }
            }
        }
    }
    stop(&mut preview)
}

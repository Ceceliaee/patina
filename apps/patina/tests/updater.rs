#[path = "../../../crates/test-support/children.rs"]
mod children;
#[path = "../../../crates/test-support/windows.rs"]
mod desktop;
#[path = "../../../crates/test-support/recording.rs"]
mod fixture;
use desktop::{ComApartment, Error, TestChild, controls, wait, window};
use fixture::seed;
use std::{fs, process::Command};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        Graphics::Gdi::ScreenToClient,
        UI::{Accessibility::*, HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};

fn named(hwnd: HWND, label: &str) -> Option<IUIAutomationElement> {
    controls(hwnd)
        .ok()?
        .into_iter()
        .rev()
        .find(|el| unsafe { el.CurrentName().is_ok_and(|n| n == label) })
}
fn button(hwnd: HWND, label: &str) -> Option<IUIAutomationElement> {
    controls(hwnd).ok()?.into_iter().rev().find(|el| unsafe {
        el.CurrentControlType().ok() == Some(UIA_ButtonControlTypeId)
            && el.CurrentName().is_ok_and(|n| n == label)
    })
}
fn click(hwnd: HWND, label: &str) -> Result<(), Error> {
    let el = wait(label, || {
        button(hwnd, label).filter(|el| unsafe { el.CurrentIsEnabled().is_ok_and(|v| v.as_bool()) })
    })?;
    unsafe {
        let r = el.CurrentBoundingRectangle()?;
        let mut point = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        ScreenToClient(hwnd, &mut point).ok()?;
        let position = LPARAM(((point.y as isize) << 16) | point.x as isize);
        PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), position)?;
        PostMessageW(Some(hwnd), WM_LBUTTONDOWN, WPARAM(1), position)?;
        PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), position)?;
    }
    Ok(())
}
fn key(hwnd: HWND, code: usize) -> Result<(), Error> {
    unsafe {
        PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(code), LPARAM(1))?;
        PostMessageW(Some(hwnd), WM_KEYUP, WPARAM(code), LPARAM(0xc0000001))?;
    }
    Ok(())
}

#[test]
#[ignore = "isolated Win32 desktop"]
fn native_update_download_confirmation_and_navigation() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    let _com = ComApartment::init()?;
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let root = tempfile::tempdir()?;
    let dir = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&dir)?;
    seed(&dir.join("patina.db"))?;
    let fixture = root.path().join("updater-fixture");
    fs::create_dir(&fixture)?;
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/updater/tests/fixtures/feed");
    for file in ["config.json", "manifest.json", "payload.bin"] {
        fs::copy(source.join(file), fixture.join(file))?;
    }
    let mut child = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .arg("--today")
            .env("PATINA_PROFILE_PARENT", root.path())
            .env("PATINA_UPDATE_FIXTURE", &fixture)
            .spawn()?,
    );
    let hwnd = wait("main", || {
        children::find(child.0.id(), |p| window(p, w!("Patina")))
    })?;
    click(hwnd, "Update")?;
    wait("title bar opens update details on Today", || {
        button(hwnd, "Release notes")
    })?;
    click(hwnd, "Later")?;
    wait("dismissing details retains the update entry", || {
        button(hwnd, "Update").filter(|_| button(hwnd, "Later").is_none())
    })?;
    click(hwnd, "About")?;
    click(hwnd, "Check updates")?;
    wait("available update", || button(hwnd, "Download now"))?;
    wait("version comparison", || named(hwnd, "v0.1.0 → v0.2.0"))?;
    wait("release notes preview", || {
        named(hwnd, "Migration fixture release notes")
    })?;
    assert!(named(hwnd, "离线样本更新说明").is_none());
    click(hwnd, "Download now")?;
    click(hwnd, "Restart to install")?;
    wait("one confirmation starts the downloaded installer", || {
        named(hwnd, "Update installation failed")
    })?;
    assert!(button(hwnd, "Cancel").is_none());
    assert!(child.0.try_wait()?.is_none());
    click(hwnd, "Check updates")?;
    click(hwnd, "Check again")?;
    click(hwnd, "Download now")?;
    click(hwnd, "Later")?;
    click(hwnd, "Settings")?;
    click(hwnd, "About")?;
    click(hwnd, "Check updates")?;
    wait("reopen downloaded release notes", || {
        button(hwnd, "Restart to install")
    })?;
    key(hwnd, 0x1b)?;
    wait("escape dismissed release notes", || {
        button(hwnd, "Later").is_none().then_some(())
    })?;
    assert!(child.0.try_wait()?.is_none());
    click(hwnd, "Check updates")?;
    click(hwnd, "Restart to install")?;
    wait("installation failure", || {
        named(hwnd, "Update installation failed")
    })?;
    assert!(child.0.try_wait()?.is_none());
    // A fresh check can report failure without executing the previously downloaded file.
    fs::write(fixture.join("manifest.json"), "invalid manifest")?;
    click(hwnd, "Check updates")?;
    click(hwnd, "Check again")?;
    wait("check failure", || named(hwnd, "Could not check updates"))?;
    assert!(button(hwnd, "Restart to install").is_none());
    key(hwnd, 0x1b)?;
    let toggle = wait("automatic update switch", || {
        controls(hwnd).ok()?.into_iter().find_map(|el| unsafe {
            if el.CurrentName().ok()? != "Automatic updates" {
                return None;
            }
            el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .ok()
        })
    })?;
    unsafe {
        assert_eq!(toggle.CurrentToggleState()?, ToggleState_Off);
        toggle.Toggle()?;
        wait("automatic updates enabled", || {
            (toggle.CurrentToggleState().ok()? == ToggleState_On).then_some(())
        })?;
    }
    fs::copy(source.join("manifest.json"), fixture.join("manifest.json"))?;
    click(hwnd, "Check updates")?;
    wait(
        "manual check with automatic updates displays the offer",
        || button(hwnd, "Download now"),
    )?;
    click(hwnd, "Later")?;
    wait("dismissed offer before minimizing", || {
        button(hwnd, "Check updates").filter(|_| button(hwnd, "Later").is_none())
    })?;
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
    wait("minimized main window", || unsafe {
        IsIconic(hwnd).as_bool().then_some(())
    })?;
    let payload_size = fs::metadata(fixture.join("payload.bin"))?.len();
    desktop::wait_observed("background download finished", || {
        let finished = fs::read_dir(dir.join("updates"))
            .map_err(|error| error.to_string())?
            .flatten()
            .any(|entry| {
                fs::metadata(entry.path().join("Patina-setup.exe"))
                    .is_ok_and(|file| file.len() == payload_size)
            });
        if finished {
            Ok(())
        } else {
            Err(format!(
                "installer not ready, minimized={}, foreground={}",
                unsafe { IsIconic(hwnd).as_bool() },
                unsafe { GetForegroundWindow() == hwnd },
            ))
        }
    })?;
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
    }
    wait("restored main window", || unsafe {
        (!IsIconic(hwnd).as_bool()).then_some(())
    })?;
    click(hwnd, "Check updates")?;
    wait("downloaded notes after returning to foreground", || {
        button(hwnd, "Restart to install")
    })?;
    assert!(child.0.try_wait()?.is_none());
    verify_background_relaunch(&fixture)?;
    Ok(())
}

fn verify_background_relaunch(fixture: &std::path::Path) -> Result<(), Error> {
    for mode in [
        "--resume-tray",
        "--resume-mini",
        "--resume-mini-collapsed",
        "--resume-main-minimized",
        "--resume-main-minimized-mini",
        "--resume-main-minimized-mini-collapsed",
    ] {
        let root = tempfile::tempdir()?;
        let profile = root.path().join(patina::PROFILE_DIRECTORY);
        fs::create_dir(&profile)?;
        seed(&profile.join("patina.db"))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let pool = patina_activity::open_database(&profile.join("patina.db")).await?;
            sqlx::query("UPDATE settings SET value='0' WHERE key='start_minimized'")
                .execute(&pool)
                .await?;
            pool.close().await;
            Ok::<_, Error>(())
        })?;
        let child = TestChild(
            Command::new(env!("CARGO_BIN_EXE_patina"))
                .arg(mode)
                .arg("--profile-parent")
                .arg(root.path())
                .env("PATINA_PROFILE_PARENT", root.path())
                .env("PATINA_UPDATE_FIXTURE", fixture)
                .spawn()?,
        );
        wait("resident update check started after relaunch", || {
            profile
                .join("updates/daily-check.json")
                .is_file()
                .then_some(())
        })?;
        let find = |title| children::find(child.0.id(), |pid| window(pid, title));
        if mode.starts_with("--resume-main-minimized") {
            wait("restored minimized main window", || {
                find(w!("Patina")).filter(|h| unsafe { IsIconic(*h).as_bool() })
            })?;
        } else {
            assert!(find(w!("Patina")).is_none());
        }
        if matches!(mode, "--resume-tray" | "--resume-main-minimized") {
            assert!(find(w!("Patina Mini")).is_none());
        } else {
            let mini = wait("restored Mini", || find(w!("Patina Mini")))?;
            let tid = unsafe { GetWindowThreadProcessId(mini, None) };
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as _,
                ..Default::default()
            };
            unsafe { GetGUIThreadInfo(tid, &mut info)? };
            assert_ne!(info.hwndActive, mini);
            if mode.ends_with("mini-collapsed") {
                wait("restored folded Mini", || {
                    controls(mini).ok()?.into_iter().find(|el| unsafe {
                        el.CurrentName()
                            .is_ok_and(|name| name.to_string().starts_with("Open mini window"))
                    })
                })?;
            }
        }
    }
    Ok(())
}

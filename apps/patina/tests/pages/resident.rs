use super::*;
use std::os::windows::process::CommandExt;
use windows::Win32::UI::Shell::{NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect};
#[path = "../../../../crates/test-support/login.rs"]
mod login;
use login::TestLoginEntry;

fn current_toggle(hwnd: HWND, name: &str) -> Result<IUIAutomationElement, String> {
    controls(hwnd)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|el| unsafe {
            el.CurrentName().is_ok_and(|n| n == name)
                && el
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .is_ok()
        })
        .ok_or_else(|| format!("missing switch {name}"))
}

fn toggle_element(hwnd: HWND, name: &str) -> Result<IUIAutomationElement, Error> {
    Ok(desktop::wait_observed(name, || current_toggle(hwnd, name))?)
}

fn toggle(hwnd: HWND, name: &str) -> Result<IUIAutomationTogglePattern, Error> {
    Ok(unsafe { toggle_element(hwnd, name)?.GetCurrentPatternAs(UIA_TogglePatternId)? })
}

fn change(hwnd: HWND, name: &str, expected: ToggleState, keyboard: bool) -> Result<(), Error> {
    let enabled = || unsafe {
        let el = current_toggle(hwnd, name)?;
        if !el.CurrentIsEnabled().map_err(|e| e.to_string())?.as_bool() {
            return Err("switch disabled".into());
        }
        Ok(el)
    };
    let control = desktop::wait_observed(name, enabled)?;
    let mut target = None;
    if keyboard {
        activate_control(hwnd, &control, true)?;
    } else {
        // Keep the switch away from the clipped bottom edge of the settings panel.
        let mut frame = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut frame)? };
        reveal_control(hwnd, &control, (frame.bottom - frame.top) / 3)?;
        // Moving away from the wheel origin can finish a pending scroll. Recheck
        // the hit point after that move before sending a single down/up pair.
        let position = desktop::wait_observed(name, || unsafe {
            let el = enabled()?;
            let bounds = el.CurrentBoundingRectangle().map_err(|e| e.to_string())?;
            if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
                target = None;
                return Err(format!("empty switch bounds: {bounds:?}"));
            }
            let point = client_center(hwnd, &el).map_err(|e| e.to_string())?;
            if target == Some((bounds, point)) {
                return Ok(point);
            }
            PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), point).map_err(|e| e.to_string())?;
            target = Some((bounds, point));
            Err(format!("waiting for switch after pointer move: {bounds:?}"))
        })?;
        unsafe {
            PostMessageW(Some(hwnd), WM_LBUTTONDOWN, WPARAM(1), position)?;
            PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), position)?;
        }
    }
    // Observe the current tree after the single input, even if UIA replaced the node.
    desktop::wait_observed(name, || unsafe {
        let el = current_toggle(hwnd, name)?;
        let actual = el
            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            .and_then(|pattern| pattern.CurrentToggleState())
            .map_err(|e| e.to_string())?;
        if actual == expected {
            return Ok(());
        }
        Err(format!(
            "actual {actual:?}, bounds {:?}, enabled {:?}",
            el.CurrentBoundingRectangle(),
            el.CurrentIsEnabled()
        ))
    })
    .map_err(|e| {
        format!(
            "{e}; expected {expected:?}, keyboard {keyboard}, click target {target:?}, nodes {:?}",
            names(hwnd)
        )
        .into()
    })
}

fn assert_login_switch(hwnd: HWND, expected: ToggleState) -> Result<(), Error> {
    let control = toggle_element(hwnd, "Launch at login")?;
    wait("effective login switch state", || unsafe {
        (control.CurrentIsEnabled().ok()?.as_bool()
            && control
                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .ok()?
                .CurrentToggleState()
                .ok()?
                == expected)
            .then_some(())
    })?;
    assert!(named(hwnd, "Open Windows startup settings").is_none());
    assert!(named(hwnd, "Repair startup item").is_none());
    assert!(named(hwnd, "Disabled in Windows.").is_none());
    assert!(named(hwnd, "Startup status unavailable").is_none());
    let launch = unsafe { toggle_element(hwnd, "Launch at login")?.CurrentBoundingRectangle()? };
    let silent = unsafe { toggle_element(hwnd, "Launch silently")?.CurrentBoundingRectangle()? };
    assert_eq!((launch.top, launch.bottom), (silent.top, silent.bottom));
    Ok(())
}

#[test]
#[ignore = "dedicated Windows session: system tray and login"]
fn resident_preferences() -> Result<(), Error> {
    patina_test_support::dedicated_session()?;
    exercise_resident_preferences(true)
}

#[test]
#[ignore = "isolated Win32 desktop and profile-specific login entry"]
fn settings_compensate_and_reopen() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    exercise_resident_preferences(false)
}

#[test]
#[ignore = "isolated Win32 desktop and profile-specific login entries"]
fn fresh_profile_registers_at_login_and_respects_opt_out() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    let parent = tempfile::tempdir()?;
    let profile = parent.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    let entry = TestLoginEntry::for_profile(&profile)?;
    let binary = env!("CARGO_BIN_EXE_patina");
    let start_and_check = |enabled| -> Result<(), Error> {
        let mut host = TestChild(
            Command::new(binary)
                .env("APPDATA", parent.path())
                .env("LOCALAPPDATA", parent.path())
                .env_remove("PATINA_PROFILE_PARENT")
                .env_remove("PATINA_GPUI_PROFILE_PARENT")
                .spawn()?,
        );
        let tray = wait("first-run registration settled", || {
            window(host.0.id(), w!("Patina Tray"))
        })?;
        let registered = entry.key.get_value::<String, _>(&entry.name);
        if enabled {
            assert!(registered?.eq_ignore_ascii_case(&format!(r#""{binary}" --autostart"#)));
        } else {
            assert_eq!(registered.unwrap_err().kind(), std::io::ErrorKind::NotFound);
        }
        command(tray, 2)?;
        assert!(wait("host exited", || host.0.try_wait().ok().flatten())?.success());
        Ok(())
    };
    start_and_check(cfg!(feature = "distribution"))?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let pool = patina_activity::open_database(&profile.join("patina.db")).await?;
            let prefs =
                patina_activity::Preferences::new(pool.clone(), patina_activity::Locale::EnUs);
            let original = prefs.preferences().await?;
            let mut disabled = original.clone();
            disabled.desktop.launch_at_login = false;
            prefs.save_preferences(original, disabled).await?;
            pool.close().await;
            Ok::<(), Error>(())
        })?;
    start_and_check(false)
}

#[test]
#[ignore = "isolated Win32 desktop and profile-specific login entries"]
fn equivalent_default_login_entries() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    for long_name in [true, false] {
        exercise_default_login(long_name)
            .map_err(|error| format!("long_name={long_name}: {error}"))?;
    }
    Ok(())
}

fn exercise_default_login(long_name: bool) -> Result<(), Error> {
    let _com = ComApartment::init()?;
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let root = tempfile::Builder::new().prefix("Patina login ").tempdir()?;
    let roaming = root.path().join("Roaming");
    let local = root.path().join("Local");
    let profile = roaming.join(patina::PROFILE_DIRECTORY);
    fs::create_dir_all(&profile)?;
    fs::create_dir(&local)?;
    let db = profile.join("patina.db");
    seed_profile(&db, false)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut conn =
                SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&db)).await?;
            sqlx::query("UPDATE settings SET value='1' WHERE key='launch_at_login'")
                .execute(&mut conn)
                .await?;
            conn.close().await
        })?;
    let primary = TestLoginEntry::for_profile(&profile)?;
    let secondary = TestLoginEntry::new(if long_name {
        format!(
            "{}.{}",
            patina::APP_ID,
            TestLoginEntry::profile_digest(&profile)?
        )
    } else {
        primary.name.replacen('.', "-", 1)
    })?;
    let binary = env!("CARGO_BIN_EXE_patina");
    let implicit = format!(r#""{binary}" --autostart"#);
    let explicit = format!(r#""{binary}" -a "{}""#, roaming.canonicalize()?.display());
    let (current, old) = if long_name {
        (&explicit, &implicit)
    } else {
        (&implicit, &explicit)
    };
    let mut bytes = [0; 12];
    if !long_name {
        bytes[0] = 2;
    }
    let approved = winreg::RegValue {
        vtype: winreg::enums::REG_BINARY,
        bytes: bytes.as_slice().into(),
    };
    for (entry, cmd) in [(&primary, current), (&secondary, old)] {
        entry.key.set_value(&entry.name, cmd)?;
        entry.approval.set_raw_value(&entry.name, &approved)?;
    }
    let launch = || {
        let mut cmd = Command::new(binary);
        cmd.env("APPDATA", &roaming)
            .env("LOCALAPPDATA", &local)
            .env_remove("PATINA_PROFILE_PARENT")
            .env_remove("PATINA_GPUI_PROFILE_PARENT");
        cmd
    };
    let mut start = launch();
    if !long_name {
        start.arg("--profile-parent").arg(&roaming);
    }
    let mut host = TestChild(start.arg("--main").spawn()?);
    let pid = host.0.id();
    let hwnd = wait("visible default profile window", || {
        let hwnd = children::find(pid, |p| window(p, w!("Patina")))?;
        unsafe { IsWindowVisible(hwnd) }.as_bool().then_some(hwnd)
    })?;
    unsafe { ShowWindowAsync(hwnd, SW_MAXIMIZE).ok()? };
    wait("maximized test window", || unsafe {
        IsZoomed(hwnd).as_bool().then_some(())
    })?;
    click(hwnd, "Settings")?;
    assert_login_switch(hwnd, ToggleState_On)?;
    assert_eq!(primary.approval.get_raw_value(&primary.name)?, approved);
    for key in [&secondary.key, &secondary.approval] {
        assert_eq!(
            key.get_raw_value(&secondary.name).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    }
    assert!(
        primary
            .key
            .get_value::<String, _>(&primary.name)?
            .eq_ignore_ascii_case(&implicit)
    );
    for state in [ToggleState_Off, ToggleState_On] {
        change(hwnd, "Launch at login", state, state == ToggleState_On)?;
        click(hwnd, "Save")?;
        wait("saved default login registration", || {
            match primary.key.get_value::<String, _>(&primary.name) {
                Ok(cmd) if state == ToggleState_On && cmd.eq_ignore_ascii_case(&implicit) => {
                    Some(())
                }
                Err(e) if state == ToggleState_Off && e.kind() == std::io::ErrorKind::NotFound => {
                    Some(())
                }
                _ => None,
            }
        })?;
        if state == ToggleState_Off {
            primary.approval.set_value(&primary.name, &"unknown")?;
        }
        click(hwnd, "History")?;
        wait("history opened", || button(hwnd, "Previous day"))?;
        click(hwnd, "Settings")?;
        assert_login_switch(hwnd, state)?;
        assert!(button(hwnd, "Retry").is_none());
        if state == ToggleState_Off {
            primary.approval.set_raw_value(&primary.name, &approved)?;
        }
    }
    let tray = wait("default profile tray", || window(pid, w!("Patina Tray")))?;
    command(tray, 2)?;
    assert!(wait("default host exited", || host.0.try_wait().ok().flatten())?.success());
    let stored = primary.key.get_value::<String, _>(&primary.name)?;
    let (exe, args) = stored
        .strip_prefix('"')
        .and_then(|c| c.split_once('"'))
        .ok_or("invalid login command")?;
    assert_eq!(
        Path::new(exe).canonicalize()?,
        Path::new(binary).canonicalize()?
    );
    let mut login = TestChild(launch().raw_arg(args.trim_start()).spawn()?);
    let pid = login.0.id();
    let tray = wait("default login host", || window(pid, w!("Patina Tray")))?;
    assert!(children::find(pid, |p| window(p, w!("Patina"))).is_none());
    assert!(
        launch()
            .arg("--profile-parent")
            .arg(&roaming)
            .arg("--main")
            .status()?
            .success()
    );
    wait("explicit default reopens the same host", || {
        children::find(pid, |p| window(p, w!("Patina")))
    })?;
    assert_eq!(primary.key.get_value::<String, _>(&primary.name)?, stored);
    assert!(secondary.key.get_raw_value(&secondary.name).is_err());
    command(tray, 2)?;
    assert!(wait("login host exited", || login.0.try_wait().ok().flatten())?.success());
    Ok(())
}

fn exercise_resident_preferences(check_shell_icon: bool) -> Result<(), Error> {
    let _com = ComApartment::init()?;
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let root = tempfile::Builder::new()
        .prefix("Patina login test ")
        .tempdir()?;
    let dir = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&dir)?;
    let db = dir.join("patina.db");
    seed_profile(&db, check_shell_icon)?;
    let launch = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_patina"));
        cmd.env("PATINA_PROFILE_PARENT", root.path());
        cmd
    };
    let mut host = TestChild(launch().spawn()?);
    let pid = host.0.id();
    let main = || children::find(pid, |p| window(p, w!("Patina")));
    let tray = wait("silent startup", || window(pid, w!("Patina Tray")))?;
    let icon = NOTIFYICONIDENTIFIER {
        cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: tray,
        uID: 1,
        ..Default::default()
    };
    if check_shell_icon {
        wait("registered shell icon", || unsafe {
            Shell_NotifyIconGetRect(&icon).ok()
        })?;
    }
    let entry = TestLoginEntry::for_profile(&dir)?;
    let alternate = TestLoginEntry::new(entry.name.replacen('.', "-", 1))?;
    assert!(main().is_none());
    assert!(launch().status()?.success());
    let hwnd = wait("relaunch opens original host", main)?;
    click(hwnd, "Settings")?;
    let login = toggle(hwnd, "Launch at login")?;
    unsafe {
        assert_eq!(login.CurrentToggleState()?, ToggleState_Off);
    }
    change(hwnd, "Launch at login", ToggleState_On, true)?;
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
    command(tray, 4)?;
    wait("tray restored the existing window", || unsafe {
        (!IsIconic(hwnd).as_bool()).then_some(())
    })?;
    assert_eq!(unsafe { login.CurrentToggleState()? }, ToggleState_On);
    click(hwnd, "Cancel")?;
    wait("cancelled login change", || unsafe {
        (login.CurrentToggleState().ok()? == ToggleState_Off).then_some(())
    })?;
    if check_shell_icon {
        change(hwnd, "Show tray icon", ToggleState_Off, false)?;
    }
    change(hwnd, "Launch silently", ToggleState_Off, true)?;
    change(hwnd, "Launch at login", ToggleState_On, true)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut conn = rt.block_on(SqliteConnection::connect_with(
        &SqliteConnectOptions::new().filename(&db),
    ))?;
    rt.block_on(
        sqlx::query(
            "CREATE TRIGGER reject_login BEFORE INSERT ON settings WHEN NEW.key='launch_at_login'
         BEGIN SELECT RAISE(ABORT,'test write failure'); END",
        )
        .execute(&mut conn),
    )?;
    click(hwnd, "Save")?;
    wait("failed save keeps draft", || named(hwnd, "Retry"))?;
    if check_shell_icon {
        assert!(unsafe { Shell_NotifyIconGetRect(&icon) }.is_ok());
    }
    assert_eq!(
        entry.key.get_raw_value(&entry.name).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    rt.block_on(sqlx::query("DROP TRIGGER reject_login").execute(&mut conn))?;
    click(hwnd, "Retry")?;
    wait("saved resident settings", || named(hwnd, "Saved"))?;
    let login_command: String = entry.key.get_value(&entry.name)?;
    assert!(
        login_command.contains(" -a ") && login_command.contains(root.path().to_str().unwrap())
    );
    if check_shell_icon {
        assert!(unsafe { Shell_NotifyIconGetRect(&icon) }.is_err());
    }
    unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))? };
    wait("closed to background", || main().is_none().then_some(()))?;
    assert!(host.0.try_wait()?.is_none());
    assert!(launch().status()?.success());
    let reopened = wait("reopened without tray icon", main)?;
    assert_eq!(
        unsafe { toggle(reopened, "Show tray icon")?.CurrentToggleState()? },
        ToggleState_Off
    );
    command(tray, 2)?;
    assert!(wait("tray exit", || host.0.try_wait().ok().flatten())?.success());

    let previous = TestLoginEntry::new(format!(
        "{}.{}",
        patina::APP_ID,
        TestLoginEntry::profile_digest(&dir)?
    ))?;
    let previous_command = login_command.replace(" -a \"", " --autostart --profile-parent \"");
    entry.key.delete_value(&entry.name)?;
    let mut cold = TestChild(launch().spawn()?);
    let cold_tray = wait("manual cold start repaired a missing item", || {
        (entry.key.get_value::<String, _>(&entry.name).ok()? == login_command)
            .then(|| window(cold.0.id(), w!("Patina Tray")))
            .flatten()
    })?;
    command(cold_tray, 2)?;
    assert!(wait("cold start exited", || cold.0.try_wait().ok().flatten())?.success());
    entry.key.delete_value(&entry.name)?;
    previous.key.set_value(&previous.name, &previous_command)?;
    let disabled = winreg::RegValue {
        vtype: winreg::enums::REG_BINARY,
        bytes: [3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0].as_slice().into(),
    };
    let mut registered = Command::new(env!("CARGO_BIN_EXE_patina"));
    let quoted = previous_command
        .strip_prefix('"')
        .ok_or("unquoted login executable")?;
    let (exe, args) = quoted.split_once('"').ok_or("missing login arguments")?;
    assert_eq!(
        Path::new(exe).canonicalize()?,
        Path::new(env!("CARGO_BIN_EXE_patina")).canonicalize()?
    );
    registered
        .raw_arg(args.trim_start())
        .env_remove("PATINA_PROFILE_PARENT");
    let mut from_login = TestChild(registered.spawn()?);
    let login_pid = from_login.0.id();
    let login_tray = wait("host started from the previous login entry", || {
        window(login_pid, w!("Patina Tray"))
    })?;
    assert_eq!(
        previous.key.get_value::<String, _>(&previous.name)?,
        previous_command
    );
    assert_eq!(
        entry.key.get_raw_value(&entry.name).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    let login_window = wait("login settings window", || {
        children::find(login_pid, |p| window(p, w!("Patina")))
    })?;
    wait("login settings loaded", || {
        named(login_window, "Launch at login")
    })?;
    assert!(button(login_window, "Repair startup item").is_none());
    change(login_window, "Launch at login", ToggleState_Off, true)?;
    click(login_window, "Save")?;
    wait("disabled the previous login entry", || {
        named(login_window, "Saved")
    })?;
    for item in [&entry, &previous] {
        assert_eq!(
            item.key.get_raw_value(&item.name).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    }
    change(login_window, "Launch at login", ToggleState_On, true)?;
    click(login_window, "Save")?;
    wait("explicit enable registers the current item", || {
        (entry.key.get_value::<String, _>(&entry.name).ok()? == login_command).then_some(())
    })?;
    command(login_tray, 2)?;
    assert!(
        wait("login host exited", || from_login
            .0
            .try_wait()
            .ok()
            .flatten())?
        .success()
    );
    entry.key.delete_value(&entry.name)?;
    previous.key.set_value(&previous.name, &previous_command)?;
    previous.approval.set_raw_value(&previous.name, &disabled)?;
    let mut next = TestChild(launch().spawn()?);
    let next_pid = next.0.id();
    let hwnd = wait("foreground startup", || {
        children::find(next_pid, |p| window(p, w!("Patina")))
    })?;
    assert_eq!(
        entry.key.get_value::<String, _>(&entry.name)?,
        login_command
    );
    assert_eq!(
        previous
            .key
            .get_raw_value(&previous.name)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    assert_eq!(
        unsafe { toggle(hwnd, "Launch silently")?.CurrentToggleState()? },
        ToggleState_Off
    );
    assert_login_switch(hwnd, ToggleState_Off)?;
    assert_eq!(
        entry.approval.get_raw_value(&entry.name)?.bytes,
        disabled.bytes
    );
    let refresh = || -> Result<(), Error> {
        click(hwnd, "History")?;
        wait("history page opened before returning to settings", || {
            button(hwnd, "Previous day")
        })?;
        click(hwnd, "Settings")
    };
    unsafe {
        PostMessageW(
            Some(hwnd),
            WM_ACTIVATE,
            WPARAM(WA_INACTIVE as usize),
            LPARAM(0),
        )?;
    }
    entry.approval.delete_value(&entry.name)?;
    unsafe {
        PostMessageW(
            Some(hwnd),
            WM_ACTIVATE,
            WPARAM(WA_ACTIVE as usize),
            LPARAM(0),
        )?;
    }
    assert_login_switch(hwnd, ToggleState_On)?;
    entry.key.delete_value(&entry.name)?;
    assert!(launch().status()?.success());
    wait("manual reopen restores the missing command", || {
        (entry.key.get_value::<String, _>(&entry.name).ok()? == login_command).then_some(())
    })?;
    entry.key.set_value(&entry.name, &previous_command)?;
    assert!(launch().status()?.success());
    wait("manual reopen normalizes the owned command", || {
        (entry.key.get_value::<String, _>(&entry.name).ok()? == login_command).then_some(())
    })?;
    entry.key.set_value(&entry.name, &"different.exe")?;
    assert!(launch().status()?.success());
    wait(
        "manual reopen registers without overwriting the other program",
        || {
            (alternate.key.get_value::<String, _>(&alternate.name).ok()? == login_command)
                .then_some(())
        },
    )?;
    refresh()?;
    assert_login_switch(hwnd, ToggleState_On)?;
    assert_eq!(
        entry.key.get_value::<String, _>(&entry.name)?,
        "different.exe"
    );
    entry.key.set_value(&entry.name, &login_command)?;
    assert!(launch().status()?.success());
    wait("duplicate owned registration was merged", || {
        alternate
            .key
            .get_raw_value(&alternate.name)
            .err()
            .filter(|e| e.kind() == std::io::ErrorKind::NotFound)
    })?;
    entry.approval.set_value(&entry.name, &"unknown")?;
    refresh()?;
    assert_login_switch(hwnd, ToggleState_Off)?;
    entry.approval.delete_value(&entry.name)?;
    refresh()?;
    assert_login_switch(hwnd, ToggleState_On)?;
    change(hwnd, "Hide on close", ToggleState_Off, true)?;
    change(hwnd, "Launch at login", ToggleState_Off, true)?;
    click(hwnd, "Save")?;
    wait("saved close behavior", || named(hwnd, "Saved"))?;
    assert_eq!(
        entry.key.get_raw_value(&entry.name).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    press(hwnd, "Close window")?;
    assert!(wait("close exits recorder", || next.0.try_wait().ok().flatten())?.success());
    entry.key.set_value(&entry.name, &login_command)?;
    let mut stale = TestChild(registered.spawn()?);
    assert!(
        wait("queued launch honors the saved opt-out", || stale
            .0
            .try_wait()
            .ok()
            .flatten())?
        .success()
    );
    assert_eq!(
        entry.key.get_value::<String, _>(&entry.name)?,
        login_command
    );
    Ok(())
}

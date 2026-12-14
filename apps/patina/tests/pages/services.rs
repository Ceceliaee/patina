use super::*;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::Duration,
};

fn post(port: u16, token: &str) -> Option<(u16, Value)> {
    let mut client = TcpStream::connect(("127.0.0.1", port)).ok()?;
    client.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let body = r#"{"protocolVersion":1,"browserKind":"chrome","browserClientId":"fixture-chrome","extensionVersion":"0.2.0","url":"https://example.test/","incognito":false}"#;
    write!(client, "POST /web-activity HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",body.len()).ok()?;
    let mut response = String::new();
    client.read_to_string(&mut response).ok()?;
    let (head, json) = response.split_once("\r\n\r\n")?;
    Some((
        head.split_whitespace().nth(1)?.parse().ok()?,
        serde_json::from_str(json).ok()?,
    ))
}

fn edit(hwnd: HWND, name: &str, value: &str) -> Result<(), Error> {
    let field = wait(name, || {
        controls(hwnd).ok()?.into_iter().find_map(|el| unsafe {
            if el.CurrentName().ok()? != name {
                return None;
            }
            el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()
        })
    })?;
    unsafe {
        field.SetValue(&value.into())?;
    }
    Ok(())
}

#[test]
#[ignore = "isolated Win32 desktop"]
fn settings_services() -> Result<(), Error> {
    let Some((_com, root)) = page_workspace()? else {
        return Ok(());
    };
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    let db = profile.join("patina.db");
    seed(&db)?;
    let remote = TcpListener::bind(("127.0.0.1", 0))?;
    let address = remote.local_addr()?;
    remote.set_nonblocking(true)?;
    let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
    let exe = r"C:\fixture\chrome.exe";
    fs::write(
        root.path().join("native-probe-fixture.json"),
        serde_json::to_vec(&json!({
            "foreground": {"hwnd":"0x42","root_owner_hwnd":"0x42","process_id":42,"window_class":"Fixture","title":"Fixture","exe_name":"chrome.exe","process_path":exe,"is_afk":false,"idle_time_ms":0},
            "names": {(exe):"Browser fixture"}
        }))?,
    )?;
    let launch = || {
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .arg("--today")
            .env("PATINA_PROFILE_PARENT", root.path())
            .env("PATINA_E2E_DATA_ROOT", root.path())
            .env("PATINA_E2E", "1")
            .env("PATINA_E2E_NATIVE_FIXTURE", "1")
            .spawn()
            .map(TestChild)
    };
    let mut app = launch()?;
    let pid = app.0.id();
    let main = || children::find(pid, |p| window(p, w!("Patina")));
    let hwnd = wait("main window", main)?;
    click(hwnd, "Settings")?;
    let switch = |hwnd, name: &str| -> Result<(), Error> {
        let control = wait(name, || {
            controls(hwnd).ok()?.into_iter().find(|el| unsafe {
                el.CurrentName().is_ok_and(|n| n == name)
                    && el
                        .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                        .is_ok()
            })
        })?;
        activate_control(hwnd, &control, true)
    };
    let cli = "Command line interface";
    let cli_status = || -> Result<i32, Error> {
        let out =
            Command::new(Path::new(env!("CARGO_BIN_EXE_patina")).with_file_name("patina-cli.exe"))
                .arg("--profile-parent")
                .arg(root.path())
                .args(["tracking", "status", "--json"])
                .output()?;
        Ok(out.status.code().ok_or("missing CLI exit status")?)
    };
    assert_eq!(cli_status()?, 3);
    assert!(button(hwnd, "Copy for assistant").is_none());
    let bounds = |id: &str| {
        controls(hwnd).ok()?.into_iter().find_map(|el| unsafe {
            (el.CurrentAutomationId().ok()? == id)
                .then(|| el.CurrentBoundingRectangle().ok())
                .flatten()
        })
    };
    let locale = patina_i18n::Locale::EnUs;
    let title = patina_i18n::messages::settings_cli_guide_title(locale);
    let cli_guide = || {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentControlType().ok() == Some(UIA_WindowControlTypeId)
                && el.CurrentName().is_ok_and(|n| n == title.as_str())
        })
    };
    press(hwnd, "Command line interface Guide")?;
    wait("CLI guide dialog", cli_guide)?;
    let assistant = wait("assistant prompt in guide", || {
        button(hwnd, "Copy for assistant")
    })?;
    assert!(button(hwnd, "View skill").is_none());
    let action = unsafe { assistant.CurrentBoundingRectangle()? };
    let first = wait("enable CLI", || bounds("cli-guide-step-0"))?;
    let second = wait("install skill", || bounds("cli-guide-step-1"))?;
    let third = wait("chat examples", || bounds("cli-guide-step-2"))?;
    assert!(first.bottom <= second.top && second.bottom <= third.top);
    assert!(second.top <= action.top && action.bottom <= second.bottom);
    let mut next_top = third.top;
    for name in [
        patina_i18n::messages::settings_cli_copy_classification(locale),
        patina_i18n::messages::settings_cli_copy_weekly(locale),
    ] {
        let copy = wait(&name, || button(hwnd, &name))?;
        let rect = unsafe { copy.CurrentBoundingRectangle()? };
        assert!(rect.top >= next_top && rect.bottom <= third.bottom);
        next_top = rect.bottom;
    }
    key(hwnd, 0x1b)?;
    wait("CLI guide dismissed", || {
        cli_guide().is_none().then_some(())
    })?;
    key(hwnd, 0x0d)?;
    wait("CLI guide trigger regained focus", cli_guide)?;
    press(hwnd, "Close")?;
    wait("CLI guide closed", || cli_guide().is_none().then_some(()))?;
    switch(hwnd, cli)?;
    for name in ["View skill", "Copy for assistant"] {
        wait(name, || button(hwnd, name))?;
    }
    assert!(button(hwnd, "Copy install command").is_none());
    assert!(button(hwnd, "Copy update command").is_none());
    switch(hwnd, "Web sync")?;
    let guide = || {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentControlType().ok() == Some(UIA_WindowControlTypeId)
                && el.CurrentName().is_ok_and(|n| n == "Web Sync Guide")
        })
    };
    press(hwnd, "Guide")?;
    wait("web sync guide dialog", guide)?;
    for name in [
        "Chrome Web Store",
        "Firefox Add-ons",
        "Microsoft Edge Add-ons",
        "Copy port",
        "Copy Token",
        "Open releases",
    ] {
        wait(name, || button(hwnd, name))?;
    }
    let close = wait("guide close", || button(hwnd, "Close"))?;
    let close_bounds = unsafe { close.CurrentBoundingRectangle()? };
    let copy_bounds = unsafe {
        button(hwnd, "Copy Token")
            .ok_or("missing guide copy action")?
            .CurrentBoundingRectangle()?
    };
    assert!(copy_bounds.top > close_bounds.top);
    let mut previous_bottom = close_bounds.bottom;
    for (index, title) in [
        "Prepare connection details",
        "Install the browser extension",
        "Configure the extension",
        "Sync the current page",
    ]
    .into_iter()
    .enumerate()
    {
        wait(title, || named(hwnd, title))?;
        let card = wait("guide step card", || {
            bounds(&format!("web-sync-guide-step-{index}"))
        })?;
        assert!(
            card.top >= previous_bottom,
            "guide cards must stack without overlap"
        );
        assert!(card.bottom > card.top);
        previous_bottom = card.bottom;
        let actions: &[&str] = match index {
            0 => &["Copy port", "Copy Token"],
            1 => &[
                "Chrome Web Store",
                "Firefox Add-ons",
                "Microsoft Edge Add-ons",
                "Open releases",
            ],
            _ => &[],
        };
        for name in actions {
            let action = unsafe { button(hwnd, name).unwrap().CurrentBoundingRectangle()? };
            assert!(
                action.top >= card.top && action.bottom <= card.bottom,
                "{name} outside its step"
            );
        }
    }
    let surface = wait("guide surface", || bounds("web-sync-guide-surface"))?;
    let mut frame = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut frame)?;
    }
    assert!(surface.top > frame.top && surface.bottom < frame.bottom);
    let body = wait("guide scroll body", || bounds("web-sync-guide-body"))?;
    assert!(body.bottom <= surface.bottom && body.top > close_bounds.bottom);
    press(hwnd, "Copy port")?;
    wait("copy result toast", || named(hwnd, "Copied"))?;
    assert!(
        button(hwnd, "Copy port").is_some(),
        "copy keeps its action label"
    );
    assert!(guide().is_some(), "copy must leave the guide open");
    key(hwnd, 0x1b)?;
    wait("guide closed with Escape", || {
        guide().is_none().then_some(())
    })?;
    key(hwnd, 0x0d)?;
    wait("guide trigger regained focus", guide)?;
    press(hwnd, "Close")?;
    wait("guide closed with button", || {
        guide().is_none().then_some(())
    })?;
    key(hwnd, 0x0d)?;
    wait("guide trigger regained focus after close button", guide)?;
    key(hwnd, 0x1b)?;
    wait("guide dismissed", || guide().is_none().then_some(()))?;
    let port_control = || {
        controls(hwnd)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|el| unsafe {
                el.CurrentControlType().ok() == Some(UIA_EditControlTypeId)
                    && el.CurrentName().is_ok_and(|name| name == "Port")
            })
            .ok_or_else(|| "missing port input".to_string())
    };
    edit(hwnd, "Port", "")?;
    wait("empty port validation", || {
        named(hwnd, "Enter a port between 1024 and 65535.")
    })?;
    let port_input = desktop::wait_observed("port input", port_control)?;
    activate_control(hwnd, &port_input, true)?;
    // Keep both the input and the adjacent blur target clear of the fixed header.
    let inset = (frame.bottom - frame.top) / 3;
    reveal_control_with_insets(hwnd, &port_input, inset, inset)?;
    click_settled_control(hwnd, "beside port", port_control, |r| {
        -((r.right - r.left) / 2 + 24)
    })?;
    unsafe {
        PostMessageW(Some(hwnd), WM_PAINT, WPARAM(0), LPARAM(0))?;
        PostMessageW(Some(hwnd), WM_CHAR, WPARAM('9' as usize), LPARAM(1))?;
    }
    click_settled_control(hwnd, "port input", port_control, |_| 0)?;
    unsafe {
        PostMessageW(Some(hwnd), WM_PAINT, WPARAM(0), LPARAM(0))?;
        PostMessageW(Some(hwnd), WM_CHAR, WPARAM('1' as usize), LPARAM(1))?;
    }
    desktop::wait_observed(
        "outside click blurs service input; pointer restores editing",
        || unsafe {
            let input = port_control()?;
            let value = input
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|pattern| pattern.CurrentValue())
                .map_err(|e| e.to_string())?;
            if value == "1" {
                return Ok(());
            }
            Err(format!(
                "port value {value:?}; bounds {:?}",
                input.CurrentBoundingRectangle()
            ))
        },
    )?;
    click(hwnd, "Show token")?;
    wait("token reveal action changed", || named(hwnd, "Hide token"))?;
    let token_input = wait("revealed token input", || {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentControlType().ok() == Some(UIA_EditControlTypeId)
                && el.CurrentName().is_ok_and(|name| name == "Token")
        })
    })?;
    let token_value: IUIAutomationValuePattern =
        unsafe { token_input.GetCurrentPatternAs(UIA_ValuePatternId)? };
    let original_token = unsafe { token_value.CurrentValue()? };
    activate_control(hwnd, &token_input, true)?;
    key(hwnd, 0x23)?; // End: long plaintext scrolls to the caret before masking.
    click(hwnd, "Hide token")?;
    wait("token masking restored", || named(hwnd, "Show token"))?;
    click(hwnd, "Show token")?;
    wait("reveal after moving caret preserves token", || unsafe {
        (token_value.CurrentValue().ok()? == original_token).then_some(())
    })?;
    click(hwnd, "Hide token")?;
    edit(hwnd, "Port", "0")?;
    wait("invalid port message", || {
        named(hwnd, "Enter a port between 1024 and 65535.")
    })
    .map_err(|e| format!("{e}; controls {:?}", names(hwnd)))?;
    edit(hwnd, "Port", &port.to_string())?;
    click(hwnd, "Cancel")?;
    wait("cancel hides port", || {
        named(hwnd, "Port").is_none().then_some(())
    })?;
    assert!(!profile.join("cli.enabled").exists());
    assert!(button(hwnd, "View skill").is_none());
    assert!(button(hwnd, "Copy for assistant").is_none());
    switch(hwnd, cli)?;
    switch(hwnd, "Web sync")?;
    edit(hwnd, "Port", &port.to_string())?;
    switch(hwnd, "Remote push")?;
    edit(hwnd, "Endpoint URL", &format!("ws://{address}/ws"))?;
    click(hwnd, "Save").map_err(|e| format!("save configured services: {e}"))?;
    wait("saved services", || named(hwnd, "Saved"))?;
    assert!(profile.join("cli.enabled").is_file());
    assert_eq!(cli_status()?, 0);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut conn = rt.block_on(SqliteConnection::connect_with(
        &SqliteConnectOptions::new().filename(&db),
    ))?;
    let setting = |key: &str, c: &mut SqliteConnection| -> Result<String, Error> {
        Ok(rt.block_on(
            sqlx::query_scalar("SELECT value FROM settings WHERE key=?")
                .bind(key)
                .fetch_one(c),
        )?)
    };
    let token = setting("web_activity_token", &mut conn)?;
    assert_eq!(token.len(), 48);
    assert!(token != setting("remote_status_bridge_token", &mut conn)?);
    let (status, _) = wait("local web service", || post(port, "incorrect"))?;
    assert_eq!(status, 401);
    let (status, response) = post(port, &token).ok_or("web service unavailable")?;
    assert_eq!(status, 200);
    assert_eq!(response["ok"], true);
    assert_eq!(response["changed"], false); // Paused recording is ineligible.

    let (peer, _) = wait("worker connection", || remote.accept().ok())?;
    peer.set_nonblocking(false)?;
    peer.set_read_timeout(Some(Duration::from_secs(12)))?;
    let mut ws = tungstenite::accept(peer)?;
    let auth: Value = serde_json::from_str(ws.read()?.to_text()?)?;
    assert_eq!(auth["type"], "auth");
    assert!(auth["token"].as_str() == Some(&setting("remote_status_bridge_token", &mut conn)?));
    ws.send(tungstenite::Message::text(
        json!({"type":"auth-ok"}).to_string(),
    ))?;
    let snapshot: Value = serde_json::from_str(ws.read()?.to_text()?)?;
    assert_eq!(snapshot["type"], "snapshot");
    assert_eq!(
        snapshot["machineId"],
        setting("remote_status_bridge_machine_id", &mut conn)?
    );
    unsafe {
        PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    }
    wait("renderer closed", || main().is_none().then_some(()))?;
    assert_eq!(cli_status()?, 0);
    assert_eq!(
        post(port, &token).ok_or("web sync stopped on close")?.0,
        200
    );
    ws.send(tungstenite::Message::text(r#"{"type":"ping"}"#))?;
    let pong: Value = serde_json::from_str(ws.read()?.to_text()?)?;
    assert_eq!(pong["type"], "pong");
    let tray = window(pid, w!("Patina Tray")).ok_or("missing tray")?;
    command(tray, 3)?;
    desktop::wait_observed("eligible browser observation", || {
        let (status, r) =
            post(port, &token).ok_or_else(|| "web service unavailable".to_string())?;
        if status == 200 && r["changed"] == true {
            return Ok(());
        }
        Err(format!(
            "HTTP {status}, changed={}, reason={}",
            r["changed"], r["reason"]
        ))
    })?;
    let rows: i64 = rt.block_on(sqlx::query_scalar("SELECT count(*) FROM web_activity_segments WHERE url='https://example.test/' AND browser_exe_name='chrome.exe'").fetch_one(&mut conn))?;
    assert!(rows > 0);
    let machine = setting("remote_status_bridge_machine_id", &mut conn)?;
    command(tray, 2)?;
    assert!(wait("first host exit", || app.0.try_wait().ok().flatten())?.success());
    let mut app = launch()?;
    let pid = app.0.id();
    let tray = wait("new host", || window(pid, w!("Patina Tray")))?;
    let reopened = wait("reopened", || {
        children::find(pid, |p| window(p, w!("Patina")))
    })?;
    assert_eq!(wait("restored web listener", || post(port, &token))?.0, 200);
    assert_eq!(
        machine,
        setting("remote_status_bridge_machine_id", &mut conn)?
    );
    click(reopened, "Settings")?;
    assert_eq!(cli_status()?, 0);
    switch(reopened, cli)?;
    switch(reopened, "Remote push")?;
    click(reopened, "Save").map_err(|e| format!("save remote disable: {e}"))?;
    wait("saved remote disable", || named(reopened, "Saved"))?;
    assert_eq!(cli_status()?, 3);
    press(reopened, "Generate token")?;
    wait("generated token is revealed", || {
        button(reopened, "Hide token")
    })?;
    click(reopened, "Save").map_err(|e| format!("save rotated token: {e}"))?;
    wait("rotated token rejected", || {
        (post(port, &token)?.0 == 401).then_some(())
    })?;
    let rotated = setting("web_activity_token", &mut conn)?;
    assert!(rotated != token);
    assert_eq!(
        post(port, &rotated).ok_or("rotated token unavailable")?.0,
        200
    );
    switch(reopened, "Web sync")?;
    click(reopened, "Save").map_err(|e| format!("save web disable: {e}"))?;
    wait("web listener closed", || {
        TcpStream::connect(("127.0.0.1", port))
            .is_err()
            .then_some(())
    })?;
    command(tray, 2)?;
    assert!(wait("exit", || app.0.try_wait().ok().flatten())?.success());
    Ok(())
}

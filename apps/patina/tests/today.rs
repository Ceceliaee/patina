#[path = "../../../crates/test-support/children.rs"]
mod children;
#[path = "../../../crates/test-support/windows.rs"]
mod desktop;
#[path = "today/handles.rs"]
mod handles;
#[path = "today/mini.rs"]
mod mini;
#[path = "today/presentation.rs"]
mod presentation;
fn hash(path: &Path) -> Result<String, Error> {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}

mod support;
use support::*;

use chrono::Utc;
use desktop::{ComApartment, Error, TestChild, controls, wait, window};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::{fs, path::Path, process::Command};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        UI::{Accessibility::*, HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};

fn hourly_keyboard(hwnd: HWND, toggle: &IUIAutomationElement, grouped: bool) -> Result<(), Error> {
    let tooltip_element = || {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentControlType().ok() == Some(UIA_ToolTipControlTypeId)
                && el
                    .CurrentAutomationId()
                    .is_ok_and(|id| id == "hour-tooltip")
        })
    };
    let tooltip = || unsafe { tooltip_element()?.CurrentName().ok().map(|s| s.to_string()) };
    let first_hour = wait("first hour", || {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentName()
                .is_ok_and(|s| s.to_string().starts_with("00:00 ･ Active 60m"))
                && el.CurrentControlType().ok() != Some(UIA_ToolTipControlTypeId)
        })
    })?;
    let move_to = |element| -> Result<(), Error> {
        let position = client_center(hwnd, element)?;
        unsafe {
            PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), position)?;
        }
        Ok(())
    };
    move_to(toggle)?;
    move_to(&first_hour)?;
    wait("pointer opens the hour tooltip", || {
        tooltip().filter(|s| s.starts_with("00:00 ･ Active 60m"))
    })?;
    let detail =
        unsafe { wait("hour tooltip bounds", &tooltip_element)?.CurrentBoundingRectangle()? };
    let column = unsafe { first_hour.CurrentBoundingRectangle()? };
    assert!(detail.left >= column.right && detail.bottom <= column.bottom);
    let toggle_rect = unsafe { toggle.CurrentBoundingRectangle()? };
    let scale = f64::from(toggle_rect.bottom - toggle_rect.top) / 28.;
    assert!(
        (f64::from(detail.right - detail.left) - 144. * scale).abs() <= 1.,
        "tooltip width: {detail:?}"
    );
    move_to(toggle)?;
    wait("pointer leaves the hour", || {
        tooltip().is_none().then_some(())
    })?;
    unsafe {
        first_hour.SetFocus()?;
    }
    wait("focus opens the first active hour tooltip", || {
        tooltip().filter(|s| s.starts_with("00:00 ･ Active 60m"))
    })?;
    unsafe {
        toggle.SetFocus()?;
    }
    wait("focus leaves the column", || {
        tooltip().is_none().then_some(())
    })?;
    key(hwnd, 9)?;
    let first = wait("Tab enters the first active hour", || {
        tooltip().filter(|s| s.starts_with("00:00 ･ Active 60m"))
    })?;
    if grouped {
        assert!(
            first.contains("Dev 45m") && first.contains("Office 15m"),
            "{first}"
        );
    } else {
        assert_eq!(first, "00:00 ･ Active 60m");
    }
    key(hwnd, 27)?;
    wait("Escape dismisses the tooltip", || {
        tooltip().is_none().then_some(())
    })?;
    key(hwnd, 9)?;
    let next = wait("Tab continues to the next active hour", || {
        tooltip().filter(|s| s.starts_with("01:00 ･ Active 10m"))
    })?;
    if grouped {
        assert!(
            next.contains("Anonymous 5m") && next.contains("Office 5m"),
            "{next}"
        );
    }
    key(hwnd, 9)?;
    wait("Tab skips empty hours and leaves the chart", || {
        tooltip().is_none().then_some(())
    })?;
    let empty = named(hwnd, "02:00 ･ Active 0s").ok_or("missing empty hour")?;
    assert!(!unsafe { empty.CurrentIsKeyboardFocusable()? }.as_bool());
    Ok(())
}

fn context_menu(hwnd: HWND, trigger: &IUIAutomationElement) -> Result<(), Error> {
    let at = client_center(hwnd, trigger)?;
    unsafe {
        PostMessageW(Some(hwnd), WM_RBUTTONDOWN, WPARAM(2), at)?;
        PostMessageW(Some(hwnd), WM_RBUTTONUP, WPARAM(0), at)?;
    }
    Ok(())
}

fn app_actions(hwnd: HWND, db: &Path) -> Result<(), Error> {
    let trigger = named(hwnd, "View details for Studio").ok_or("app trigger")?;
    unsafe {
        trigger.SetFocus()?;
    }
    key(hwnd, 13)?;
    wait("app detail dialog named for Studio", || {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentControlType().ok() == Some(UIA_WindowControlTypeId)
                && el.CurrentName().is_ok_and(|name| name == "Studio")
        })
    })?;
    wait("detail activity records", || {
        named(hwnd, "Activity records")
    })?;
    let axis = wait("full-day detail range", || named(hwnd, "00:00 – 24:00"))?;
    assert_eq!(
        unsafe { axis.CurrentControlType()? },
        UIA_GroupControlTypeId
    );
    let bounds = |label: &str| -> Result<RECT, Error> {
        let item = wait(label, || named(hwnd, label))?;
        Ok(unsafe { item.CurrentBoundingRectangle()? })
    };
    let minus = bounds("Decrease by one hour")?;
    let plus = bounds("Increase by one hour")?;
    let previous = bounds("Previous day")?;
    let date = bounds(&chrono::Local::now().date_naive().to_string())?;
    let next = bounds("Next day")?;
    let axis_bounds = unsafe { axis.CurrentBoundingRectangle()? };
    let scale = f64::from(unsafe { GetDpiForWindow(hwnd) }) / 96.;
    for button in [previous, date, next] {
        assert!((f64::from(button.bottom - button.top) / scale - 28.).abs() <= 1.);
        assert!((button.top + button.bottom - minus.top - minus.bottom).abs() <= 2);
    }
    assert!((f64::from(plus.right - minus.left) / scale - 240.).abs() <= 1.);
    assert!(
        (minus.left - axis_bounds.left).abs() <= 1,
        "zoom aligns with the start of the timeline"
    );
    assert!(
        (next.right - axis_bounds.right).abs() <= 1,
        "date navigation aligns with the end of the timeline"
    );
    assert!(plus.right <= previous.left);
    key(hwnd, 27)?;
    wait("app detail dismissed", || {
        named(hwnd, "Close").is_none().then_some(())
    })?;
    let layout = || -> Result<Vec<(String, [i32; 4])>, Error> {
        let mut geometry = Vec::new();
        for element in controls(hwnd)? {
            let name = unsafe { element.CurrentName()? }.to_string();
            if name.contains(" ･ Active ")
                && unsafe { element.CurrentControlType()? } != UIA_ToolTipControlTypeId
            {
                let r = unsafe { element.CurrentBoundingRectangle()? };
                geometry.push((name, [r.left, r.top, r.right, r.bottom]));
            }
        }
        assert_eq!(geometry.len(), 24, "missing chart columns");
        Ok(geometry)
    };
    let before_menu = layout()?;
    context_menu(hwnd, &trigger)?;
    let rename = wait("context menu", || named(hwnd, "Change name"))?;
    assert_eq!(
        layout()?,
        before_menu,
        "opening the menu must not resize the page"
    );
    assert_eq!(
        unsafe { rename.CurrentControlType()? },
        UIA_MenuItemControlTypeId
    );
    assert!(
        named(hwnd, "Close").is_none(),
        "right click must not open a dialog"
    );
    assert!(
        named(hwnd, "Available categories").is_none(),
        "categories start collapsed"
    );
    let anchor = unsafe { trigger.CurrentBoundingRectangle()? };
    let menu = unsafe { rename.CurrentBoundingRectangle()? };
    assert!(
        (menu.left - anchor.right).abs() < 80 && (menu.top - anchor.bottom).abs() < 80,
        "context menu must open beside its trigger"
    );
    key(hwnd, 40)?;
    key(hwnd, 39)?;
    wait("keyboard opens categories", || {
        named(hwnd, "Available categories")
    })?;
    assert_eq!(
        layout()?,
        before_menu,
        "the submenu must not resize the page"
    );
    key(hwnd, 27)?;
    wait("Escape closes only the submenu", || {
        (named(hwnd, "Available categories").is_none() && named(hwnd, "Change name").is_some())
            .then_some(())
    })?;
    key(hwnd, 27)?;
    wait("Escape dismisses the menu", || {
        named(hwnd, "Change name").is_none().then_some(())
    })?;
    assert_eq!(
        layout()?,
        before_menu,
        "closing the menu must preserve page geometry"
    );
    key(hwnd, 0x5d)?;
    let category = wait("keyboard context menu after focus return", || {
        named(hwnd, "Change category")
    })?;
    // A submenu owns expanded state, so UIA exposes ExpandCollapse rather than Invoke.
    let disclosure: IUIAutomationExpandCollapsePattern =
        unsafe { category.GetCurrentPatternAs(UIA_ExpandCollapsePatternId) }
            .map_err(|e| format!("Change category must expose ExpandCollapse: {e}"))?;
    unsafe {
        assert_eq!(
            disclosure.CurrentExpandCollapseState()?,
            ExpandCollapseState_Collapsed
        );
        disclosure.Expand()?;
    }
    wait("accessibility expands categories", || {
        named(hwnd, "Available categories")
    })?;
    unsafe {
        assert_eq!(
            disclosure.CurrentExpandCollapseState()?,
            ExpandCollapseState_Expanded
        );
        disclosure.Collapse()?;
    }
    wait("accessibility collapses categories", || {
        named(hwnd, "Available categories").is_none().then_some(())
    })?;
    assert_eq!(
        unsafe { disclosure.CurrentExpandCollapseState()? },
        ExpandCollapseState_Collapsed
    );
    let at = client_center(hwnd, &category)?;
    unsafe {
        PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), at)?;
    }
    let office = wait("classification options", || {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentName().is_ok_and(|s| s == "Office")
                && el.CurrentControlType().ok() == Some(UIA_RadioButtonControlTypeId)
        })
    })?;
    let submenu = named(hwnd, "Available categories").ok_or("category submenu")?;
    let bounds = unsafe { submenu.CurrentBoundingRectangle()? };
    let mut window_bounds = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut window_bounds)?;
    }
    assert!(
        bounds.left >= window_bounds.left
            && bounds.right <= window_bounds.right
            && bounds.top >= window_bounds.top
            && bounds.bottom <= window_bounds.bottom
    );
    let at = client_center(hwnd, &office)?;
    unsafe {
        PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), at)?;
        PostMessageW(Some(hwnd), WM_LBUTTONDOWN, WPARAM(1), at)?;
        PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), at)?;
    }
    wait("saved category in hourly chart", || {
        names(hwnd)
            .iter()
            .any(|s| s.contains("Office 60m"))
            .then_some(())
    })?;
    let open_rename = || -> Result<IUIAutomationValuePattern, Error> {
        context_menu(hwnd, &trigger)?;
        let rename = wait("rename action", || named(hwnd, "Change name"))?;
        let rename: IUIAutomationInvokePattern =
            unsafe { rename.GetCurrentPatternAs(UIA_InvokePatternId)? };
        unsafe {
            rename.Invoke()?;
        }
        let field = wait("name editor", || {
            controls(hwnd)
                .ok()?
                .into_iter()
                .find(|el| unsafe { el.CurrentControlType().ok() == Some(UIA_EditControlTypeId) })
        })?;
        Ok(unsafe { field.GetCurrentPatternAs(UIA_ValuePatternId)? })
    };
    let input = open_rename()?;
    let dialog_bounds = || -> Result<RECT, Error> {
        let element = wait("rename surface", || {
            controls(hwnd).ok()?.into_iter().find(|el| unsafe {
                el.CurrentAutomationId()
                    .is_ok_and(|id| id == "quick-rename-dialog")
            })
        })?;
        Ok(unsafe { element.CurrentBoundingRectangle()? })
    };
    let original_dialog = dialog_bounds()?;
    let scale = unsafe { GetDpiForWindow(hwnd) } as f64 / 96.;
    assert!(
        ((original_dialog.right - original_dialog.left) as f64 / scale - 280.).abs() <= 1.,
        "a short name uses the minimum dialog width"
    );
    let save = named(hwnd, "Save").ok_or("save button")?;
    let cancel = named(hwnd, "Cancel").ok_or("cancel button")?;
    let save_rect = unsafe { save.CurrentBoundingRectangle()? };
    let cancel_rect = unsafe { cancel.CurrentBoundingRectangle()? };
    assert_eq!(save_rect.top, cancel_rect.top, "dialog actions share a row");
    assert_eq!(
        save_rect.bottom, cancel_rect.bottom,
        "dialog actions share a height"
    );
    assert!(cancel_rect.right < save_rect.left, "save follows cancel");
    assert!(
        controls(hwnd)?.iter().any(|el| unsafe {
            el.CurrentName().is_ok_and(|name| name == "Change name")
                && el.CurrentControlType().ok() == Some(UIA_TextControlTypeId)
        }),
        "rename dialog has a visible task title"
    );
    assert!(
        !unsafe { save.CurrentIsEnabled()? }.as_bool(),
        "unchanged name cannot be saved"
    );
    unsafe {
        PostMessageW(Some(hwnd), WM_CHAR, WPARAM('D' as usize), LPARAM(1))?;
    }
    wait("name starts focused and selected", || unsafe {
        (input.CurrentValue().ok()? == "D").then_some(())
    })?;
    unsafe {
        input.SetValue(
            &"A long application name that scrolls inside the input while editing".into(),
        )?
    };
    wait("long draft is visible to accessibility", || unsafe {
        input
            .CurrentValue()
            .ok()?
            .to_string()
            .starts_with("A long")
            .then_some(())
    })?;
    assert_eq!(
        dialog_bounds()?,
        original_dialog,
        "typing must not resize the dialog"
    );
    let cancel: IUIAutomationInvokePattern =
        unsafe { cancel.GetCurrentPatternAs(UIA_InvokePatternId)? };
    unsafe {
        cancel.Invoke()?;
    }
    wait("cancel discards the draft", || {
        named(hwnd, "Cancel").is_none().then_some(())
    })?;
    let input = open_rename()?;
    assert_eq!(unsafe { input.CurrentValue()? }.to_string(), "Studio");
    unsafe {
        input.SetValue(&"Discard this outside-click draft".into())?;
        PostMessageW(
            Some(hwnd),
            WM_LBUTTONDOWN,
            WPARAM(1),
            LPARAM((60 << 16) | 200),
        )?;
        PostMessageW(
            Some(hwnd),
            WM_LBUTTONUP,
            WPARAM(0),
            LPARAM((60 << 16) | 200),
        )?;
    }
    wait("outside click dismisses rename", || {
        named(hwnd, "Cancel").is_none().then_some(())
    })?;
    let input = open_rename()?;
    assert_eq!(
        unsafe { input.CurrentValue()? }.to_string(),
        "Studio",
        "outside click must discard the unsaved name"
    );
    unsafe {
        input.SetValue(&"  Studio  ".into())?;
    }
    key(hwnd, 13)?;
    wait("trimmed unchanged name stays disabled", || {
        named(hwnd, "Save").filter(|s| unsafe { s.CurrentIsEnabled().is_ok_and(|v| !v.as_bool()) })
    })?;

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut connection = rt.block_on(SqliteConnection::connect_with(
        &SqliteConnectOptions::new().filename(db),
    ))?;
    rt.block_on(sqlx::query("CREATE TRIGGER reject_test_rename BEFORE INSERT ON settings WHEN NEW.key = '__app_override::studio.exe' BEGIN SELECT RAISE(ABORT, 'test rename failure'); END").execute(&mut connection))?;
    unsafe {
        input.SetValue(&"Workroom".into())?;
    }
    let save = wait("enabled save name", || {
        named(hwnd, "Save").filter(|e| unsafe { e.CurrentIsEnabled().is_ok_and(|b| b.as_bool()) })
    })?;
    let save: IUIAutomationInvokePattern =
        unsafe { save.GetCurrentPatternAs(UIA_InvokePatternId)? };
    unsafe {
        save.Invoke()?;
    }
    wait("failed save stays in the dialog", || {
        named(hwnd, "Could not save. Existing settings were not changed.")
    })?;
    let error_dialog = dialog_bounds()?;
    assert_eq!(
        error_dialog.right - error_dialog.left,
        original_dialog.right - original_dialog.left
    );
    assert!(
        error_dialog.bottom - error_dialog.top > original_dialog.bottom - original_dialog.top,
        "an error expands the natural dialog height"
    );
    assert_eq!(unsafe { input.CurrentValue()? }.to_string(), "Workroom");
    assert!(named(hwnd, "View details for Studio").is_some());
    rt.block_on(sqlx::query("DROP TRIGGER reject_test_rename").execute(&mut connection))?;
    key(hwnd, 13)?;
    wait("renamed ranking", || {
        named(hwnd, "View details for Workroom")
    })?;
    key(hwnd, 13)?;
    wait("renaming returns focus to the app", || named(hwnd, "Close"))?;
    key(hwnd, 27)?;
    wait("detail closed", || {
        named(hwnd, "Close").is_none().then_some(())
    })?;
    let trigger = named(hwnd, "View details for Workroom").ok_or("renamed app")?;
    context_menu(hwnd, &trigger)?;
    wait("menu reopened", || named(hwnd, "Change name"))?;
    unsafe {
        PostMessageW(
            Some(hwnd),
            WM_LBUTTONDOWN,
            WPARAM(1),
            LPARAM((60 << 16) | 200),
        )?;
        PostMessageW(
            Some(hwnd),
            WM_LBUTTONUP,
            WPARAM(0),
            LPARAM((60 << 16) | 200),
        )?;
    }
    wait("outside click dismisses the menu", || {
        named(hwnd, "Change name").is_none().then_some(())
    })?;
    Ok(())
}

fn headings(hwnd: HWND) -> Result<serde_json::Value, Error> {
    use windows::Win32::{Foundation::POINT, Graphics::Gdi::ClientToScreen};
    let mut origin = POINT::default();
    unsafe {
        ClientToScreen(hwnd, &mut origin).ok()?;
    }
    let mut positions = serde_json::Map::new();
    for el in controls(hwnd)? {
        let name = unsafe { el.CurrentName()? }.to_string();
        if ["Focus share", "Today's Activity", "Top Apps"].contains(&name.as_str())
            && !positions.contains_key(&name)
        {
            let r = unsafe { el.CurrentBoundingRectangle()? };
            positions.insert(
                name,
                serde_json::json!([r.left - origin.x, r.top - origin.y]),
            );
        }
    }
    assert_eq!(positions.len(), 3);
    Ok(positions.into())
}

#[test]
#[ignore = "dedicated Windows session: resource sampler and lifecycle baseline"]
fn main_window_lifecycle() -> Result<(), Error> {
    patina_test_support::dedicated_session()?;
    let _com = ComApartment::init()?;
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let out = repo
        .join("artifacts/runtime-smoke")
        .join(format!("today-{}", Utc::now().format("%Y%m%dT%H%M%S%.3fZ")));
    fs::create_dir(&out)?;
    let fixture = out.join("fixture.db");
    seed_profile(&fixture, true)?;
    let root = tempfile::tempdir()?;
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    fs::copy(&fixture, profile.join("patina.db"))?;
    let exe = r"C:\fixture\fixture.exe";
    fs::write(
        root.path().join("native-probe-fixture.json"),
        serde_json::to_vec(&serde_json::json!({
            "foreground":{"hwnd":"0x42","root_owner_hwnd":"0x42","process_id":42,"window_class":"Fixture","title":"Fixture",
            "exe_name":"fixture.exe","process_path":exe,"is_afk":false,"idle_time_ms":0},"names":{(exe):"Fixture"}
        }))?,
    )?;
    let mut child = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .env("PATINA_PROFILE_PARENT", root.path())
            .env("PATINA_E2E_DATA_ROOT", root.path())
            .env("PATINA_E2E", "1")
            .env("PATINA_E2E_NATIVE_FIXTURE", "1")
            .spawn()?,
    );
    let pid = child.0.id();
    let tray = wait("tray", || window(pid, w!("Patina Tray")))?;
    let main = || children::find(pid, |p| window(p, w!("Patina")));
    let sample = |state: &str| -> Result<u64, Error> {
        let sampler = repo.join("target/debug/examples/windows-resource-sample.exe");
        let status = Command::new(sampler)
            .arg(pid.to_string())
            .arg(out.join(format!("{state}.jsonl")))
            .args(["30", "5", state])
            .status()?;
        if !status.success() {
            return Err(format!("{state}: {status}").into());
        }
        let mut totals = Vec::new();
        let mut complete = false;
        for line in fs::read_to_string(out.join(format!("{state}.jsonl")))?.lines() {
            let row: serde_json::Value = serde_json::from_str(line)?;
            if let Some(processes) = row["processes"].as_array() {
                let mut bytes = 0;
                for process in processes {
                    bytes += process["privateBytes"]
                        .as_u64()
                        .ok_or("missing private bytes")?;
                }
                totals.push(bytes);
            }
            complete = row["complete"] == true && row["unavailableSamples"] == 0;
        }
        assert!(complete && totals.len() == 7, "incomplete {state} sample");
        totals.sort_unstable();
        Ok(totals[totals.len() / 2])
    };
    println!("Evidence {}", out.display());
    sample("tray-before")?;
    command(tray, 4)?;
    let hwnd = wait("Today", main)?;
    command(tray, 4)?;
    wait("Today snapshot", || {
        names(hwnd).iter().any(|s| s == "Studio").then_some(())
    })?;
    let labels = names(hwnd);
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rect)?;
    }
    println!(
        "client {}x{} dpi {} labels {labels:?}",
        rect.right,
        rect.bottom,
        unsafe { GetDpiForWindow(hwnd) }
    );
    fs::write(
        out.join("desktop.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"labels":labels,"headings":headings(hwnd)?,"client":[rect.right,rect.bottom],"dpi":unsafe{GetDpiForWindow(hwnd)},
                "fixtureHash":hash(&fixture)?,"binaryHash":hash(Path::new(env!("CARGO_BIN_EXE_patina")))?}),
        )?,
    )?;
    for label in [
        "1h 10m",
        "Up 40m from yesterday",
        "Top 3",
        "45m ･ 64%",
        "20m ･ 29%",
        "5m ･ 7%",
    ] {
        assert!(labels.iter().any(|s| s == label), "{label}");
    }
    let chart_mode = wait("hourly chart mode", || named(hwnd, "Show by category"))?;
    let toggle: IUIAutomationTogglePattern =
        unsafe { chart_mode.GetCurrentPatternAs(UIA_TogglePatternId)? };
    unsafe {
        toggle.Toggle()?;
    }
    drop(toggle);
    wait("category mode", || {
        names(hwnd)
            .contains(&"Show total activity".into())
            .then_some(())
    })?;
    let open_bytes = sample("today")?;

    unsafe {
        PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    }
    wait("closed Today", || main().is_none().then_some(()))?;
    sample("tray-after")?;
    let mut cycles = Vec::new();
    for cycle in 2..=15 {
        let started = std::time::Instant::now();
        command(tray, 4)?;
        let current = wait("warm Today", main)?;
        wait("warm data", || {
            names(current).contains(&"Top 3".into()).then_some(())
        })?;
        let reopen_ms = started.elapsed().as_millis();
        unsafe {
            PostMessageW(Some(current), WM_CLOSE, WPARAM(0), LPARAM(0))?;
        }
        wait("warm close", || main().is_none().then_some(()))?;
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{
            Foundation::HANDLE,
            System::{
                ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
                Threading::GetProcessHandleCount,
            },
        };
        let handle = HANDLE(child.0.as_raw_handle());
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        let mut handles = 0;
        unsafe {
            GetProcessMemoryInfo(
                handle,
                (&raw mut memory).cast(),
                std::mem::size_of_val(&memory) as u32,
            )?;
            GetProcessHandleCount(handle, &mut handles)?;
        }
        cycles.push(serde_json::json!({"cycle":cycle,"reopenMs":reopen_ms,"hostPrivateBytes":memory.PrivateUsage,"hostHandles":handles}));
    }
    fs::write(out.join("cycles.json"), serde_json::to_vec_pretty(&cycles)?)?;
    std::thread::sleep(std::time::Duration::from_secs(60));
    assert!(
        sample("tray-warm")? < open_bytes,
        "warm tray retained the cost of an open Today window"
    );
    // Resume with the main window gone. The existing sampler must advance in both return states.
    command(tray, 3)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut db = rt.block_on(SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(profile.join("patina.db"))
            .read_only(true),
    ))?;
    let mut progress = || {
        rt.block_on(sqlx::query_as::<_,(i64,i64)>("SELECT s.id, CAST(t.value AS INTEGER) FROM sessions s JOIN settings t ON t.key='__tracker_last_successful_sample_ms' WHERE s.exe_name='fixture.exe' AND s.end_time IS NULL").fetch_optional(&mut db)).ok().flatten()
    };
    let in_tray = wait("recording in tray", &mut progress)?;
    command(tray, 4)?;
    let active_main = wait("Today while recording", main)?;
    wait("live application in Today", || {
        named(active_main, "View details for Fixture")
    })?;
    let mut active_renderer = 0;
    unsafe {
        GetWindowThreadProcessId(active_main, Some(&mut active_renderer));
        PostMessageW(Some(active_main), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    }
    wait("active recorder returned to pure tray", || {
        (!children::children(pid).ok()?.contains(&active_renderer)).then_some(())
    })?;
    sample("tray-active")?;
    let before_mini = progress().ok_or("recording stopped in tray")?;
    assert_eq!(in_tray.0, before_mini.0);
    assert!(before_mini.1 - in_tray.1 >= 20_000);

    command(tray, 1)?;
    let mini = wait("Mini", || {
        children::find(pid, |p| window(p, w!("Patina Mini")))
    })?;
    let pin = wait("Mini pin control", || named(mini, "Keep expanded"))?;
    let pin: IUIAutomationTogglePattern = unsafe { pin.GetCurrentPatternAs(UIA_TogglePatternId)? };
    if unsafe { pin.CurrentToggleState()? } == ToggleState_Off {
        unsafe {
            pin.Toggle()?;
        }
    }
    wait("pinned Mini", || {
        (unsafe { pin.CurrentToggleState().ok()? } == ToggleState_On).then_some(())
    })?;
    sample("mini-before")?;
    let mini_start = progress().ok_or("recording stopped before opening Today from Mini")?;
    assert_eq!(mini_start.0, in_tray.0);
    let open = wait("Mini open main control", || {
        controls(mini)
            .ok()?
            .into_iter()
            .find(|el| unsafe { el.CurrentName().is_ok_and(|s| s == "Open main window") })
    })?;
    let invoke: IUIAutomationInvokePattern =
        unsafe { open.GetCurrentPatternAs(UIA_InvokePatternId)? };
    unsafe {
        invoke.Invoke()?;
    }
    let hwnd = wait("recreated Today", main)?;
    wait("restored chart mode", || {
        names(hwnd)
            .contains(&"Show total activity".into())
            .then_some(())
    })?;
    unsafe {
        PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    }
    wait("returned to Mini", || {
        (main().is_none() && children::find(pid, |p| window(p, w!("Patina Mini"))) == Some(mini))
            .then_some(())
    })?;
    sample("mini-after")?;
    let after = progress().ok_or("recording stopped in Mini")?;
    assert_eq!(after.0, in_tray.0);
    assert!(after.1 - mini_start.1 >= 20_000);
    assert_eq!(unsafe { pin.CurrentToggleState()? }, ToggleState_On);
    command(tray, 2)?;
    assert!(wait("exit", || child.0.try_wait().ok().flatten())?.success());
    let sealed = rt.block_on(
        sqlx::query_scalar::<_, Option<i64>>("SELECT end_time FROM sessions WHERE id=?")
            .bind(after.0)
            .fetch_one(&mut db),
    )?;
    assert!(sealed.is_some_and(|end| end >= after.1));
    fs::write(
        out.join("recording.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "sessionId": after.0, "trayStart": in_tray.1, "trayEnd": before_mini.1,
            "miniStart": mini_start.1, "miniEnd": after.1, "pinned": true, "sealedAt": sealed,
        }))?,
    )?;
    Ok(())
}

fn check_today_shell(
    elements: &[IUIAutomationElement],
    client: RECT,
    dpi: f32,
    maximized: bool,
) -> Result<(), String> {
    let width = (client.right - client.left) as f32;
    let height = (client.bottom - client.top) as f32;
    let (caption, scale) = if maximized {
        let fit = (width / dpi / 1280.).min(height / dpi / 720.);
        let ui_scale = fit.clamp(1., 1.25);
        ("Restore window", dpi * ui_scale)
    } else {
        ("Maximize window", width / 1080.)
    };
    for (name, logical_height) in [(caption, 36.), ("Today", 40.)] {
        let bounds = unsafe {
            elements
                .iter()
                .find(|el| {
                    el.CurrentControlType().ok() == Some(UIA_ButtonControlTypeId)
                        && el.CurrentName().is_ok_and(|label| label == name)
                })
                .ok_or_else(|| format!("missing {name} button"))?
                .CurrentBoundingRectangle()
                .map_err(|e| e.to_string())?
        };
        let expected = logical_height * scale;
        if ((bounds.bottom - bounds.top) as f32 - expected).abs() > 1.5 {
            return Err(format!(
                "{name} expected height {expected}, got {bounds:?}, client={client:?}"
            ));
        }
    }
    Ok(())
}

fn today_panel_layout(hwnd: HWND, maximized: bool, windowed: RECT) -> Result<(), Error> {
    desktop::wait_observed("Today panel layout 45:55", || unsafe {
        if IsZoomed(hwnd).as_bool() != maximized {
            return Err("window state has not changed".into());
        }
        let elements = controls(hwnd).map_err(|e| e.to_string())?;
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client).map_err(|e| e.to_string())?;
        if !maximized
            && ((client.right - windowed.right).abs() > 1
                || (client.bottom - windowed.bottom).abs() > 1)
        {
            return Err(format!(
                "expected restored client {windowed:?}, got {client:?}"
            ));
        }
        let dpi = GetDpiForWindow(hwnd) as f32 / 96.;
        check_today_shell(&elements, client, dpi, maximized)?;
        let bounds = |id: &str| {
            elements
                .iter()
                .find(|element| element.CurrentAutomationId().is_ok_and(|value| value == id))
                .ok_or_else(|| format!("missing {id}"))?
                .CurrentBoundingRectangle()
                .map_err(|e| e.to_string())
        };
        let focus = bounds("today-focus-panel")?;
        let activity = bounds("today-activity-panel")?;
        let ranking = bounds("today-ranking-panel")?;
        let overview_width = focus.right - focus.left;
        let ranking_width = ranking.right - ranking.left;
        let widths_match = (45 * ranking_width - 55 * overview_width).abs() <= 100;
        let focus_height = focus.bottom - focus.top;
        let activity_height = activity.bottom - activity.top;
        // On short screens the maximized overview scrolls to preserve both cards and their gap.
        let min_height = ((2. * 250. + 16.) * dpi).round() as i32;
        let bottom_aligned = if maximized && ranking.bottom - ranking.top < min_height {
            (activity.bottom - focus.top - min_height).abs() <= 1
        } else {
            activity.bottom == ranking.bottom
        };
        if overview_width > 0
            && ranking_width > 0
            && widths_match
            && focus.right < ranking.left
            && focus_height > 0
            && (focus_height - activity_height).abs() <= 1
            && focus.bottom < activity.top
            && focus.left == activity.left
            && focus.right == activity.right
            && focus.top == ranking.top
            && bottom_aligned
        {
            Ok(())
        } else {
            Err(format!(
                "focus={focus:?}, activity={activity:?}, ranking={ranking:?}"
            ))
        }
    })?;
    Ok(())
}

#[test]
#[ignore = "isolated Win32 desktop"]
fn ranked_app_actions() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    let _com = ComApartment::init()?;
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let root = tempfile::tempdir()?;
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    seed(&profile.join("patina.db"))?;
    let mut child = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .env("PATINA_PROFILE_PARENT", root.path())
            .env("RUST_BACKTRACE", "1")
            .stderr(fs::File::create(root.path().join("stderr.log"))?)
            .arg("--today")
            .spawn()?,
    );
    let hwnd = wait("Today", || {
        children::find(child.0.id(), |p| window(p, w!("Patina")))
    })?;
    presentation::check(hwnd, &profile.join("patina.db"))?;
    let mut windowed = RECT::default();
    unsafe { GetClientRect(hwnd, &mut windowed)? };
    today_panel_layout(hwnd, false, windowed)?;
    unsafe { ShowWindowAsync(hwnd, SW_MAXIMIZE).ok()? };
    today_panel_layout(hwnd, true, windowed)?;
    unsafe { ShowWindowAsync(hwnd, SW_RESTORE).ok()? };
    today_panel_layout(hwnd, false, windowed)?;
    let toggle = wait("chart toggle", || named(hwnd, "Show by category"))?;
    hourly_keyboard(hwnd, &toggle, false)?;
    let toggle: IUIAutomationTogglePattern =
        unsafe { toggle.GetCurrentPatternAs(UIA_TogglePatternId)? };
    unsafe {
        toggle.Toggle()?;
    }
    let toggle = wait("category mode", || named(hwnd, "Show total activity"))?;
    hourly_keyboard(hwnd, &toggle, true)?;
    if let Err(e) = app_actions(hwnd, &profile.join("patina.db")) {
        return Err(format!(
            "{e}; process {:?}; stderr {}",
            child.0.try_wait()?,
            fs::read_to_string(root.path().join("stderr.log"))?
        )
        .into());
    }
    let tray = wait("tray", || window(child.0.id(), w!("Patina Tray")))?;
    command(tray, 2)?;
    assert!(wait("exit", || child.0.try_wait().ok().flatten())?.success());
    Ok(())
}

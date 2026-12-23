use super::*;
use patina_plugin_host::test_fixtures;
use windows::core::{BSTR, Interface};

// Prepare an existing installation once, before the first process opens the profile.
pub(super) fn install_plugins(profile: &Path) -> Result<(), Error> {
    let mut host = patina_plugin_host::Host::open(profile.join("tools"))?;
    for folder in ["reminders", "focus"] {
        host.seed(test_fixtures::package(folder)?, "en-US")?;
    }
    Ok(())
}

#[test]
#[ignore = "requires a Windows audio output device"]
fn rapid_sound_previews_can_replace_and_replay_the_default_tone() {
    use patina_activity::NoticeSound::{Bell, Clear, Default, None};
    use patina_windows_integration::windows::notification_sound::preview;

    for sound in [Bell, Default, Default, Clear, Default, None] {
        assert!(preview(sound), "WinMM rejected {sound:?}");
    }
}

fn plugin_selector(hwnd: HWND) -> Option<IUIAutomationElement> {
    controls(hwnd).ok()?.into_iter().find(|el| unsafe {
        el.CurrentControlType().ok() == Some(UIA_ComboBoxControlTypeId)
            && el.CurrentName().is_ok_and(|n| n == "Switch plugin")
            && el.CurrentIsEnabled().is_ok_and(|enabled| enabled.as_bool())
    })
}

fn choose_tool(hwnd: HWND, name: &str) -> Result<(), Error> {
    let selector = wait("plugin selector", || plugin_selector(hwnd))?;
    activate_control(hwnd, &selector, false)?;
    let option = wait(name, || {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentControlType().ok() == Some(UIA_ListItemControlTypeId)
                && el.CurrentName().is_ok_and(|n| n == name)
        })
    })?;
    activate_control(hwnd, &option, false)?;
    wait("plugin selected", || unsafe {
        let value = plugin_selector(hwnd)?
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()?
            .CurrentValue()
            .ok()?;
        (value == name).then_some(())
    })?;
    Ok(())
}

fn uninstall_item(hwnd: HWND, label: &str) -> Option<IUIAutomationElement> {
    controls(hwnd).ok()?.into_iter().find(|el| unsafe {
        el.CurrentControlType().ok() == Some(UIA_MenuItemControlTypeId)
            && el.CurrentName().is_ok_and(|name| name == label)
            && el.CurrentIsEnabled().is_ok_and(|enabled| enabled.as_bool())
    })
}

fn request_removal(hwnd: HWND, name: &str) -> Result<(), Error> {
    click(hwnd, &format!("More actions · {name}"))?;
    let item = wait("uninstall menu item", || uninstall_item(hwnd, "Uninstall"))?;
    activate_control(hwnd, &item, false)?;
    wait("local data deletion warning", || {
        named(
            hwnd,
            "Uninstalling this plugin will delete its data on this device.",
        )
    })?;
    Ok(())
}

fn remove_plugin(hwnd: HWND, name: &str) -> Result<(), Error> {
    request_removal(hwnd, name)?;
    click(hwnd, "Uninstall")?;
    wait("uninstalled", || unsafe {
        button(hwnd, "Browse")?
            .CurrentIsEnabled()
            .ok()?
            .as_bool()
            .then_some(())?;
        button(hwnd, &format!("More actions · {name}"))
            .is_none()
            .then_some(())
    })
}

fn titlebar_shortcut(hwnd: HWND, label: &str) -> Result<IUIAutomationElement, Error> {
    let shortcut = wait(label, || button(hwnd, label))?;
    let adjacent = button(hwnd, "Open mini window").ok_or("Mini button")?;
    let bounds = unsafe { shortcut.CurrentBoundingRectangle()? };
    let reference = unsafe { adjacent.CurrentBoundingRectangle()? };
    let scale = f64::from(reference.bottom - reference.top) / 36.;
    let divider = wait("title bar shortcut divider", || {
        controls(hwnd).ok()?.into_iter().find_map(|el| unsafe {
            if el.CurrentControlType().ok()? != UIA_SeparatorControlTypeId {
                return None;
            }
            let rect = el.CurrentBoundingRectangle().ok()?;
            (rect.left >= bounds.right && rect.right <= reference.left).then_some(rect)
        })
    })?;
    assert!((bounds.top + bounds.bottom - reference.top - reference.bottom).abs() <= 2);
    assert!((f64::from(bounds.right - bounds.left) - 28. * scale).abs() <= 1.);
    assert!((f64::from(divider.right - divider.left) - scale).abs() <= 1.);
    assert!((f64::from(divider.bottom - divider.top) - 24. * scale).abs() <= 1.);
    assert!((divider.top + divider.bottom - reference.top - reference.bottom).abs() <= 2);
    for gap in [divider.left - bounds.right, reference.left - divider.right] {
        assert!(
            (f64::from(gap) - 4. * scale).abs() <= 1.,
            "gap={gap}, scale={scale}"
        );
    }
    Ok(shortcut)
}

fn picker(owner: HWND) -> Option<HWND> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(owner, Some(&mut pid)) };
    let mut previous = None;
    loop {
        let hwnd = unsafe { FindWindowExW(None, previous, w!("#32770"), None) }.ok()?;
        let mut dialog_pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut dialog_pid)) };
        if dialog_pid == pid && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return Some(hwnd);
        }
        previous = Some(hwnd);
    }
}

#[test]
#[ignore = "isolated Win32 desktop"]
fn plugin_switcher_and_reminder_preferences_keep_keyboard_selections() -> Result<(), Error> {
    let Some((_com, root)) = page_workspace()? else {
        return Ok(());
    };
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    install_plugins(&profile)?;
    let db = profile.join("patina.db");
    seed(&db)?;
    super::history_timeline::seed_website_history(&db)?;
    let mut app = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .arg("--today")
            .env("PATINA_PROFILE_PARENT", root.path())
            .spawn()?,
    );
    let pid = app.0.id();
    let hwnd = wait("main", || children::find(pid, |p| window(p, w!("Patina"))))?;
    let press_button = |label: &str| -> Result<(), Error> {
        wait(&format!("focus enabled {label} button"), || unsafe {
            let control = button(hwnd, label)?;
            control.CurrentIsEnabled().ok()?.as_bool().then_some(())?;
            control.SetFocus().ok()
        })?;
        key(hwnd, 13)?;
        Ok(())
    };
    press_button("Plugins")?;
    wait("first visit opens the first installed plugin", || {
        selected_segment(hwnd, "Timed reminders")
    })?;
    let field = |kind, name: &str| {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentControlType().ok() == Some(kind) && el.CurrentName().is_ok_and(|n| n == name)
        })
    };
    let frame_bounds = || unsafe {
        field(UIA_GroupControlTypeId, "Timed reminders")?
            .CurrentBoundingRectangle()
            .ok()
    };
    desktop::wait_observed("empty reminder list centered below the form", || unsafe {
        let frame = frame_bounds().ok_or("missing reminder list frame")?;
        let empty = named(hwnd, "No reminders")
            .ok_or("missing empty message")?
            .CurrentBoundingRectangle()
            .map_err(|e| e.to_string())?;
        let create = button(hwnd, "Create")
            .ok_or("missing Create button")?
            .CurrentBoundingRectangle()
            .map_err(|e| e.to_string())?;
        if frame.top > create.bottom
            && empty.top > frame.top
            && empty.bottom < frame.bottom
            && (empty.left + empty.right - frame.left - frame.right).abs() <= 2
            && (empty.top + empty.bottom - frame.top - frame.bottom).abs() <= 2
        {
            Ok(())
        } else {
            Err(format!(
                "frame={frame:?}, empty={empty:?}, create={create:?}"
            ))
        }
    })?;
    let (name, time, repeat) = wait("timed form fields and Create share a row", || unsafe {
        let name = field(UIA_EditControlTypeId, "Reminder")?
            .CurrentBoundingRectangle()
            .ok()?;
        let time = field(UIA_ComboBoxControlTypeId, "Remind at")?
            .CurrentBoundingRectangle()
            .ok()?;
        let repeat = field(UIA_ComboBoxControlTypeId, "Repeat")?
            .CurrentBoundingRectangle()
            .ok()?;
        let create = button(hwnd, "Create")?.CurrentBoundingRectangle().ok()?;
        (name.right > name.left
            && name.right <= time.left
            && time.right <= repeat.left
            && repeat.right <= create.left
            && name.top < create.bottom
            && create.top < name.bottom)
            .then_some((name, time, repeat))
    })?;
    // UIA measures the text editor inside the input's symmetric padding.
    let gap = repeat.left - time.right;
    let inset = time.left - gap - name.right;
    let content_width = name.right - name.left + 2 * inset;
    let schedule_width = repeat.right - time.left;
    let time_width = time.right - time.left;
    let repeat_width = repeat.right - repeat.left;
    assert!(
        inset >= 0
            && (content_width - schedule_width).abs() <= 3
            && (2 * time_width - 3 * repeat_width).abs() <= 5,
        "content={content_width}, schedule={schedule_width}, time={time_width}, repeat={repeat_width}, gap={gap}, inset={inset}"
    );
    let selected = |name: &str| unsafe {
        Some(
            field(UIA_ComboBoxControlTypeId, name)?
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()?
                .CurrentValue()
                .ok()?
                .to_string(),
        )
    };
    assert!(field(UIA_ComboBoxControlTypeId, "Hour").is_none());
    assert!(field(UIA_ComboBoxControlTypeId, "Minute").is_none());
    let trigger = field(UIA_ComboBoxControlTypeId, "Remind at").ok_or("reminder time")?;
    activate_control(hwnd, &trigger, false)?;
    wait("date, hour and minute open side by side", || unsafe {
        let date = field(UIA_ComboBoxControlTypeId, "Select date")?
            .CurrentBoundingRectangle()
            .ok()?;
        let hour = field(UIA_ComboBoxControlTypeId, "Hour")?
            .CurrentBoundingRectangle()
            .ok()?;
        let minute = field(UIA_ComboBoxControlTypeId, "Minute")?
            .CurrentBoundingRectangle()
            .ok()?;
        (date.right <= hour.left
            && hour.right <= minute.left
            && date.top == hour.top
            && hour.top == minute.top)
            .then_some(())
    })?;
    let date = || chrono::NaiveDate::parse_from_str(&selected("Select date")?, "%Y-%m-%d").ok();
    let original_date = date().ok_or("initial reminder date")?;
    let trigger = field(UIA_ComboBoxControlTypeId, "Select date").ok_or("date selector")?;
    activate_control(hwnd, &trigger, true)?;
    wait("date dropdown calendar", || button(hwnd, "Next month"))?;
    key(hwnd, 39)?;
    key(hwnd, 13)?;
    wait("selected date and closed calendar", || {
        (date()? == original_date + chrono::Days::new(1) && button(hwnd, "Next month").is_none())
            .then_some(())
    })?;
    // UIA exposes every option before the dropdown has scrolled to the
    // highlighted row. Wait for the popup's own viewport, without sending
    // wheel events to the page underneath it.
    let click_time_option = |name: &str, value: &str| -> Result<(), Error> {
        click_settled_control(
            hwnd,
            &format!("{name} option {value} scrolled into view"),
            || unsafe {
                let list = field(UIA_ListControlTypeId, name)
                    .ok_or("missing time options")?
                    .CurrentBoundingRectangle()
                    .map_err(|e| e.to_string())?;
                let option =
                    field(UIA_ListItemControlTypeId, value).ok_or("missing time option")?;
                let row = option
                    .CurrentBoundingRectangle()
                    .map_err(|e| e.to_string())?;
                let x = (row.left + row.right) / 2;
                let y = (row.top + row.bottom) / 2;
                if x <= list.left || x >= list.right || y <= list.top || y >= list.bottom {
                    return Err(format!("option={row:?}, list={list:?}"));
                }
                Ok(option)
            },
            |_| 0,
        )?;
        Ok(())
    };
    for (name, value) in [("Hour", "23"), ("Minute", "59")] {
        let trigger = field(UIA_ComboBoxControlTypeId, name).ok_or("time selector")?;
        activate_control(hwnd, &trigger, true)?;
        wait("time options", || field(UIA_ListControlTypeId, name))?;
        key(hwnd, 35)?;
        if name == "Hour" {
            key(hwnd, 13)?;
        } else {
            click_time_option(name, value)?;
        }
        wait(&format!("{name} value selected"), || {
            (selected(name)? == value).then_some(())
        })
        .map_err(|e| {
            format!(
                "{e}; time {:?}, options {:?}",
                selected("Remind at"),
                names(hwnd)
            )
        })?;
    }
    assert_eq!(selected("Hour").as_deref(), Some("23"));
    assert_eq!(date(), Some(original_date + chrono::Days::new(1)));
    key(hwnd, 27)?;
    wait(
        "time field shows the chosen date and time after collapse",
        || {
            let expected = format!("{} 23:59", original_date + chrono::Days::new(1));
            (field(UIA_ComboBoxControlTypeId, "Hour").is_none()
                && selected("Remind at")? == expected)
                .then_some(())
        },
    )?;
    let repeat = field(UIA_ComboBoxControlTypeId, "Repeat").ok_or("repeat")?;
    activate_control(hwnd, &repeat, true)?;
    key(hwnd, 40)?;
    key(hwnd, 13)?;
    let interval = wait("interval field follows the selected recurrence", || {
        field(UIA_ComboBoxControlTypeId, "At intervals")
    })?;
    assert_eq!(selected("At intervals").as_deref(), Some("1h"));
    activate_control(hwnd, &interval, false)?;
    wait("interval opens the two duration selectors", || {
        (selected("Hour")? == "01"
            && selected("Minute")? == "00"
            && field(UIA_ComboBoxControlTypeId, "Select date").is_none())
        .then_some(())
    })?;
    let hour = field(UIA_ComboBoxControlTypeId, "Hour").ok_or("interval hours")?;
    activate_control(hwnd, &hour, true)?;
    wait("interval hour options", || {
        field(UIA_ListControlTypeId, "Hour")
    })?;
    key(hwnd, 35)?;
    click_time_option("Hour", "23")?;
    wait("interval hours end at 23", || {
        (selected("At intervals")? == "23h").then_some(())
    })?;
    activate_control(hwnd, &hour, true)?;
    key(hwnd, 36)?;
    key(hwnd, 13)?;
    wait("shortest interval is one minute", || {
        (selected("Hour")? == "00" && selected("Minute")? == "01").then_some(())
    })?;
    let minute = field(UIA_ComboBoxControlTypeId, "Minute").ok_or("interval minutes")?;
    activate_control(hwnd, &minute, false)?;
    click_time_option("Minute", "03")?;
    wait("interval updated independently of reminder time", || {
        (selected("Minute")? == "03" && selected("Remind at")?.ends_with("23:59")).then_some(())
    })?;
    key(hwnd, 27)?;
    wait("duration picker collapsed", || {
        (selected("Hour").is_none()).then_some(())
    })?;
    assert!(field(UIA_EditControlTypeId, "Weekly (1–7)").is_none());
    let timed = segment(hwnd, "Timed reminders").ok_or("timed reminders")?;
    unsafe { timed.SetFocus()? };
    key(hwnd, 39)?;
    wait("usage form replaces the timed form", || {
        selected_segment(hwnd, "Usage limits")?;
        field(UIA_ComboBoxControlTypeId, "Daily limit")?;
        field(UIA_ComboBoxControlTypeId, "Remind at")
            .is_none()
            .then_some(())
    })?;
    let limit = field(UIA_ComboBoxControlTypeId, "Daily limit").ok_or("daily limit picker")?;
    let target_bounds = unsafe {
        field(UIA_ComboBoxControlTypeId, "Target")
            .ok_or("usage target")?
            .CurrentBoundingRectangle()?
    };
    let limit_bounds = unsafe { limit.CurrentBoundingRectangle()? };
    let create_bounds = unsafe {
        button(hwnd, "Create")
            .ok_or("create usage reminder")?
            .CurrentBoundingRectangle()?
    };
    let target_width = target_bounds.right - target_bounds.left;
    let limit_width = limit_bounds.right - limit_bounds.left;
    assert!(
        (target_width - limit_width).abs() <= 1
            && target_bounds.top == limit_bounds.top
            && target_bounds.right < limit_bounds.left
            && limit_bounds.right < create_bounds.left,
        "target={target_bounds:?}, limit={limit_bounds:?}, create={create_bounds:?}"
    );
    activate_control(hwnd, &limit, false)?;
    wait("daily limit defaults to thirty minutes", || {
        (selected("Daily limit")? == "30m"
            && selected("Hour")? == "00"
            && selected("Minute")? == "30")
            .then_some(())
    })?;
    let hour = field(UIA_ComboBoxControlTypeId, "Hour").ok_or("daily limit hours")?;
    activate_control(hwnd, &hour, true)?;
    key(hwnd, 40)?;
    key(hwnd, 13)?;
    wait("daily limit shows both nonzero units", || {
        (selected("Daily limit")? == "1h 30m").then_some(())
    })?;
    activate_control(hwnd, &hour, true)?;
    key(hwnd, 36)?;
    key(hwnd, 13)?;
    wait("daily limit omits the zero hour", || {
        (selected("Daily limit")? == "30m").then_some(())
    })?;
    let minute = field(UIA_ComboBoxControlTypeId, "Minute").ok_or("daily limit minutes")?;
    activate_control(hwnd, &minute, true)?;
    key(hwnd, 35)?;
    key(hwnd, 13)?;
    wait("daily limit allows 59 minutes", || {
        (selected("Minute")? == "59").then_some(())
    })?;
    key(hwnd, 27)?;
    wait("daily limit collapsed", || {
        (selected("Daily limit")? == "59m" && selected("Hour").is_none()).then_some(())
    })?;
    let target = field(UIA_ComboBoxControlTypeId, "Target").ok_or("usage target")?;
    activate_control(hwnd, &target, true)?;
    let writer = "Writer · App";
    let studio = "Studio · App";
    let query = wait("empty target search opens without a result list", || {
        field(UIA_ListControlTypeId, "Target")
            .is_none()
            .then_some(())?;
        field(UIA_EditControlTypeId, "Target")
    })?;
    unsafe {
        query
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?
            .SetValue(&"WRITER.EXE".into())?;
    }
    let choice = wait("search filters by executable", || {
        field(UIA_ListItemControlTypeId, studio)
            .is_none()
            .then_some(())?;
        field(UIA_ListItemControlTypeId, writer)
    })?;
    activate_control(hwnd, &choice, false)?;
    wait("one selected target replaces the search", || {
        (selected("Target")? == "Writer" && field(UIA_EditControlTypeId, "Target").is_none())
            .then_some(())
    })?;
    activate_control(
        hwnd,
        &field(UIA_ComboBoxControlTypeId, "Target").ok_or("selected target")?,
        false,
    )?;
    let query = wait("target search reopens", || {
        field(UIA_EditControlTypeId, "Target")
    })?;
    let query_value =
        unsafe { query.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)? };
    unsafe { query_value.SetValue(&"docs.example".into())? };
    let website = wait("website result", || {
        field(UIA_ListItemControlTypeId, "docs.example.com · Website")
    })?;
    assert_control_height(hwnd, &website, 28)?;
    let favicon = wait("website result shows its recorded favicon", || {
        field(UIA_ImageControlTypeId, "docs.example.com")
    })?;
    assert_control_height(hwnd, &favicon, 16)?;
    unsafe { query_value.SetValue(&"writer".into())? };
    wait("search shows the app again", || {
        field(UIA_ListItemControlTypeId, writer)
    })?;
    unsafe { query_value.SetValue(&"  ".into())? };
    wait("clearing the search hides its results", || {
        (field(UIA_ListControlTypeId, "Target").is_none()
            && field(UIA_ListItemControlTypeId, writer).is_none())
        .then_some(())
    })?;
    unsafe {
        query
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?
            .SetValue(&"development".into())?;
    }
    wait("same picker searches categories", || {
        field(UIA_ListItemControlTypeId, "Development · Category")
    })?;
    key(hwnd, 27)?;
    wait("Escape retains the previous target", || {
        (selected("Target")? == "Writer").then_some(())
    })?;
    unsafe {
        segment(hwnd, "Usage limits")
            .ok_or("usage tab")?
            .SetFocus()?
    };
    key(hwnd, 37)?;
    wait("timed recurrence draft restored", || {
        (selected("At intervals")? == "3m").then_some(())
    })?;
    press_button("Create")?;
    wait(
        "first reminder is inside the top of the list frame",
        || unsafe {
            let frame = frame_bounds()?;
            let action = button(hwnd, "Edit scheduled reminder ･ Time is up")?
                .CurrentBoundingRectangle()
                .ok()?;
            (action.top > frame.top
                && action.bottom < (frame.top + frame.bottom) / 2
                && action.right < frame.right
                && named(hwnd, "No reminders").is_none())
            .then_some(())
        },
    )?;
    press_button("Edit scheduled reminder ･ Time is up")?;
    wait("editing restores the saved interval", || {
        (selected("At intervals")? == "3m").then_some(())
    })?;
    let repeat = field(UIA_ComboBoxControlTypeId, "Repeat").ok_or("repeat")?;
    activate_control(hwnd, &repeat, true)?;
    let weekly = wait("weekly option", || {
        field(UIA_ListItemControlTypeId, "Weekly")
    })?;
    activate_control(hwnd, &weekly, false)?;
    wait("weekly uses only the selected reminder time", || {
        let value = unsafe {
            repeat
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()?
                .CurrentValue()
                .ok()?
        };
        (value == "Weekly"
            && field(UIA_ComboBoxControlTypeId, "At intervals").is_none()
            && field(UIA_EditControlTypeId, "Weekly (1–7)").is_none())
        .then_some(())
    })?;
    wait(
        "plugin selector, market and settings share the header",
        || unsafe {
            let trigger = plugin_selector(hwnd)?.CurrentBoundingRectangle().ok()?;
            let manage = button(hwnd, "Plugin management")?
                .CurrentBoundingRectangle()
                .ok()?;
            let settings = button(hwnd, "Plugin settings")?
                .CurrentBoundingRectangle()
                .ok()?;
            (trigger.right < manage.left
                && manage.right < settings.left
                && trigger.top == manage.top
                && manage.top == settings.top)
                .then_some(())
        },
    )?;
    activate_control(
        hwnd,
        &segment(hwnd, "Usage limits").ok_or("usage tab")?,
        false,
    )?;
    wait("usage draft survives tab changes", || {
        (selected("Daily limit")? == "59m" && selected("Target")? == "Writer").then_some(())
    })?;
    press_button("Create")?;
    wait("usage rule uses the selected display name", || {
        button(hwnd, "Edit ･ Writer")
    })?;
    let selector = wait("plugin selector", || plugin_selector(hwnd))?;
    activate_control(hwnd, &selector, true)?;
    wait("installed focus option", || {
        field(UIA_ListItemControlTypeId, "Focus")
    })?;
    key(hwnd, 40)?;
    key(hwnd, 13)?;
    wait("focus content", || named(hwnd, "New focus session"))?;
    activate_control(hwnd, &segment(hwnd, "Free focus").ok_or("free tab")?, false)?;
    wait("free focus selected", || {
        selected_segment(hwnd, "Free focus")
    })?;
    press_button("Today")?;
    wait("Today after leaving Plugins", || named(hwnd, "Top Apps"))?;
    press_button("Plugins")?;
    wait("Plugins returns directly to the last plugin", || {
        named(hwnd, "New focus session")
    })?;
    press_button("Plugin settings")?;
    wait("settings dialog opens above the current tool", || {
        button(hwnd, "Close")?;
        named(hwnd, "New focus session")?;
        selected_segment(hwnd, "App notification")
    })?;
    key(hwnd, 39)?;
    wait("keyboard changes the focused delivery option", || {
        selected_segment(hwnd, "Reminder dialog")
    })?;
    let sound_dropdown = || {
        controls(hwnd).ok()?.into_iter().find(|el| unsafe {
            el.CurrentControlType().ok() == Some(UIA_ComboBoxControlTypeId)
                && el.CurrentName().is_ok_and(|n| n == "Sound")
                && el.CurrentIsEnabled().is_ok_and(|v| v.as_bool())
        })
    };
    let sound_value = || unsafe {
        sound_dropdown()?
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()?
            .CurrentValue()
            .ok()
    };
    let open_sound = || -> Result<(), Error> {
        let sound = wait("enabled sound dropdown", sound_dropdown)?;
        activate_control(hwnd, &sound, true)?;
        wait("sound options", || named(hwnd, "Soft bell"))?;
        Ok(())
    };
    open_sound()?;
    key(hwnd, 27)?;
    wait("Escape closes only the sound menu", || {
        named(hwnd, "Soft bell").is_none().then_some(())?;
        button(hwnd, "Close")
    })?;
    open_sound()?;
    let clear = wait("clear tone option", || named(hwnd, "Clear tone"))?;
    activate_control(hwnd, &clear, false)?;
    wait("selected sound saved", || {
        named(hwnd, "Soft bell").is_none().then_some(())?;
        (sound_value()? == "Clear tone").then_some(())
    })
    .map_err(|e| format!("{e}; sound {:?}, nodes {:?}", sound_value(), names(hwnd)))?;
    key(hwnd, 27)?;
    wait("preferences closed", || {
        segment(hwnd, "Reminder dialog").is_none().then_some(())?;
        named(hwnd, "New focus session")
    })?;
    key(hwnd, 13)?;
    wait("delivery persisted", || {
        selected_segment(hwnd, "Reminder dialog")
    })?;
    wait("sound persisted", || {
        (sound_value()? == "Clear tone").then_some(())
    })?;
    click(hwnd, "Close")?;
    wait("close button returns to the tool", || {
        segment(hwnd, "Reminder dialog").is_none().then_some(())?;
        named(hwnd, "New focus session")
    })?;
    let tray = window(pid, w!("Patina Tray")).ok_or("tray")?;
    let main = |pid| children::find(pid, |p| window(p, w!("Patina")));
    press(hwnd, "Close window")?;
    wait("main closed to tray", || main(pid).is_none().then_some(()))?;
    command(tray, 4)?;
    let hwnd = wait("main reopened", || main(pid))?;
    wait("same plugin after tray reopen", || {
        selected_segment(hwnd, "Free focus")
    })?;
    command(tray, 2)?;
    assert!(wait("exit", || app.0.try_wait().ok().flatten())?.success());
    let restart = || -> Result<_, Error> {
        let app = TestChild(
            Command::new(env!("CARGO_BIN_EXE_patina"))
                .arg("--main")
                .env("PATINA_PROFILE_PARENT", root.path())
                .spawn()?,
        );
        let hwnd = wait("main after restart", || main(app.0.id()))?;
        Ok((app, hwnd))
    };
    let (mut app, hwnd) = restart()?;
    wait("same plugin after full restart", || {
        selected_segment(hwnd, "Free focus")
    })?;
    choose_tool(hwnd, "Reminder")?;
    wait("reminder independently restores its last tab", || {
        selected_segment(hwnd, "Usage limits")
    })?;
    command(window(app.0.id(), w!("Patina Tray")).ok_or("tray")?, 2)?;
    assert!(wait("exit from reminders", || app.0.try_wait().ok().flatten())?.success());
    let (_app, hwnd) = restart()?;
    wait("reminder restored after restart", || {
        selected_segment(hwnd, "Usage limits")
    })?;
    Ok(())
}

#[test]
#[ignore = "isolated Win32 desktop"]
fn focus_modes_and_timer_settings() -> Result<(), Error> {
    let Some((_com, root)) = page_workspace()? else {
        return Ok(());
    };
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    install_plugins(&profile)?;
    seed(&profile.join("patina.db"))?;
    let mut app = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .arg("--today")
            .env("PATINA_PROFILE_PARENT", root.path())
            .spawn()?,
    );
    let pid = app.0.id();
    let hwnd = wait("main", || children::find(pid, |p| window(p, w!("Patina"))))?;
    click(hwnd, "Plugins")?;
    choose_tool(hwnd, "Focus")?;
    let combo = |name: &str| {
        controls(hwnd).ok()?.into_iter().find(|e| unsafe {
            e.CurrentControlType().ok() == Some(UIA_ComboBoxControlTypeId)
                && e.CurrentName().is_ok_and(|n| n == name)
        })
    };
    let value = |name: &str| unsafe {
        combo(name)?
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()?
            .CurrentValue()
            .ok()
    };
    wait("Pomodoro defaults", || {
        selected_segment(hwnd, "Pomodoro")?;
        named(hwnd, "No Pomodoro tasks")?;
        (value("Timer settings")? == "25 min focus ･ 4 rounds").then_some(())
    })?;
    let timing = combo("Timer settings").ok_or("timer settings picker")?;
    activate_control(hwnd, &timing, true)?;
    wait("timer settings in two rows and two columns", || {
        let elements = controls(hwnd).ok()?;
        let bounds = |name: &str| unsafe {
            elements
                .iter()
                .find(|e| {
                    e.CurrentControlType().ok() == Some(UIA_EditControlTypeId)
                        && e.CurrentName().is_ok_and(|n| n == name)
                })?
                .CurrentBoundingRectangle()
                .ok()
        };
        let focus = bounds("Focus duration")?;
        let short = bounds("Short break")?;
        let long = bounds("Long break")?;
        let rounds = bounds("Long break interval")?;
        (focus.top == short.top
            && long.top == rounds.top
            && focus.bottom < long.top
            && focus.left == long.left
            && short.left == rounds.left
            && focus.right < short.left
            && rounds.right > rounds.left)
            .then_some(())
    })?;
    key(hwnd, 27)?;
    let free = wait("free focus tab", || segment(hwnd, "Free focus"))?;
    activate_control(hwnd, &free, false)?;
    wait("free focus form", || named(hwnd, "No focus sessions"))?;
    let rest = combo("Break mode").ok_or("break mode picker")?;
    activate_control(hwnd, &rest, true)?;
    let ratio = wait("proportional break option", || {
        segment(hwnd, "Proportional")
    })?;
    activate_control(hwnd, &ratio, false)?;
    wait("ratio editor", || named(hwnd, "Focus-to-break ratio"))?;
    desktop::wait_observed("compact break options align to the left", || unsafe {
        let fixed = segment(hwnd, "Fixed duration")
            .ok_or("missing fixed option")?
            .CurrentBoundingRectangle()
            .map_err(|e| e.to_string())?;
        let ratio = segment(hwnd, "Proportional")
            .ok_or("missing ratio option")?
            .CurrentBoundingRectangle()
            .map_err(|e| e.to_string())?;
        let elements = controls(hwnd).map_err(|e| e.to_string())?;
        let bounds = |kind, name: &str| {
            elements
                .iter()
                .find(|e| {
                    e.CurrentControlType().ok() == Some(kind)
                        && e.CurrentName().is_ok_and(|n| n == name)
                })
                .ok_or_else(|| format!("missing {name} ({kind:?})"))?
                .CurrentBoundingRectangle()
                .map_err(|e| e.to_string())
        };
        let group = bounds(UIA_GroupControlTypeId, "Break mode")?;
        let caption = bounds(UIA_TextControlTypeId, "Focus-to-break ratio")?;
        let input = bounds(UIA_EditControlTypeId, "Focus-to-break ratio")?;
        if (group.left - caption.left).abs() <= 1
            && ((fixed.left - group.left) - (group.right - ratio.right)).abs() <= 2
            && (fixed.right - ratio.left).abs() <= 1
            && group.right < input.right
            && fixed.top == ratio.top
        {
            Ok(())
        } else {
            Err(format!(
                "group={group:?}, fixed={fixed:?}, ratio={ratio:?}, caption={caption:?}, input={input:?}"
            ))
        }
    })?;
    key(hwnd, 27)?;
    wait("collapsed ratio", || {
        (value("Break mode")? == "5:1").then_some(())
    })?;
    super::classification_color::set(hwnd, "Name", "Reading")?;
    press(hwnd, "Create")?;
    click(hwnd, "Start ･ Reading")?;
    wait("running free focus", || {
        button(hwnd, "Finish focus session ･ Reading")
    })?;
    titlebar_shortcut(hwnd, "Focus ･ Reading")?;
    click(hwnd, "Pause ･ Reading")?;
    click(hwnd, "Edit ･ Reading")?;
    wait("editing free task keeps break settings", || {
        named(hwnd, "Edit free focus")?;
        (value("Break mode")? == "5:1").then_some(())
    })?;
    press(hwnd, "Save")?;
    click(hwnd, "Task details ･ Reading")?;
    wait("free task history", || button(hwnd, "Reset"))?;
    key(hwnd, 27)?;
    click(hwnd, "Delete ･ Reading")?;
    wait("free task removed", || named(hwnd, "No focus sessions"))?;
    let pomodoro = segment(hwnd, "Pomodoro").ok_or("Pomodoro tab")?;
    activate_control(hwnd, &pomodoro, false)?;
    wait("Pomodoro form restored", || {
        named(hwnd, "No Pomodoro tasks")
    })?;
    command(window(pid, w!("Patina Tray")).ok_or("tray")?, 2)?;
    assert!(wait("exit", || app.0.try_wait().ok().flatten())?.success());
    Ok(())
}

#[test]
#[ignore = "isolated Win32 desktop"]
fn mini_opens_the_selected_tool_and_keeps_dirty_settings() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    let _com = ComApartment::init()?;
    let root = tempfile::tempdir()?;
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    install_plugins(&profile)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async{
        let pool=patina_activity::open_database(&profile.join("patina.db")).await?;
        sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES ('language','en-US'),('show_tray_icon','0'),('tracking_paused','1')").execute(&pool).await?;
        let now=Utc::now().timestamp_millis();
        for (name,at) in [("Review",now+3_600_000),("Tomorrow",now+100_000_000)]{
            sqlx::query("INSERT INTO tool_reminders(label,scheduled_at,created_at,status) VALUES(?,?,?,'scheduled')").bind(name).bind(at).bind(now).execute(&pool).await?;
        }
        pool.close().await;Ok::<_,Error>(())
    })?;
    let mut app = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .arg("--mini")
            .env("PATINA_PROFILE_PARENT", root.path())
            .spawn()?,
    );
    let pid = app.0.id();
    let main = || children::find(pid, |p| window(p, w!("Patina")));
    let mini = wait("Mini", || {
        children::find(pid, |p| window(p, w!("Patina Mini")))
    })?;
    let pin = wait("Mini pin", || {
        controls(mini).ok()?.into_iter().find_map(|el| unsafe {
            el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .ok()
        })
    })?;
    if unsafe { pin.CurrentToggleState()? } == ToggleState_Off {
        unsafe {
            pin.Toggle()?;
        }
    }
    let shortcut = "Reminder ･ Review";
    assert!(main().is_none());
    press(mini, shortcut)?;
    let hwnd = wait("rebuilt main", main)?;
    wait("opened reminder panel", || button(hwnd, "Create"))?;
    choose_tool(hwnd, "Focus")?;
    activate_control(hwnd, &titlebar_shortcut(hwnd, shortcut)?, true)?;
    wait("title bar shortcut opens the reminder panel", || {
        selected_segment(hwnd, "Timed reminders")
    })?;
    assert!(button(mini, "Reminder ･ Tomorrow").is_none());
    click(hwnd, "Settings")?;
    let plus = wait("setting increment", || {
        controls(hwnd)
            .ok()?
            .into_iter()
            .filter_map(|el| unsafe { el.CurrentName().ok() })
            .map(|s| s.to_string())
            .find(|s| s.starts_with("+ "))
    })?;
    click(hwnd, &plus)?;
    unsafe {
        PostMessageW(
            Some(hwnd),
            WM_SYSKEYDOWN,
            WPARAM(0x73),
            LPARAM(1 | (1 << 29)),
        )?;
    }
    wait("Alt+F4 protects the settings draft", || {
        named(hwnd, "Discard changes")
    })?;
    key(hwnd, 0x1b)?;
    wait("Escape returns to settings", || {
        named(hwnd, "Discard changes").is_none().then_some(())
    })?;
    press(mini, shortcut)?;
    wait("unsaved edits confirmation", || named(hwnd, "Save changes"))?;
    click(hwnd, "Cancel")?;
    wait("settings preserved", || button(hwnd, &plus))?;
    press(mini, shortcut)?;
    wait("save prompt", || named(hwnd, "Save changes"))?;
    click(hwnd, "Save")?;
    wait("requested reminder restored", || button(hwnd, "Create"))?;
    click(hwnd, "Plugin management")?;
    remove_plugin(hwnd, "Reminder")?;
    wait("old shortcut withdrawn", || {
        button(mini, shortcut).is_none().then_some(())
    })?;
    remove_plugin(hwnd, "Focus")?;
    wait("both absent", || named(hwnd, "No plugins installed"))?;
    command(window(pid, w!("Patina Tray")).ok_or("tray")?, 2)?;
    assert!(wait("exit", || app.0.try_wait().ok().flatten())?.success());
    Ok(())
}

#[test]
#[ignore = "dedicated Windows session: file picker and native foreground focus"]
fn navigation_and_consent_keyboard() -> Result<(), Error> {
    patina_test_support::dedicated_session()?;
    let _com = ComApartment::init()?;
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let mut observed = std::collections::BTreeSet::new();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    for (locale, theme, compat) in [("en-US", "dark", false), ("zh-CN", "light", true)] {
        let root = tempfile::tempdir()?;
        let profile = root.path().join(patina::PROFILE_DIRECTORY);
        fs::create_dir(&profile)?;
        install_plugins(&profile)?;
        let local = patina_activity::Locale::from_tag(Some(locale));
        let tr = |k| patina_activity::text(local, k);
        rt.block_on(async{
            let pool=patina_activity::open_database(&profile.join("patina.db")).await?;
            sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES ('language',?),('theme_mode',?),('tracking_paused','1')")
                .bind(locale).bind(theme).execute(&pool).await?;pool.close().await;Ok::<_,Error>(())
        })?;
        let mut command_line = Command::new(env!("CARGO_BIN_EXE_patina"));
        command_line
            .env("PATINA_PROFILE_PARENT", root.path())
            .arg("--today");
        if compat {
            command_line.env("__COMPAT_LAYER", "DPIUNAWARE");
        }
        let mut host = TestChild(command_line.spawn()?);
        let pid = host.0.id();
        let hwnd = wait("main window", || {
            children::find(pid, |p| window(p, w!("Patina")))
        })?;
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        observed.insert(dpi);
        println!("Tool geometry: {locale} {theme} {dpi} DPI");
        if unsafe { GetForegroundWindow() } != hwnd {
            let tray = wait("tray", || window(pid, w!("Patina Tray")))?;
            command(tray, 4)?;
            wait("main window activated from tray", || {
                (unsafe { GetForegroundWindow() } == hwnd).then_some(())
            })?;
        }
        press(hwnd, &tr("tools.title"))?;
        wait("tools page opened", || button(hwnd, &tr("tools.manager")))?;
        click(hwnd, &tr("accessibility.sidebar.navigationLabels"))?;
        wait("navigation labels enabled", || unsafe {
            let toggle = button(hwnd, &tr("accessibility.sidebar.navigationLabels"))?
                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .ok()?;
            (toggle.CurrentToggleState().ok()? == ToggleState_On).then_some(())
        })?;
        let rect = |name: &str| -> Result<RECT, Error> {
            let el = wait(name, || button(hwnd, name))?;
            Ok(unsafe { el.CurrentBoundingRectangle()? })
        };
        let above = rect(&tr("mapping.title"))?;
        let tool = rect(&tr("tools.title"))?;
        let below = rect(&tr("settings.title"))?;
        assert!(above.bottom <= tool.top && tool.bottom <= below.top && tool.right > tool.left);
        unsafe {
            button(hwnd, &tr("mapping.title"))
                .ok_or("classification button")?
                .SetFocus()?;
        }
        wait("classification received focus", || {
            button(hwnd, &tr("mapping.title"))
                .filter(|e| unsafe { e.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool()) })
        })?;
        for target in ["tools.title", "settings.title"] {
            key(hwnd, 9)?;
            wait("sidebar tab order", || {
                button(hwnd, &tr(target))
                    .filter(|e| unsafe { e.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool()) })
            })
            .map_err(|e| {
                let focused = controls(hwnd)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|el| unsafe { el.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool()) })
                    .and_then(|el| unsafe { el.CurrentName().ok() });
                format!("{e}: expected {target}, focus {focused:?}")
            })?;
        }
        press(hwnd, &tr("tools.manager"))?;
        open_plugin_picker(hwnd, &tr("tools.browse"))?;
        let file_dialog = wait("file picker", || picker(hwnd))?;
        unsafe {
            PostMessageW(Some(file_dialog), WM_COMMAND, WPARAM(2), LPARAM(0))?;
        }
        wait("picker cancelled", || picker(hwnd).is_none().then_some(()))?;
        let invalid = root.path().join("invalid.zip");
        fs::write(&invalid, b"{}")?;
        open_plugin_picker(hwnd, &tr("tools.browse"))?;
        pick_file(hwnd, &invalid)?;
        wait("package error", || button(hwnd, &tr("common.retry")))?;
        press(hwnd, &tr("common.retry"))?;
        wait("manager recovered", || {
            button(hwnd, &tr("tools.browse"))
                .filter(|e| unsafe { e.CurrentIsEnabled().is_ok_and(|v| v.as_bool()) })
        })?;
        let actions = format!(
            "{} · {}",
            tr("tools.pluginActions"),
            tr("tools.pomodoroTitle")
        );
        let request_removal = || -> Result<(), Error> {
            press(hwnd, &actions)?;
            wait("plugin actions menu", || {
                uninstall_item(hwnd, &tr("tools.uninstall"))
            })?;
            key(hwnd, 35)?; // End selects the last menu item.
            Ok(key(hwnd, 13)?)
        };
        request_removal()?;
        let cancel = wait("cancel", || button(hwnd, &tr("common.cancel")))?;
        unsafe {
            cancel.SetFocus()?;
        }
        key(hwnd, 27)?;
        wait("dismissed confirmation", || {
            button(hwnd, &tr("tools.uninstall")).is_none().then_some(())
        })?;
        wait("focus returned to the plugin menu button", || {
            button(hwnd, &actions)
                .filter(|e| unsafe { e.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool()) })
        })?;
        request_removal()?;
        press(hwnd, &tr("tools.uninstall"))?;
        wait("focus tool removed", || {
            button(hwnd, &actions).is_none().then_some(())
        })?;
        wait("focus after uninstall", || {
            button(hwnd, &tr("tools.browse"))
                .filter(|e| unsafe { e.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool()) })
        })?;
        command(window(pid, w!("Patina Tray")).ok_or("tray")?, 2)?;
        wait("exit", || host.0.try_wait().ok().flatten())?;
    }
    assert!(observed.len() >= 2, "DPI values {observed:?}");
    Ok(())
}

fn pick_file(hwnd: HWND, path: &Path) -> Result<(), Error> {
    let dialog = wait("tool file picker", || picker(hwnd))?;
    let edit = wait("file name field", || {
        controls(dialog).ok()?.into_iter().find(|el| unsafe {
            el.CurrentControlType().ok() == Some(UIA_EditControlTypeId)
                && el.CurrentAutomationId().is_ok_and(|id| id == "1148")
        })
    })?;
    let value: IUIAutomationValuePattern =
        unsafe { edit.GetCurrentPattern(UIA_ValuePatternId)?.cast()? };
    unsafe {
        edit.SetFocus()?;
        value.SetValue(&BSTR::from(
            path.to_str().ok_or("non-Unicode fixture path")?,
        ))?;
    }
    let name = path.to_str().ok_or("invalid fixture path")?;
    let ok = unsafe { GetDlgItem(Some(dialog), 1)? };
    wait("file picker closed", || {
        if picker(hwnd).is_none() {
            return Some(());
        }
        unsafe {
            if !value.CurrentValue().is_ok_and(|v| v == name) {
                value.SetValue(&BSTR::from(name)).ok()?;
            }
            PostMessageW(Some(dialog), WM_COMMAND, WPARAM(1), LPARAM(ok.0 as isize)).ok()?;
        }
        None
    })
}

#[test]
#[ignore = "isolated Win32 desktop"]
fn bundled_tools_can_be_removed_independently() -> Result<(), Error> {
    let Some((_com, root)) = page_workspace()? else {
        return Ok(());
    };
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    install_plugins(&profile)?;
    let db = profile.join("patina.db");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async {
        let pool=patina_activity::open_database(&db).await?;
        sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES ('language','en-US'),('show_tray_icon','0'),('tracking_paused','1')")
            .execute(&pool).await?;
        pool.close().await;
        Ok::<_,Error>(())
    })?;
    let launch = || -> Result<_, Error> {
        let app = TestChild(
            Command::new(env!("CARGO_BIN_EXE_patina"))
                .env("PATINA_PROFILE_PARENT", root.path())
                .arg("--today")
                .spawn()?,
        );
        let pid = app.0.id();
        let hwnd = wait("main window", || {
            children::find(pid, |p| window(p, w!("Patina")))
        })?;
        click(hwnd, "Plugins")?;
        Ok((app, hwnd, pid))
    };
    let quit = |mut app: TestChild, pid| -> Result<(), Error> {
        command(window(pid, w!("Patina Tray")).ok_or("no tray")?, 2)?;
        assert!(wait("exit", || app.0.try_wait().ok().flatten())?.success());
        Ok(())
    };
    let (app, hwnd, pid) = launch()?;
    choose_tool(hwnd, "Focus")?;
    wait("initial focus form", || named(hwnd, "No Pomodoro tasks"))?;
    click(hwnd, "Create")?;
    click(hwnd, "Start ･ Pomodoro task")?;
    wait("running focus", || button(hwnd, "Pause ･ Pomodoro task"))?;
    choose_tool(hwnd, "Reminder")?;
    wait("initial reminder form", || named(hwnd, "No reminders"))?;
    click(hwnd, "Create")?;
    wait("scheduled", || button(hwnd, "Pause ･ Time is up"))?;
    click(hwnd, "Plugin management")?;
    request_removal(hwnd, "Reminder")?;
    click(hwnd, "Cancel")?;
    click(hwnd, "Close")?;
    wait("cancel kept the scheduled reminder", || {
        button(hwnd, "Pause ･ Time is up")
    })?;
    click(hwnd, "Plugin management")?;
    remove_plugin(hwnd, "Reminder")?;
    wait("store lists only the remaining focus plugin", || {
        button(hwnd, "More actions · Focus")?;
        button(hwnd, "More actions · Reminder")
            .is_none()
            .then_some(())
    })?;
    assert!(button(hwnd, "Reinstall ･ Reminder").is_none());
    click(hwnd, "Close")?;
    wait("focus still running", || {
        button(hwnd, "Pause ･ Pomodoro task")
    })?;
    assert!(plugin_selector(hwnd).is_none());
    click(hwnd, "Plugin management")?;
    remove_plugin(hwnd, "Focus")?;
    let check_empty_store = |hwnd| -> Result<(), Error> {
        wait("empty plugin store", || {
            button(hwnd, "Browse")?;
            named(hwnd, "No plugins installed")
        })?;
        assert!(button(hwnd, "Install from file").is_none());
        for name in ["Focus", "Reminder"] {
            assert!(named(hwnd, name).is_none());
            assert!(button(hwnd, &format!("Reinstall ･ {name}")).is_none());
        }
        Ok(())
    };
    check_empty_store(hwnd)?;
    quit(app, pid)?;
    let (app, hwnd, pid) = launch()?;
    wait("removals survived restart", || {
        named(hwnd, "No plugins installed")
    })?;
    assert!(plugin_selector(hwnd).is_none());
    wait("empty page offers the market", || {
        button(hwnd, "Browse plugin market")
    })?;
    click(hwnd, "Plugin management")?;
    check_empty_store(hwnd)?;
    quit(app, pid)?;
    rt.block_on(async {
        let pool = patina_activity::open_database(&db).await?;
        let focus: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tool_pomodoro_runs")
            .fetch_one(&pool)
            .await?;
        let reminder: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tool_reminders")
            .fetch_one(&pool)
            .await?;
        assert_eq!((focus, reminder), (0, 0));
        let spans: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM focus_history_spans")
            .fetch_one(&pool)
            .await?;
        assert_eq!(spans, 0);
        pool.close().await;
        Ok::<_, Error>(())
    })
}

#[test]
#[ignore = "dedicated Windows session: passive notification foreground"]
fn timed_reminder_survives_window_release() -> Result<(), Error> {
    patina_test_support::dedicated_session()?;
    verify_reminder_delivery(false)
}

#[test]
#[ignore = "isolated Win32 desktop"]
fn separate_reminder_survives_window_release() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    verify_reminder_delivery(false)
}

#[test]
#[ignore = "isolated Win32 desktop"]
fn in_window_reminder_uses_the_selected_delivery() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    verify_reminder_delivery(true)
}

fn verify_notice_hover(hwnd: HWND, footer: &str) -> Result<RECT, Error> {
    let rect = || unsafe {
        let mut bounds = RECT::default();
        GetWindowRect(hwnd, &mut bounds).ok()?;
        Some(bounds)
    };
    let control = wait(footer, || button(hwnd, footer))
        .map_err(|e| format!("{e}; notification {:?}, nodes {:?}", rect(), names(hwnd)))?;
    let bounds = wait("notification fitted around visible actions", || {
        let outer = rect()?;
        let action = unsafe { control.CurrentBoundingRectangle().ok()? };
        let mut client = RECT::default();
        let mut origin = windows::Win32::Foundation::POINT::default();
        unsafe {
            GetClientRect(hwnd, &mut client).ok()?;
            windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut origin)
                .ok()
                .ok()?;
        }
        let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.;
        let inset = (origin.y + client.bottom - action.bottom) as f32 / scale;
        ((12.0..=24.0).contains(&inset) && action.top > origin.y).then_some(outer)
    })
    .map_err(|e| {
        format!("{e}; notification {:?}, footer {:?}", rect(), unsafe {
            control.CurrentBoundingRectangle()
        })
    })?;
    let position = client_center(hwnd, &control)?;
    for _ in 0..8 {
        for point in [position, LPARAM(0)] {
            unsafe {
                PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), point)?;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
            assert_eq!(rect(), Some(bounds), "hover changed notification geometry");
            let action = unsafe { control.CurrentBoundingRectangle()? };
            assert!(action.bottom <= bounds.bottom && action.top >= bounds.top);
        }
    }
    Ok(bounds)
}

fn verify_reminder_delivery(dialog: bool) -> Result<(), Error> {
    let _com = ComApartment::init()?;
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let root = tempfile::tempdir()?;
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    install_plugins(&profile)?;
    let db = profile.join("patina.db");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let pool = rt.block_on(patina_activity::open_database(&db))?;
    let deadline = Utc::now().timestamp_millis() + 12_000;
    rt.block_on(async{
        sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES ('language','en-US'),('show_tray_icon','0'),('tracking_paused','1'),('tools_notification_preferences',?)")
            .bind(serde_json::json!({"delivery":if dialog{"dialog"}else{"notification"},"sound":"none"}).to_string()).execute(&pool).await?;
        sqlx::query("INSERT INTO tool_reminders(label,scheduled_at,created_at,status) VALUES('Tray deadline',?,?,'scheduled')").bind(deadline).bind(deadline-60000).execute(&pool).await?;
        Ok::<_,Error>(())
    })?;
    let mut app = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .env("PATINA_PROFILE_PARENT", root.path())
            .arg("--today")
            .spawn()?,
    );
    let pid = app.0.id();
    let main = wait("main window", || {
        children::find(pid, |p| window(p, w!("Patina")))
    })?;
    press(main, "Close window")?;
    wait("main released before expiry", || {
        children::find(pid, |p| window(p, w!("Patina")))
            .is_none()
            .then_some(())
    })?;
    let notice = wait("assigned expiry notification", || {
        children::find(pid, |p| {
            window(
                p,
                if dialog {
                    w!("Patina")
                } else {
                    w!("Patina ･ Plugins")
                },
            )
        })
    })?;
    wait("correct notification", || named(notice, "Tray deadline"))?;
    if dialog {
        assert!(children::find(pid, |p| window(p, w!("Patina ･ Plugins"))).is_none());
    } else {
        assert_ne!(unsafe { GetForegroundWindow() }, notice);
        assert!(children::find(pid, |p| window(p, w!("Patina"))).is_none());
        use windows::Win32::Graphics::Dwm::{
            DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DwmGetWindowAttribute,
        };
        let mut border = 0u32;
        if unsafe {
            DwmGetWindowAttribute(
                notice,
                DWMWA_BORDER_COLOR,
                (&raw mut border).cast(),
                size_of_val(&border) as u32,
            )
        }
        .is_ok()
        {
            assert_eq!(
                border, DWMWA_COLOR_NONE,
                "native border duplicates the card border"
            );
        }
    }
    let first_bounds = if dialog {
        None
    } else {
        Some(verify_notice_hover(notice, "Mark complete")?)
    };
    click(notice, "Remind me later")?;
    let option = wait("snooze choices", || segment(notice, "In 15 min"))?;
    activate_control(notice, &option, false)?;
    wait("selected snooze", || selected_segment(notice, "In 15 min"))?;
    if let Some(first) = first_bounds {
        let second = verify_notice_hover(notice, "Confirm")?;
        assert!(second.top < first.top && second.bottom == first.bottom);
    }
    click(notice, "Cancel")?;
    if let Some(first) = first_bounds {
        assert_eq!(verify_notice_hover(notice, "Mark complete")?, first);
    }
    click(notice, "Mark complete")?;
    wait("notification released", || {
        if dialog {
            return named(notice, "Tray deadline").is_none().then_some(());
        }
        children::find(pid, |p| window(p, w!("Patina ･ Plugins")))
            .is_none()
            .then_some(())
    })?;
    let status: String = rt.block_on(
        sqlx::query_scalar("SELECT status FROM tool_reminders WHERE label='Tray deadline'")
            .fetch_one(&pool),
    )?;
    assert_eq!(status, "fired");
    command(window(pid, w!("Patina Tray")).ok_or("no tray")?, 2)?;
    assert!(wait("exit", || app.0.try_wait().ok().flatten())?.success());
    rt.block_on(pool.close());
    Ok(())
}

#[test]
#[ignore = "dedicated Windows session: tray resource samples and compiled counter package"]
fn tool_tray_resources() -> Result<(), Error> {
    patina_test_support::dedicated_session()?;
    use windows::Win32::System::Threading::{
        GetProcessHandleCount, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let _com = ComApartment::init()?;
    let root = tempfile::tempdir()?;
    let out = PathBuf::from(
        std::env::var_os("PATINA_TOOL_SAMPLES")
            .ok_or("Set PATINA_TOOL_SAMPLES to the run output directory")?,
    );
    let package = counter_package("PATINA_COUNTER_PACKAGE")?;
    fs::create_dir_all(&out)?;
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    install_plugins(&profile)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let pool = rt.block_on(patina_activity::open_database(&profile.join("patina.db")))?;
    rt.block_on(sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES ('language','en-US'),('tracking_paused','0')").execute(&pool))?;
    let exe = r"C:\fixture\fixture.exe";
    fs::write(
        root.path().join("native-probe-fixture.json"),
        serde_json::to_vec(&serde_json::json!({
        "foreground":{"hwnd":"0x42","root_owner_hwnd":"0x42","process_id":42,"window_class":"Fixture","title":"Fixture",
            "exe_name":"fixture.exe","process_path":exe,"is_afk":false,"idle_time_ms":0},"names":{(exe):"Fixture"}}))?,
    )?;
    let mut app = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .env("PATINA_PROFILE_PARENT", root.path())
            .env("PATINA_E2E_DATA_ROOT", root.path())
            .env("PATINA_E2E", "1")
            .env("PATINA_E2E_NATIVE_FIXTURE", "1")
            .spawn()?,
    );
    let pid = app.0.id();
    let tray = wait("tray", || window(pid, w!("Patina Tray")))?;
    let recording = || {
        rt.block_on(sqlx::query_as::<_,(i64,i64)>("SELECT s.id,CAST(t.value AS INTEGER) FROM sessions s JOIN settings t ON t.key='__tracker_last_successful_sample_ms' WHERE s.exe_name='fixture.exe' AND s.end_time IS NULL").fetch_optional(&pool)).ok().flatten()
    };
    wait("fixture activity", recording)?;
    let measure = |name: &str| -> Result<(), Error> {
        let before = recording().ok_or("recording stopped")?;
        sample(&Some(out.clone()), pid, name)?;
        let after = recording().ok_or("recording stopped")?;
        assert_eq!(after.0, before.0);
        assert!(after.1 > before.1);
        let mut processes = children::children(pid)?;
        processes.push(pid);
        let mut handles = 0;
        for p in processes {
            unsafe {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p) {
                    let mut n = 0;
                    let result = GetProcessHandleCount(h, &mut n);
                    let _ = windows::Win32::Foundation::CloseHandle(h);
                    result?;
                    handles += n;
                }
            }
        }
        fs::write(
            out.join(format!("{name}-activity.json")),
            serde_json::to_vec(
                &serde_json::json!({"before":before,"after":after,"handles":handles}),
            )?,
        )?;
        Ok(())
    };
    let open = || -> Result<_, Error> {
        command(tray, 4)?;
        let hwnd = wait("main", || children::find(pid, |p| window(p, w!("Patina"))))?;
        click(hwnd, "Plugins")?;
        wait("tools loaded", || {
            button(hwnd, "Plugin management")
                .filter(|el| unsafe { el.CurrentIsEnabled().is_ok_and(|b| b.as_bool()) })
        })?;
        Ok(hwnd)
    };
    let close = |hwnd| -> Result<(), Error> {
        click(hwnd, "Close window")?;
        wait("renderer exited", || {
            children::find(pid, |p| window(p, w!("Patina")))
                .is_none()
                .then_some(())
        })?;
        Ok(())
    };
    measure("idle")?;
    let hwnd = open()?;
    choose_tool(hwnd, "Focus")?;
    press(hwnd, "Create")?;
    click(hwnd, "Start ･ Pomodoro task")?;
    wait("running", || button(hwnd, "Pause ･ Pomodoro task"))?;
    close(hwnd)?;
    measure("timing")?;
    let hwnd = open()?;
    click(hwnd, "Plugin management")?;
    for name in ["Focus", "Reminder"] {
        remove_plugin(hwnd, name)?;
    }
    click(hwnd, "Close")?;
    close(hwnd)?;
    measure("empty")?;
    let hwnd = open()?;
    click(hwnd, "Plugin management")?;
    for _ in 0..5 {
        install_from_file(hwnd, &package)?;
        wait("installed counter", || button(hwnd, "Add one"))?;
        click(hwnd, "Plugin management")?;
        remove_plugin(hwnd, "Counter")?;
        wait("counter removed", || named(hwnd, "No plugins installed"))?;
    }
    click(hwnd, "Close")?;
    close(hwnd)?;
    measure("cycled")?;
    command(tray, 2)?;
    assert!(wait("exit", || app.0.try_wait().ok().flatten())?.success());
    rt.block_on(pool.close());
    Ok(())
}

#[test]
#[ignore = "isolated Win32 desktop and one-minute timer"]
fn focus_completes_in_tray_and_starts_break_from_notice() -> Result<(), Error> {
    let Some((_com, root)) = page_workspace()? else {
        return Ok(());
    };
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    install_plugins(&profile)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let pool = rt.block_on(patina_activity::open_database(&profile.join("patina.db")))?;
    rt.block_on(sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES ('language','en-US'),('show_tray_icon','0'),('tracking_paused','1'),('tools_notification_preferences','{\"delivery\":\"notification\",\"sound\":\"none\"}')").execute(&pool))?;
    let mut app = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .env("PATINA_PROFILE_PARENT", root.path())
            .arg("--today")
            .spawn()?,
    );
    let pid = app.0.id();
    let main = || children::find(pid, |p| window(p, w!("Patina")));
    let hwnd = wait("main", main)?;
    click(hwnd, "Plugins")?;
    choose_tool(hwnd, "Focus")?;
    let timing = wait("timer settings", || {
        controls(hwnd).ok()?.into_iter().find(|e| unsafe {
            e.CurrentControlType().ok() == Some(UIA_ComboBoxControlTypeId)
                && e.CurrentName().is_ok_and(|n| n == "Timer settings")
        })
    })?;
    activate_control(hwnd, &timing, true)?;
    wait("focus duration set to one minute", || {
        let field = controls(hwnd).ok()?.into_iter().find_map(|e| unsafe {
            if e.CurrentControlType().ok()? != UIA_EditControlTypeId
                || e.CurrentName().ok()? != "Focus duration"
            {
                return None;
            }
            e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()
        })?;
        unsafe {
            if field.CurrentValue().ok()? == "1" {
                return Some(());
            }
            field.SetValue(&BSTR::from("1")).ok()?;
        }
        None
    })?;
    key(hwnd, 27)?;
    press(hwnd, "Create")?;
    click(hwnd, "Start ･ Pomodoro task")?;
    wait("running timer", || button(hwnd, "Pause ･ Pomodoro task"))?;
    press(hwnd, "Close window")?;
    wait("main released", || main().is_none().then_some(()))?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(80);
    let notice = loop {
        if let Some(h) = children::find(pid, |p| window(p, w!("Patina ･ Plugins"))) {
            break h;
        }
        if std::time::Instant::now() > until {
            return Err("No notification for elapsed focus session".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    };
    assert!(main().is_none());
    click(notice, "Start break").map_err(|e| format!("Start break in notification: {e}"))?;
    wait("focus notification dismissed", || {
        children::find(pid, |p| window(p, w!("Patina ･ Plugins")))
            .is_none()
            .then_some(())
    })?;
    let tray = window(pid, w!("Patina Tray")).ok_or("tray")?;
    command(tray, 4)?;
    let hwnd = wait("main rebuilt", main)?;
    press(hwnd, "Plugins")?;
    wait("break running", || button(hwnd, "Pause ･ Pomodoro task"))?;
    let state: (String, String, i64) = rt.block_on(
        sqlx::query_as("SELECT status,phase,completed_focus_count FROM tool_pomodoro_runs")
            .fetch_one(&pool),
    )?;
    assert_eq!(state, ("running".into(), "short_break".into(), 1));
    command(tray, 2)?;
    assert!(wait("exit", || app.0.try_wait().ok().flatten())?.success());
    rt.block_on(pool.close());
    Ok(())
}

#[test]
#[ignore = "isolated Win32 desktop and native ZIP picker"]
fn restore_removed_plugins_from_signed_zip() -> Result<(), Error> {
    let Some((_com, root)) = page_workspace()? else {
        return Ok(());
    };
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    let packages = [
        ("reminders", "Reminder", "提醒.zip"),
        ("focus", "Focus", "专注.zip"),
    ];
    let supplied = std::env::var_os("PATINA_TEST_PLUGIN_ZIPS").map(PathBuf::from);
    let zip_dir = supplied.as_deref().unwrap_or(root.path());
    // Removals retain the original publisher. Seed these temporary profiles with
    // the same verified packages the file picker will restore.
    let mut host = patina_plugin_host::Host::open(profile.join("tools"))?;
    for (folder, _, file) in packages {
        let zip = zip_dir.join(file);
        let publisher = if supplied.is_some() {
            patina_plugin_host::OFFICIAL_PUBLISHER
        } else {
            test_fixtures::package(folder)?.write_zip(fs::File::create(&zip)?)?;
            test_fixtures::publisher()
        };
        let (package, _) = patina_plugin_host::Package::read_verified(&zip)?;
        assert_eq!(package.manifest.id, format!("patina.{folder}"));
        assert_eq!(package.publisher, publisher);
        host.seed(package, "en-US")?;
    }
    drop(host);
    seed(&profile.join("patina.db"))?;
    let mut app = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .arg("--today")
            .env("PATINA_PROFILE_PARENT", root.path())
            .spawn()?,
    );
    let pid = app.0.id();
    let hwnd = wait("main", || children::find(pid, |p| window(p, w!("Patina"))))?;
    click(hwnd, "Plugins")?;
    for (_, title, file) in packages {
        let zip = zip_dir.join(file);
        click(hwnd, "Plugin management")?;
        remove_plugin(hwnd, title)?;
        install_from_file(hwnd, &zip)?;
        choose_tool(hwnd, title)?;
        wait("restored plugin page", || button(hwnd, "Create"))?;
    }
    command(window(pid, w!("Patina Tray")).ok_or("missing tray")?, 2)?;
    assert!(wait("exit", || app.0.try_wait().ok().flatten())?.success());
    let plugins = patina_plugin_host::Host::open(profile.join("tools"))?.list();
    assert_eq!(plugins.len(), 2);
    Ok(())
}

fn counter_package(name: &str) -> Result<PathBuf, Error> {
    Ok(std::path::absolute(PathBuf::from(
        std::env::var_os(name).ok_or_else(|| format!("Missing counter package in {name}"))?,
    ))?)
}

fn open_plugin_picker(hwnd: HWND, browse: &str) -> Result<(), Error> {
    let trigger = wait("plugin manager ready", || {
        button(hwnd, browse).filter(|e| unsafe { e.CurrentIsEnabled().is_ok_and(|v| v.as_bool()) })
    })?;
    unsafe {
        trigger.SetFocus()?;
    }
    key(hwnd, 0x2D)?; // Insert
    Ok(())
}

fn install_from_file(hwnd: HWND, path: &Path) -> Result<(), Error> {
    open_plugin_picker(hwnd, "Browse")?;
    pick_file(hwnd, path)?;
    click(hwnd, "Install")?;
    wait("install dialog dismissed", || {
        button(hwnd, "Install").is_none().then_some(())
    })?;
    click(hwnd, "Close")
}

#[test]
#[ignore = "isolated Win32 desktop and compiled counter packages"]
fn install_update_uninstall_counter() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    let original = counter_package("PATINA_COUNTER_PACKAGE")?;
    let name = patina_plugin_host::Package::read_verified(&original)?
        .0
        .manifest
        .name;
    let _com = ComApartment::init()?;
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let root = tempfile::tempdir()?;
    let profile = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&profile)?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let pool = patina_activity::open_database(&profile.join("patina.db")).await?;
        sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES ('language','en-US'),('show_tray_icon','0'),('tracking_paused','1')").execute(&pool).await?;
        pool.close().await;
        Ok::<_, Error>(())
    })?;
    let mut host = TestChild(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .env("PATINA_PROFILE_PARENT", root.path())
            .env_remove("PATINA_DEV_SESSION")
            .arg("--today")
            .spawn()?,
    );
    let pid = host.0.id();
    let hwnd = wait("Today", || children::find(pid, |p| window(p, w!("Patina"))))?;
    click(hwnd, "Plugins")?;
    wait("new profile has no installed plugins", || {
        named(hwnd, "No plugins installed")
    })?;
    click(hwnd, "Plugin management")?;
    install_from_file(hwnd, &original)?;
    wait("first installed plugin opens", || button(hwnd, "Add one"))?;
    assert!(named(hwnd, "Switch plugin").is_none());
    click(hwnd, "Add one")?;
    wait("counter after click", || named(hwnd, "1"))?;
    press(hwnd, "Add one")?;
    wait("counter after keyboard", || named(hwnd, "2"))?;
    click(hwnd, "Today")?;
    wait("Today after leaving the counter", || {
        named(hwnd, "Top Apps")
    })?;
    click(hwnd, "Plugins")?;
    wait("counter panel and saved value", || {
        named(hwnd, &name)?;
        button(hwnd, "Add one")?;
        named(hwnd, "2")
    })?;
    click(hwnd, "Plugin management")?;
    install_from_file(hwnd, &counter_package("PATINA_COUNTER_UPDATE")?)?;
    press(hwnd, "Increment")?;
    wait("updated counter", || named(hwnd, "3"))?;
    click(hwnd, "Plugin management")?;
    remove_plugin(hwnd, &name)?;
    command(window(pid, w!("Patina Tray")).ok_or("missing tray")?, 2)?;
    assert!(wait("exit", || host.0.try_wait().ok().flatten())?.success());
    let registry = profile.join("tools");
    assert!(registry.join("tools.json").is_file());
    let reopened = patina_plugin_host::Host::open(registry)?;
    assert!(reopened.list().is_empty());
    Ok(())
}

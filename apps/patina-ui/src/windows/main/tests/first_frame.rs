use super::*;
use crate::test_support::fixtures::{RANKING_ICON_PNG, history_day, today_summary};
use futures::FutureExt;
use gpui_kit::AsyncApp;
use patina_activity_model::{ClassificationRules, Trends};
use patina_desktop_protocol::{MainNavigation, RequestError};
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

#[test]
#[ignore = "isolated Win32 desktop with the native renderer"]
fn restored_windows_wait_for_page_content() -> Result<(), Box<dyn std::error::Error>> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    crate::windows::placement::enable_monitor_dpi()?;
    let (tx, rx) = std::sync::mpsc::channel();
    gpui_kit::application()
        .with_quit_mode(gpui_kit::QuitMode::Explicit)
        .with_assets(quietpro::QuietProAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.spawn(async move |cx| {
                let result = std::panic::AssertUnwindSafe(check_pages(cx))
                    .catch_unwind()
                    .await;
                tx.send(result).unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    match rx.recv()? {
        Ok(result) => result?,
        Err(panic) => std::panic::resume_unwind(panic),
    }
    Ok(())
}

async fn check_pages(cx: &mut AsyncApp) -> Result<(), String> {
    for (section, control) in [
        (Section::Today, "app-editor.exe"),
        (Section::History, "history-overview"),
        (Section::Data, "open-range"),
        (Section::Classification, "manage-categories"),
        (Section::Tools, "tool-panel"),
        (Section::Settings, "settings-scroll"),
        (Section::About, "about-update-card"),
        (Section::Today, "retry"),
    ] {
        let (client, requests) = crate::client::Client::test_connection();
        client.navigation.set(MainNavigation {
            section,
            hourly_by_category: true,
            ..Default::default()
        });
        let (handle, _) = cx
            .update(|cx| MainWindow::open(cx, client.clone()))
            .map_err(|e| e.to_string())?;
        let hwnd = handle
            .update(cx, |_, win, _| crate::windows::placement::hwnd(win))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let visible = || unsafe { IsWindowVisible(hwnd).as_bool() };
        if visible() {
            return Err(format!("{section:?} was visible before its first reply"));
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while !visible() {
            if Instant::now() > deadline {
                return Err(format!("{section:?} was never revealed"));
            }
            for message in requests.try_iter() {
                let FromWindow::Request(id, request) = message else {
                    continue;
                };
                let reply = match *request {
                    WindowRequest::Today if control != "retry" => Reply::Today(today_summary()),
                    WindowRequest::Icons(_) => {
                        Reply::Icons(vec![("editor.exe".into(), RANKING_ICON_PNG.into())])
                    }
                    WindowRequest::HistoryModes(None) => Reply::HistoryModes(([0; 2], false)),
                    WindowRequest::HistoryZoom(None) => Reply::Zoom(4.),
                    WindowRequest::History { day, .. } => Reply::History(history_day(day)),
                    WindowRequest::Rules => Reply::Rules(ClassificationRules {
                        web_enabled: false,
                        web_mode: false,
                        websites: Default::default(),
                        titles_enabled: true,
                        category_default_colors: Default::default(),
                        category_color_overrides: Default::default(),
                        apps: vec![],
                        app_links: Default::default(),
                        categories: vec![],
                        category_colors: Default::default(),
                    }),
                    WindowRequest::Trends(..) => Reply::Trends(Trends {
                        days: vec![],
                        earliest: None,
                        series: vec![],
                    }),
                    WindowRequest::Tools(_) => Reply::Tools((vec![], false, None)),
                    WindowRequest::Preferences => Reply::Preferences(super::preferences()),
                    WindowRequest::LoginStatus => {
                        Reply::Login(patina_desktop_protocol::LoginStatus::Registered)
                    }
                    WindowRequest::Storage(patina_activity_model::StorageRequest::Info) => {
                        super::storage_info()
                    }
                    WindowRequest::Update(_) => Reply::Update(Snapshot::idle("1.0.0")),
                    _ => {
                        client.test_reject(id, RequestError::Busy);
                        continue;
                    }
                };
                client.test_answer(id, reply);
            }
            cx.background_executor()
                .timer(Duration::from_millis(2))
                .await;
        }
        handle
            .update(cx, |_, win, _| {
                // Inspect the scene the window already drew. A forced redraw could hide an empty first frame.
                if win.try_find(control).is_none() {
                    return Err(format!("{section:?} was revealed without {control}"));
                }
                if control == "app-editor.exe" {
                    let frame = win.render_to_image().map_err(|err| err.to_string())?;
                    let center = win.find(control).bounds().center();
                    let pixel =
                        |v: gpui_kit::Pixels| (f32::from(v) * win.scale_factor()).round() as u32;
                    for (offset, expected) in [(-6., [36, 82, 140, 255]), (6., [218, 49, 132, 255])]
                    {
                        let actual = frame
                            .get_pixel(pixel(center.x + gpui_kit::px(offset)), pixel(center.y))
                            .0;
                        if actual != expected {
                            return Err(format!(
                                "Expected ranking icon pixels {expected:?}, got {actual:?}"
                            ));
                        }
                    }
                    if win.try_find("chart-mode").is_none()
                        || win.try_find(("hour", 12usize)).is_none()
                    {
                        return Err("Today was revealed without the activity chart".into());
                    }
                    for id in ["today-focus-panel", "today-activity-panel"] {
                        let bounds = win.find(id).bounds();
                        let blue_pixels = (pixel(bounds.top())..pixel(bounds.bottom()))
                            .flat_map(|y| {
                                (pixel(bounds.left())..pixel(bounds.right())).map(move |x| (x, y))
                            })
                            .filter(|&(x, y)| {
                                let [r, g, b, _] = frame.get_pixel(x, y).0;
                                g > r && b.saturating_sub(r) > 40
                            })
                            .count();
                        if blue_pixels < 80 {
                            return Err(format!(
                                "{id} was revealed without the fixture category color"
                            ));
                        }
                    }
                }
                if section == Section::Settings
                    && win.find("settings.launchAtLoginLabel").checked() != Some(true)
                {
                    return Err("Settings was revealed without the saved login state".into());
                }
                win.remove_window();
                Ok(())
            })
            .map_err(|e| e.to_string())??;
    }
    Ok(())
}

use super::{AppUsage, DaySummary, Locale, TodaySnapshot};
use crate::test_support::click_and_settle;
use crate::{client::Client, windows::main::MainWindow};
use gpui_kit::{
    AppContext, TestAppContext, px,
    test::{ClickOptions, TestWindowExt},
};
use patina_activity_model::HistoryDay;
use patina_desktop_protocol::{FromWindow, Reply, RequestError, WindowRequest};
use std::{collections::HashMap, sync::mpsc::Receiver, time::Duration};

mod category_menu;

#[gpui_kit::test]
fn ranking_scrollbar_uses_the_panel_inset_and_scrolls_only_app_rows(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut short_bounds = None;
    for count in [1, 16] {
        let (client, requests) = Client::test_connection();
        let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        cx.run_until_parked();
        let mut data = summary();
        for index in 1..count {
            data.apps.push(AppUsage {
                key: format!("editor-{index}.exe"),
                name: format!("Editor {index}"),
                ..summary().apps.pop().unwrap()
            });
        }
        data.total_duration_ms = data.apps.iter().map(|app| app.duration_ms).sum();
        let read = next_request(&requests, |r| matches!(r, WindowRequest::Today));
        client.test_answer(read, Reply::Today(data));
        cx.run_until_parked();
        let icons = next_request(&requests, |r| matches!(r, WindowRequest::Icons(_)));
        client.test_answer(icons, Reply::Icons(vec![]));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let viewport = win.find("apps").bounds();
            let panel = win.find("today-ranking-panel").bounds();
            assert_eq!(
                viewport.left() - panel.left(),
                panel.right() - viewport.right()
            );
            assert!(!cx.should_auto_hide_scrollbars());
            assert_eq!(win.try_find("scrollbar-thumb").is_some(), count > 1);
            win.hover("today-ranking-scrollbar", cx);
            if count == 1 {
                assert!(win.try_find("scrollbar-thumb").is_none());
                short_bounds = Some(viewport);
            } else {
                assert_eq!(Some(viewport), short_bounds);
                let gutter = win.find("today-ranking-scrollbar").bounds();
                assert_eq!(gutter.left(), viewport.right());
                assert_eq!(gutter.top(), viewport.top());
                assert_eq!(gutter.bottom(), viewport.bottom());
                let second = win.find("app-editor-1.exe").bounds();
                win.click("scrollbar-down", cx);
                let after = win.find("app-editor-1.exe").bounds();
                assert_eq!(second.top() - after.top(), px(64. + quietpro::APP_CARD_GAP));
                assert_eq!(win.find("apps").bounds(), viewport);
                assert_eq!(win.find("today-ranking-panel").bounds(), panel);
            }
        })
        .unwrap();
        if count > 1 {
            for scale in [1., 1.25, 1.5] {
                cx.simulate_window_scale_factor_change(handle, scale);
                cx.update_window(handle, |_, win, cx| {
                    win.render_frame(cx);
                    assert_eq!(win.scale_factor(), scale);
                    let bounds = |id| win.find(id).bounds().scale(scale).map(|p| p.round());
                    let list = bounds("apps");
                    let up = bounds("scrollbar-up");
                    let down = bounds("scrollbar-down");
                    let side = px(16.).scale(scale);
                    assert_eq!(up.size, gpui_kit::size(side, side), "scale {scale}");
                    assert_eq!(down.size, up.size, "scale {scale}");
                    assert_eq!(up.top(), list.top(), "scale {scale}");
                    assert_eq!(down.bottom(), list.bottom(), "scale {scale}");
                })
                .unwrap();
            }
        }
    }
}

fn next_request(requests: &Receiver<FromWindow>, matches: fn(&WindowRequest) -> bool) -> u64 {
    requests
        .try_iter()
        .find_map(|msg| match msg {
            FromWindow::Request(id, req) if matches(&req) => Some(id),
            _ => None,
        })
        .expect("expected page request")
}

fn summary() -> DaySummary {
    let tomorrow = chrono::Local::now().date_naive().succ_opt().unwrap();
    let end = tomorrow
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_local_timezone(chrono::Local)
        .earliest()
        .unwrap()
        .timestamp_millis();
    DaySummary {
        day_end_ms: end,
        apps: vec![AppUsage {
            key: "editor.exe".into(),
            name: "Editor".into(),
            category: "other".into(),
            color: 0x4285aa,
            custom_color: None,
            anonymous: false,
            hourly_duration_ms: [0; 24],
            duration_ms: 60_000,
        }],
        categories: vec![],
        category_choices: vec![],
        total_duration_ms: 60_000,
        yesterday_duration_ms: 0,
        refresh_seconds: 60,
    }
}

pub(crate) fn answer_empty_today(
    cx: &mut TestAppContext,
    client: &Client,
    requests: &Receiver<FromWindow>,
) {
    cx.run_until_parked();
    let id = next_request(requests, |r| matches!(r, WindowRequest::Today));
    let mut empty = summary();
    empty.apps.clear();
    empty.total_duration_ms = 0;
    client.test_answer(id, Reply::Today(empty));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn navigation_waits_for_today_content_and_presents_cached_cards_immediately(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    let request = |matches| next_request(&requests, matches);
    let panels = |cx: &mut TestAppContext, has_app: bool| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.try_find("app-editor.exe").is_some(), has_app);
            [
                "today-focus-panel",
                "today-activity-panel",
                "today-ranking-panel",
            ]
            .map(|id| win.find(id).bounds())
        })
        .unwrap()
    };

    let leave_today = |cx: &mut TestAppContext| {
        click_and_settle(cx, handle, "about.title");
        let status = request(|r| matches!(r, WindowRequest::Update(_)));
        client.test_answer(
            status,
            Reply::Update(patina_updater::Snapshot::idle("1.0.0")),
        );
        cx.run_until_parked();
    };
    let still_on_about = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.find("about-update-card");
            assert!(win.try_find("today-ranking-panel").is_none());
        })
        .unwrap();
    };
    cx.run_until_parked();
    let first = request(|r| matches!(r, WindowRequest::Today));
    let cold = panels(cx, false);
    assert!(
        cold.iter()
            .all(|card| card.size.width > px(0.) && card.size.height > px(0.))
    );
    cx.executor().advance_clock(Duration::from_secs(2));
    assert_eq!(panels(cx, false), cold);
    leave_today(cx);
    click_and_settle(cx, handle, "dashboard.title");
    let today = request(|r| matches!(r, WindowRequest::Today));
    client.test_answer(first, Reply::Today(summary()));
    cx.run_until_parked();
    still_on_about(cx);
    client.test_answer(today, Reply::Today(summary()));
    cx.run_until_parked();
    let icons = request(|r| matches!(r, WindowRequest::Icons(keys) if keys == &["editor.exe"]));
    still_on_about(cx);
    drop(client.edit_app(
        "editor.exe".into(),
        patina_activity_model::AppEdit::Name("Editor".into()),
    ));
    client.test_answer(icons, Reply::Icons(vec![]));
    cx.run_until_parked();
    still_on_about(cx);
    let fresh = request(|r| matches!(r, WindowRequest::Today));
    let mut fresh_summary = summary();
    fresh_summary.apps[0].hourly_duration_ms[12] = 60_000;
    fresh_summary
        .categories
        .push(patina_activity_model::views::today::CategoryUsage {
            id: "other".into(),
            label: "Other".into(),
            color: 0x4285aa,
            hourly_duration_ms: fresh_summary.apps[0].hourly_duration_ms,
            duration_ms: 60_000,
        });
    client.test_answer(fresh, Reply::Today(fresh_summary));
    cx.run_until_parked();
    let icons = request(|r| matches!(r, WindowRequest::Icons(keys) if keys == &["editor.exe"]));
    let icon_png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCeoBAAGgAQNhYOe6AAAAAElFTkSuQmCC";
    client.test_answer(
        icons,
        Reply::Icons(vec![("editor.exe".into(), icon_png.into())]),
    );
    cx.run_until_parked();
    assert_eq!(panels(cx, true), cold);
    let original = cx
        .update_window(handle, |_, win, _| win.viewport_size())
        .unwrap();
    for (width, height, scale) in [(810., 540., 1.), (1080., 720., 1.25), (1600., 900., 1.5)] {
        cx.simulate_window_scale_factor_change(handle, scale);
        cx.simulate_window_resize(handle, gpui_kit::size(px(width), px(height)));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            crate::test_support::assert_hour_axis_fits(win);
        })
        .unwrap();
    }
    cx.simulate_window_scale_factor_change(handle, 1.);
    cx.simulate_window_resize(handle, original);
    cx.run_until_parked();
    if !client.navigation.get().hourly_by_category {
        click_and_settle(cx, handle, "chart-mode");
    }
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.hover(("hour", 12usize), cx);
        win.render_frame(cx);
        let tip = win.find("hour-tooltip").bounds();
        let bar = win.find(("hour", 12usize)).bounds();
        assert!(tip.top() >= bar.top() && tip.right() <= bar.left() + px(1.));
        assert!((bar.bottom() - tip.bottom() - px(4.)).abs() <= px(1.));
    })
    .unwrap();
    leave_today(cx);
    click_and_settle(cx, handle, "dashboard.title");
    let refresh = request(|r| matches!(r, WindowRequest::Today));
    assert_eq!(panels(cx, true), cold);
    client.test_reject(refresh, RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.find("app-editor.exe");
        win.find("retry");
    })
    .unwrap();
    click_and_settle(cx, handle, "retry");
    answer_empty_today(cx, &client, &requests);
    assert_eq!(panels(cx, false), cold);

    leave_today(cx);
    drop(client.edit_app(
        "editor.exe".into(),
        patina_activity_model::AppEdit::Name("Writer".into()),
    ));
    click_and_settle(cx, handle, "dashboard.title");
    let cancelled = request(|r| matches!(r, WindowRequest::Today));
    still_on_about(cx);
    click_and_settle(cx, handle, "about.title");
    client.test_answer(cancelled, Reply::Today(summary()));
    cx.run_until_parked();
    still_on_about(cx);
    click_and_settle(cx, handle, "dashboard.title");
    let failed = request(|r| matches!(r, WindowRequest::Today));
    client.test_reject(failed, RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.find("today-ranking-panel");
        win.click("retry", cx);
    })
    .unwrap();
    answer_empty_today(cx, &client, &requests);
    assert_eq!(panels(cx, false), cold);
}

#[test]
fn cached_summary_requires_the_same_day_language_and_unmodified_data() {
    let (client, _requests) = Client::test_connection();
    let mut snapshot = TodaySnapshot {
        summary: summary(),
        icons: HashMap::new(),
        locale: client.locale.get(),
        revision: client.activity_revision.get(),
    };
    assert!(snapshot.reusable(&client));
    let day_end = snapshot.summary.day_end_ms;
    snapshot.summary.day_end_ms = chrono::Local::now().timestamp_millis() - 1;
    assert!(!snapshot.reusable(&client));
    snapshot.summary.day_end_ms = day_end;
    client.locale.set(Locale::ZhCn);
    assert!(!snapshot.reusable(&client));
    client.locale.set(snapshot.locale);
    drop(client.edit_app(
        "editor.exe".into(),
        patina_activity_model::AppEdit::Name("Updated".into()),
    ));
    assert!(!snapshot.reusable(&client));
}

#[gpui_kit::test]
fn pressing_a_cold_day_reads_its_icons_once_and_only_reuses_current_success(
    cx: &mut TestAppContext,
) {
    use super::Today;
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let press = |cx: &mut TestAppContext| {
        let press = cx.update(|cx| Today::prepare_on_press(client.clone(), None, cx).unwrap());
        cx.run_until_parked();
        press
    };
    let today = chrono::Local::now().date_naive();
    let request = || next_request(&requests, |r| matches!(r, WindowRequest::Today));
    let no_page_reads = || {
        for message in requests.try_iter() {
            if let FromWindow::Request(_, req) = message {
                assert!(
                    !matches!(*req, WindowRequest::Today | WindowRequest::Icons(_)),
                    "unexpected {}",
                    serde_json::to_string(&req).unwrap()
                );
            }
        }
    };
    let cancelled = press(cx);
    let abandoned = request();
    drop(cancelled);
    cx.run_until_parked();
    client.test_answer(abandoned, Reply::Today(summary()));
    cx.run_until_parked();
    no_page_reads();

    let failed = press(cx);
    client.test_reject(request(), RequestError::Busy);
    cx.run_until_parked();
    assert!(
        cx.update(|cx| failed.commit(&client, today, |v| v.error.is_some(), cx))
            .is_none()
    );

    let expired = press(cx);
    let old = request();
    client
        .activity_revision
        .set(client.activity_revision.get() + 1);
    assert!(
        cx.update(|cx| expired.commit(&client, today, |v| v.error.is_some(), cx))
            .is_none()
    );
    client.test_answer(old, Reply::Today(summary()));
    cx.run_until_parked();
    no_page_reads();

    let ready = press(cx);
    client.test_answer(request(), Reply::Today(summary()));
    cx.run_until_parked();
    let icons = next_request(
        &requests,
        |r| matches!(r, WindowRequest::Icons(keys) if keys == &["editor.exe"]),
    );
    client.test_answer(icons, Reply::Icons(vec![]));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(65));
    let view = cx
        .update(|cx| ready.commit(&client, today, |v| v.error.is_some(), cx))
        .unwrap();
    let snapshot = cx.update(|cx| view.update(cx, |view, _| view.snapshot.take().unwrap()));
    assert_eq!(snapshot.summary.apps[0].key, "editor.exe");
    assert!(
        cx.update(|cx| Today::prepare_on_press(client.clone(), Some(&snapshot), cx))
            .is_none()
    );
    no_page_reads();
}

#[gpui_kit::test]
fn double_click_keeps_detail_geometry_through_read_retry_and_date_change(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    let request = |matches| next_request(&requests, matches);
    cx.run_until_parked();
    let data = summary();
    let end = data.day_end_ms;
    client.test_answer(
        request(|r| matches!(r, WindowRequest::Today)),
        Reply::Today(data),
    );
    cx.run_until_parked();
    client.test_answer(
        request(|r| matches!(r, WindowRequest::Icons(_))),
        Reply::Icons(vec![]),
    );
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.click_with_options("app-editor.exe", ClickOptions::default().with_count(2), cx);
    })
    .unwrap();
    let bounds = |cx: &mut TestAppContext, ready: bool| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.try_find("zoom-more").is_some(), ready);
            [
                "app-detail-popup",
                "close-detail",
                "date-picker",
                "detail-timeline-track",
                "detail-record-list",
            ]
            .map(|id| win.find(id).bounds())
        })
        .unwrap()
    };
    let initial = bounds(cx, false);
    assert!(initial[4].size.height > px(0.));
    cx.run_until_parked();
    client.test_answer(
        request(|r| matches!(r, WindowRequest::HistoryModes(None))),
        Reply::HistoryModes(([0; 2], false)),
    );
    cx.run_until_parked();
    client.test_answer(
        request(|r| matches!(r, WindowRequest::DetailZoom(None))),
        Reply::Zoom(24.),
    );
    cx.run_until_parked();
    let read = request(
        |r| matches!(r, WindowRequest::History {app: Some(key), ..} if key == "editor.exe"),
    );
    cx.executor().advance_clock(Duration::from_secs(2));
    assert_eq!(bounds(cx, false), initial);
    client.test_reject(read, RequestError::Busy);
    cx.run_until_parked();
    assert_eq!(bounds(cx, false), initial);
    cx.update_window(handle, |_, win, cx| win.click("detail-retry", cx))
        .unwrap();
    cx.run_until_parked();
    client.test_answer(
        request(|r| matches!(r, WindowRequest::HistoryModes(None))),
        Reply::HistoryModes(([0; 2], false)),
    );
    cx.run_until_parked();
    client.test_answer(
        request(|r| matches!(r, WindowRequest::History { .. })),
        Reply::History(HistoryDay {
            start: end - 86_400_000,
            end,
            records: vec![],
            apps: vec![],
            minimum_seconds: 60,
            timeline_merge_gap_ms: 0,
            colors: Default::default(),
            custom_colors: Default::default(),
            category_colors: Default::default(),
            favicons: Default::default(),
            hours: [0; 24],
            category_hours: Default::default(),
            categories: vec![],
        }),
    );
    cx.run_until_parked();
    assert_eq!(bounds(cx, true), initial);
    cx.update_window(handle, |_, win, cx| win.click("prev-date", cx))
        .unwrap();
    assert_eq!(bounds(cx, false), initial);
    cx.update_window(handle, |_, win, cx| {
        win.click("close-detail", cx);
        win.render_frame(cx);
        assert!(win.try_find("app-detail-popup").is_none());
    })
    .unwrap();
}

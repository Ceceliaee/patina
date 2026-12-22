use super::{AppUsage, Locale, TodaySnapshot};
use crate::test_support::{
    click_and_settle,
    fixtures::{RANKING_ICON_PNG, answer_empty_today, history_day, next_request, today_summary},
};
use crate::{client::Client, windows::main::MainWindow};
use gpui_kit::{
    AnyWindowHandle, AppContext, TestAppContext, px,
    test::{ClickOptions, TestWindowExt},
};
use patina_activity_model::HistoryRecord;
use patina_desktop_protocol::{FromWindow, Reply, RequestError, WindowRequest};
use std::{collections::HashMap, rc::Rc, sync::mpsc::Receiver, time::Duration};

mod category_menu;

#[gpui_kit::test]
fn cached_fullscreen_donut_has_its_final_bounds_on_the_first_frame(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, main) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    click_and_settle(cx, handle, "about.title");
    let status = next_request(&requests, |r| matches!(r, WindowRequest::Update(_)));
    client.test_answer(
        status,
        Reply::Update(patina_updater::Snapshot::idle("1.0.0")),
    );
    cx.run_until_parked();
    cx.simulate_window_resize(handle, gpui_kit::size(px(2048.), px(1104.)));
    cx.update_window(handle, |_, win, cx| {
        win.toggle_fullscreen();
        // Switch without settling so the first paint is observable.
        main.update(cx, |main, cx| {
            main.select(crate::windows::main::Section::Today, win, cx)
        })
        .unwrap();
        win.render_frame(cx);
        let first = win.find("today-focus-donut").bounds();
        assert!(first.size.width > px(quietpro::DONUT_SIZE));
        win.render_frame(cx);
        assert_eq!(first, win.find("today-focus-donut").bounds());
    })
    .unwrap();
}

#[gpui_kit::test]
fn ranking_scrollbar_uses_the_panel_inset_and_scrolls_only_app_rows(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut short_bounds = None;
    for count in [1, 16] {
        let (client, requests) = Client::test_connection();
        let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        cx.run_until_parked();
        let mut data = today_summary();
        for index in 1..count {
            data.apps.push(AppUsage {
                key: format!("editor-{index}.exe"),
                name: format!("Editor {index}"),
                ..today_summary().apps.pop().unwrap()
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
        cx.simulate_window_resize(handle, gpui_kit::size(px(2048.), px(1104.)));
        for scale in [1.25, 1.] {
            cx.update_window(handle, |_, win, _| win.toggle_fullscreen())
                .unwrap();
            cx.run_until_parked();
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                let panel = win.find("today-ranking-panel").bounds();
                let list = win.find("apps").bounds();
                let gutter = win.find("today-ranking-scrollbar").bounds();
                assert_eq!(gutter.left(), list.right());
                assert_eq!(gutter.size.width, px(16. * scale));
                assert_eq!(panel.right() - list.right(), list.left() - panel.left());
                assert_eq!(win.find("chart-mode").bounds().size.width, px(28. * scale));
                if count > 1 {
                    let arrow = win.find("scrollbar-up").bounds();
                    assert_eq!(
                        arrow.size,
                        gpui_kit::size(gutter.size.width, gutter.size.width)
                    );
                    assert_eq!(
                        win.find("scrollbar-thumb").bounds().size.width,
                        px(4. * scale)
                    );
                } else {
                    assert!(win.try_find("scrollbar-thumb").is_none());
                }
            })
            .unwrap();
        }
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
    let still_opening = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            for id in [
                "today-focus-panel",
                "today-activity-panel",
                "today-ranking-panel",
            ] {
                assert!(
                    win.try_find(id).is_none(),
                    "{id} appeared before its contents"
                );
            }
        })
        .unwrap();
    };
    still_opening(cx);
    client.test_answer(first, Reply::Today(today_summary()));
    cx.run_until_parked();
    let icons = request(|r| matches!(r, WindowRequest::Icons(keys) if keys == &["editor.exe"]));
    still_opening(cx);
    client.test_answer(icons, Reply::Icons(vec![]));
    cx.run_until_parked();
    let cold = panels(cx, true);
    assert!(
        cold.iter()
            .all(|card| card.size.width > px(0.) && card.size.height > px(0.))
    );
    leave_today(cx);
    drop(client.edit_app(
        "editor.exe".into(),
        patina_activity_model::AppEdit::Name("Editor".into()),
    ));
    click_and_settle(cx, handle, "dashboard.title");
    let today = request(|r| matches!(r, WindowRequest::Today));
    still_on_about(cx);
    client.test_answer(today, Reply::Today(today_summary()));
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
    client.test_answer(fresh, Reply::Today(today_summary()));
    cx.run_until_parked();
    let icons = request(|r| matches!(r, WindowRequest::Icons(keys) if keys == &["editor.exe"]));
    client.test_answer(
        icons,
        Reply::Icons(vec![("editor.exe".into(), RANKING_ICON_PNG.into())]),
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
    client.test_answer(cancelled, Reply::Today(today_summary()));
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
        summary: today_summary(),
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
    client.test_answer(abandoned, Reply::Today(today_summary()));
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
    client.test_answer(old, Reply::Today(today_summary()));
    cx.run_until_parked();
    no_page_reads();

    let ready = press(cx);
    client.test_answer(request(), Reply::Today(today_summary()));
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

struct EditorRanking {
    handle: AnyWindowHandle,
    client: Rc<Client>,
    requests: Receiver<FromWindow>,
    end: i64,
}

impl EditorRanking {
    fn open(cx: &mut TestAppContext) -> Self {
        cx.update(gpui_kit::init);
        let (client, requests) = Client::test_connection();
        let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        cx.run_until_parked();
        let data = today_summary();
        let end = data.day_end_ms;
        client.test_answer(
            next_request(&requests, |r| matches!(r, WindowRequest::Today)),
            Reply::Today(data),
        );
        cx.run_until_parked();
        client.test_answer(
            next_request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
            Reply::Icons(vec![("editor.exe".into(), RANKING_ICON_PNG.into())]),
        );
        cx.run_until_parked();
        Self {
            handle,
            client,
            requests,
            end,
        }
    }

    fn double_click(&self, cx: &mut TestAppContext) {
        cx.update_window(self.handle, |_, win, cx| {
            win.click_with_options("app-editor.exe", ClickOptions::default().with_count(2), cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn pending_detail(&self, cx: &mut TestAppContext) -> u64 {
        let read = |matches| next_request(&self.requests, matches);
        self.client.test_answer(
            read(|r| matches!(r, WindowRequest::HistoryModes(None))),
            Reply::HistoryModes(([0; 2], false)),
        );
        self.client.test_answer(
            read(|r| matches!(r, WindowRequest::DetailZoom(None))),
            Reply::Zoom(24.),
        );
        let id = read(|r| {
            matches!(
                r, WindowRequest::History { app: Some(key), titles: true, web: false, .. }
                if key == "editor.exe"
            )
        });
        cx.run_until_parked();
        self.assert_no_more_reads();
        id
    }

    fn assert_no_more_reads(&self) {
        for message in self.requests.try_iter() {
            if let FromWindow::Request(_, req) = message {
                assert!(
                    !matches!(
                        *req,
                        WindowRequest::HistoryModes(_)
                            | WindowRequest::DetailZoom(_)
                            | WindowRequest::History { .. }
                            | WindowRequest::Icons(_)
                    ),
                    "a second detail query was issued"
                );
            }
        }
    }

    fn assert_closed(&self, cx: &mut TestAppContext) {
        cx.update_window(self.handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("app-detail-popup").is_none());
            assert!(win.try_find(("dialog-host", 0usize)).is_none());
        })
        .unwrap();
    }

    fn assert_complete(&self, cx: &mut TestAppContext) {
        cx.update_window(self.handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find_all("app-detail-popup").len(), 1);
            win.find("zoom-more");
            win.find(("timeline-record", 7usize));
            assert_eq!(
                win.find("detail-app-usage").label().unwrap(),
                "1 use ･ 1 min"
            );
        })
        .unwrap();
        self.assert_no_more_reads();
    }
}

fn editor_day(end: i64) -> Reply {
    let mut day = history_day(end - 86_400_000);
    day.apps
        .push(("editor.exe".into(), "Editor".into(), 60_000));
    day.records.push(HistoryRecord {
        name: "Editor".into(),
        key: "editor.exe".into(),
        category: "work".into(),
        start: end - 120_000,
        end: end - 60_000,
        group_duration: 60_000,
        group_id: 7,
        current: false,
        titles: vec![],
    });
    Reply::History(day)
}

#[gpui_kit::test]
fn ranking_press_preloads_once_and_only_a_second_click_opens_the_ready_detail(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{InputEvent, MouseButton, MouseDownEvent, MouseUpEvent};
    let ranking = EditorRanking::open(cx);
    let press = |cx: &mut TestAppContext, click_count| {
        cx.update_window(ranking.handle, |_, win, cx| {
            win.hover("app-editor.exe", cx);
            let position = win.find("app-editor.exe").bounds().center();
            win.dispatch_event(
                MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
    };
    let release = |cx: &mut TestAppContext, click_count| {
        cx.update_window(ranking.handle, |_, win, cx| {
            win.render_frame(cx);
            let position = win.find("app-editor.exe").bounds().center();
            win.dispatch_event(
                MouseUpEvent {
                    position,
                    button: MouseButton::Left,
                    click_count,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            win.render_frame(cx);
        })
        .unwrap();
    };

    press(cx, 1);
    let read = ranking.pending_detail(cx);
    ranking.client.test_answer(read, editor_day(ranking.end));
    cx.run_until_parked();
    ranking.assert_closed(cx);
    release(cx, 1);
    cx.run_until_parked();
    cx.executor()
        .advance_clock(crate::windows::double_click_interval() / 2);
    cx.run_until_parked();
    ranking.assert_closed(cx);
    press(cx, 2);
    // The second press is already within the double-click interval, even if held.
    cx.executor()
        .advance_clock(crate::windows::double_click_interval());
    cx.run_until_parked();
    ranking.assert_closed(cx);
    release(cx, 2);
    ranking.assert_complete(cx);
    cx.run_until_parked();
    ranking.assert_no_more_reads();
}

#[gpui_kit::test]
fn ranking_detail_opens_as_soon_as_the_read_finishes_within_the_grace_period(
    cx: &mut TestAppContext,
) {
    let ranking = EditorRanking::open(cx);
    ranking.double_click(cx);
    let read = ranking.pending_detail(cx);
    cx.executor().advance_clock(Duration::from_millis(75));
    cx.run_until_parked();
    ranking.assert_closed(cx);
    ranking.client.test_answer(read, editor_day(ranking.end));
    cx.run_until_parked();
    ranking.assert_complete(cx);
    click_and_settle(cx, ranking.handle, "close-detail");
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    ranking.assert_closed(cx);
}

#[gpui_kit::test]
fn escape_cancels_the_wait_for_app_detail(cx: &mut TestAppContext) {
    let ranking = EditorRanking::open(cx);
    ranking.double_click(cx);
    let read = ranking.pending_detail(cx);
    cx.update_window(ranking.handle, |_, win, cx| win.press("escape", cx))
        .unwrap();
    ranking.client.test_answer(read, editor_day(ranking.end));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    ranking.assert_closed(cx);
}

#[gpui_kit::test]
fn opening_the_ranking_menu_cancels_a_pending_detail(cx: &mut TestAppContext) {
    let ranking = EditorRanking::open(cx);
    ranking.double_click(cx);
    let read = ranking.pending_detail(cx);
    cx.update_window(ranking.handle, |_, win, cx| {
        win.right_click("app-editor.exe", cx);
        win.find("category-menu");
    })
    .unwrap();
    ranking.client.test_answer(read, editor_day(ranking.end));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    ranking.assert_closed(cx);
    cx.update_window(ranking.handle, |_, win, cx| {
        win.find("category-menu");
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(win.try_find("category-menu").is_none());
    })
    .unwrap();
    ranking.assert_no_more_reads();
}

#[gpui_kit::test]
fn double_click_keeps_detail_geometry_through_read_retry_and_date_change(cx: &mut TestAppContext) {
    let ranking = EditorRanking::open(cx);
    ranking.double_click(cx);
    let read = ranking.pending_detail(cx);
    cx.executor().advance_clock(Duration::from_millis(99));
    cx.run_until_parked();
    ranking.assert_closed(cx);
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    let EditorRanking {
        handle,
        client,
        requests,
        end,
    } = ranking;
    let request = |matches| next_request(&requests, matches);
    let bounds = |cx: &mut TestAppContext, ready: bool| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.try_find("zoom-more").is_some(), ready);
            assert_eq!(win.try_find("detail-app-usage").is_some(), ready);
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
    cx.executor().advance_clock(Duration::from_secs(2));
    assert_eq!(bounds(cx, false), initial);
    client.test_reject(read, RequestError::Busy);
    cx.run_until_parked();
    assert_eq!(bounds(cx, false), initial);
    let pending_read = |cx: &mut TestAppContext| {
        client.test_answer(
            request(|r| matches!(r, WindowRequest::HistoryModes(None))),
            Reply::HistoryModes(([0; 2], false)),
        );
        cx.run_until_parked();
        requests
            .try_iter()
            .find_map(|message| match message {
                FromWindow::Request(id, req) => match *req {
                    WindowRequest::History { day, .. } => Some((id, day)),
                    _ => None,
                },
                _ => None,
            })
            .expect("expected a detail day request")
    };
    click_and_settle(cx, handle, "detail-retry");
    let (retry_today, _) = pending_read(cx);
    client.test_answer(retry_today, editor_day(end));
    cx.run_until_parked();
    assert_eq!(bounds(cx, true), initial);
    let displayed = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            (
                win.find("date-picker").label().unwrap().to_owned(),
                win.try_find(("timeline-record", 7usize)).is_some(),
                win.find("detail-app-usage").label().unwrap().to_owned(),
            )
        })
        .unwrap()
    };
    let today = displayed(cx);
    assert!(today.1);
    assert_eq!(today.2, "1 use ･ 1 min");
    click_and_settle(cx, handle, "prev-date");
    let (yesterday, yesterday_ms) = pending_read(cx);
    assert_eq!(bounds(cx, true), initial);
    assert_eq!(displayed(cx), today);
    click_and_settle(cx, handle, "prev-date");
    let (earlier, earlier_ms) = pending_read(cx);
    assert!(earlier_ms < yesterday_ms);
    client.test_answer(yesterday, Reply::History(history_day(yesterday_ms)));
    cx.run_until_parked();
    assert_eq!(displayed(cx), today);
    client.test_reject(earlier, RequestError::Busy);
    cx.run_until_parked();
    assert_eq!(displayed(cx), today);
    click_and_settle(cx, handle, "detail-retry");
    let (retry, retry_ms) = pending_read(cx);
    assert_eq!(retry_ms, earlier_ms);
    let earlier_date = chrono::DateTime::from_timestamp_millis(earlier_ms)
        .unwrap()
        .with_timezone(&chrono::Local)
        .date_naive()
        .to_string();
    client.test_answer(retry, Reply::History(history_day(earlier_ms)));
    cx.run_until_parked();
    assert_eq!(bounds(cx, true), initial);
    assert_eq!(
        displayed(cx),
        (earlier_date, false, "0 uses ･ 0 min".into())
    );
    cx.update_window(handle, |_, win, cx| {
        win.find("No activity for this item on this day");
        win.click("close-detail", cx);
        win.render_frame(cx);
        assert!(win.try_find("app-detail-popup").is_none());
    })
    .unwrap();
}

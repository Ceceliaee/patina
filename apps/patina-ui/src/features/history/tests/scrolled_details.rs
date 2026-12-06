use super::*;
use gpui_kit::{
    Context, Entity, IntoElement, Render, ScrollDelta, Window, div, point, prelude::*, size,
};
use patina_activity_model::views::history::HistoryRecord;

struct HistoryPage(Entity<History>);

impl Render for HistoryPage {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.0.read(cx);
        let content = if page.target.is_some() {
            History::detail_dialog(
                self.0.clone(),
                &page.detail_focus.clone(),
                patina_activity_model::text(page.client.locale.get(), "common.close"),
                page.client.palette(win),
                |_, _| {},
                win,
                cx,
            )
            .into_any_element()
        } else {
            self.0.clone().into_any_element()
        };
        div().size_full().flex().child(content)
    }
}

#[gpui_kit::test]
fn timeline_uses_one_zoom_step_for_a_mouse_wheel_notch(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, PlatformInput, ScrollEvent};

    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let date = 86_400_000;
    let (window, history) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| {
                History::new(
                    client.clone(),
                    date,
                    Some(("editor".into(), "Editor".into())),
                    win,
                    cx,
                )
            })
        })
        .unwrap()
    });
    client.test_answer(
        wait_for_day(cx, &client, &requests, date),
        Reply::History(history_day(date)),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let position = history.read(cx).plot_bounds.get().center();
        let initial = history.read(cx).hours;
        let scroll = |win: &mut gpui_kit::Window, cx: &mut gpui_kit::App, delta, modifiers| {
            win.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta,
                    modifiers,
                    ..Default::default()
                }),
                cx,
            )
        };
        let wheel = scroll(
            win,
            cx,
            ScrollDelta::Lines(point(0., 0.25)),
            Modifiers::default(),
        );
        assert!(wheel.default_prevented);
        assert!(!wheel.propagate);
        assert!((history.read(cx).hours - (initial - 0.2)).abs() < 0.001);
        let pan = scroll(
            win,
            cx,
            ScrollDelta::Lines(point(3., 0.)),
            Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        assert!(!pan.default_prevented);
        assert!((history.read(cx).hours - (initial - 0.2)).abs() < 0.001);
        let touchpad = scroll(
            win,
            cx,
            ScrollDelta::Pixels(point(px(0.), px(8.))),
            Modifiers::default(),
        );
        assert!(!touchpad.default_prevented);
        assert!((history.read(cx).hours - (initial - 0.4)).abs() < 0.001);
    })
    .unwrap();
}

#[gpui_kit::test]
fn switching_record_days_and_sources_keeps_the_dialog_height(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let first = 86_400_000 * 12;
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            let page = cx.new(|cx| History::new(client.clone(), first, None, win, cx));
            cx.new(|_| HistoryPage(page))
        })
        .unwrap()
    });
    let answer = |cx: &mut TestAppContext| {
        for _ in 0..4 {
            cx.run_until_parked();
            for message in requests.try_iter() {
                let FromWindow::Request(id, request) = message else {
                    continue;
                };
                match *request {
                    WindowRequest::HistoryModes(None) => {
                        client.test_answer(id, Reply::HistoryModes(([0; 2], true)))
                    }
                    WindowRequest::HistoryZoom(None) => client.test_answer(id, Reply::Zoom(24.)),
                    WindowRequest::Icons(_) => client.test_answer(id, Reply::Icons(vec![])),
                    WindowRequest::History { day: date, web, .. } => {
                        let mut data = history_day(date);
                        let count = match (date == first, web) {
                            (true, false) => 24,
                            (false, true) => 7,
                            _ => 0,
                        };
                        for i in 0..count {
                            let start = date + i * 600_000;
                            data.apps.push((
                                format!("activity-{i}"),
                                format!("Activity {i}"),
                                360_000,
                            ));
                            data.records.push(HistoryRecord {
                                key: format!("activity-{i}"),
                                name: format!("Activity {i}"),
                                category: "work".into(),
                                start,
                                end: start + 360_000,
                                group_duration: 360_000,
                                group_id: i as usize,
                                titles: vec![],
                                current: false,
                            });
                        }
                        client.test_answer(id, Reply::History(data));
                    }
                    _ => {}
                }
            }
        }
    };
    answer(cx);
    let distribution = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let viewport = win.find("history-apps").bounds();
            let gutter = win.find("history-distribution-scrollbar").bounds();
            assert_eq!(gutter.origin, viewport.top_right());
            assert_eq!(gutter.bottom(), viewport.bottom());
            let row = win.find("open-history-activity-1").bounds();
            win.within("history-distribution-scrollbar")
                .click("scrollbar-down", cx);
            let moved = win.find("open-history-activity-1").bounds();
            assert_eq!(row.top() - moved.top(), px(48.));
            win.click("zoom", cx);
            moved
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let rows = win.find("zoom-lanes").bounds();
        let gutter = win.find("history-lanes-scrollbar").bounds();
        assert_eq!(gutter.origin, rows.top_right());
        assert_eq!(gutter.bottom(), rows.bottom());
        let zoom_control = win.find("zoom-more").bounds();
        let before = win.find(("zoom-lane", 1usize)).bounds();
        win.within("history-lanes-scrollbar")
            .click("scrollbar-down", cx);
        assert_eq!(
            before.top() - win.find(("zoom-lane", 1usize)).bounds().top(),
            px(40.)
        );
        assert_eq!(win.find("zoom-more").bounds(), zoom_control);
        win.click("close-zoom", cx);
        assert_eq!(win.find("open-history-activity-1").bounds(), distribution);
    })
    .unwrap();
    let height = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find("timeline-records-dialog").bounds().size.height
        })
        .unwrap()
    };
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("records", cx);
    })
    .unwrap();
    let initial = height(cx);
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let list = win.find("timeline-record-list").bounds();
        let gutter = win.find("history-records-scrollbar").bounds();
        assert_eq!(gutter.origin, list.top_right());
        assert_eq!(gutter.bottom(), list.bottom());
        let before = win.find(("timeline-record", 1usize)).bounds();
        let filter = win.find("records-more").bounds();
        win.within("history-records-scrollbar")
            .click("scrollbar-down", cx);
        assert_eq!(
            before.top() - win.find(("timeline-record", 1usize)).bounds().top(),
            px(56.)
        );
        assert_eq!(win.find("records-more").bounds(), filter);
    })
    .unwrap();
    for mode in [1usize, 0, 1] {
        cx.update_window(window, |_, win, cx| {
            win.within("timeline-record-mode")
                .click(("segment", mode), cx)
        })
        .unwrap();
        assert_eq!(height(cx), initial, "source {mode}");
    }
    cx.update_window(window, |_, win, cx| {
        win.within("timeline-records-dialog").click("prev-date", cx)
    })
    .unwrap();
    assert_eq!(height(cx), initial, "pending previous date");
    answer(cx);
    assert_eq!(height(cx), initial, "completed previous date");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.find(("timeline-record", 6usize));
        assert!(
            win.within("history-records-scrollbar")
                .try_find("scrollbar-thumb")
                .is_none()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn detail_lists_keep_the_last_record_and_title_visible_across_pointer_moves(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let date = 86_400_000;
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            let page = cx.new(|cx| {
                History::new(
                    client.clone(),
                    date,
                    Some(("editor".into(), "Editor".into())),
                    win,
                    cx,
                )
            });
            cx.new(|_| HistoryPage(page))
        })
        .unwrap()
    });
    let mut data = history_day(date);
    for id in 0..32usize {
        let start = date + id as i64 * 60000;
        data.records.push(HistoryRecord {
            key: "editor".into(),
            name: "Editor".into(),
            category: "work".into(),
            start,
            end: start + 48000,
            group_duration: 48000,
            group_id: id,
            current: false,
            titles: (0..12)
                .map(|n| {
                    (
                        start + n * 4000,
                        start + (n + 1) * 4000,
                        format!("Long document title {id}/{n} {}", "name ".repeat(15)),
                        Some(format!("https://example.org/{id}/{n}")),
                    )
                })
                .collect(),
        });
    }
    client.test_answer(
        wait_for_day(cx, &client, &requests, date),
        Reply::History(data),
    );
    cx.run_until_parked();
    for (width, height, scale) in [(1280., 820., 1.), (1100., 736., 1.25), (900., 600., 1.5)] {
        cx.simulate_window_resize(window, size(px(width), px(height)));
        cx.simulate_window_scale_factor_change(window, scale);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if scale == 1. {
                let records = win.find("detail-record-list").bounds();
                let gutter = win.find("detail-records-scrollbar").bounds();
                assert_eq!(gutter.top(), records.top());
                assert_eq!(gutter.bottom(), records.bottom());
                let row = win.find(("timeline-record", 1usize)).bounds();
                let track = win.find("detail-timeline-track").bounds();
                win.within("detail-records-scrollbar")
                    .click("scrollbar-down", cx);
                assert_eq!(
                    row.top() - win.find(("timeline-record", 1usize)).bounds().top(),
                    px(56.)
                );
                assert_eq!(win.find("detail-timeline-track").bounds(), track);
                win.within("detail-records-scrollbar")
                    .click("scrollbar-up", cx);
                let first = win.find(("record-details-trigger", 0usize)).bounds();
                win.click(("record-details-trigger", 0usize), cx);
                assert!(win.find("record-title-panel").bounds().top() >= first.bottom());
                win.press("escape", cx);
                let second = win.find(("timeline-record", 1usize)).bounds();
                win.scroll(
                    "detail-record-list",
                    ScrollDelta::Lines(point(0., -0.25)),
                    cx,
                );
                win.render_frame(cx);
                let moved = second.top() - win.find(("timeline-record", 1usize)).bounds().top();
                assert!(moved > px(0.) && moved < second.size.height, "{moved:?}");
            }
            win.scroll(
                "detail-record-list",
                ScrollDelta::Pixels(point(px(0.), px(-10000.))),
                cx,
            );
            win.render_frame(cx);
            let list = win.find("detail-record-list").bounds();
            let last = win.find(("timeline-record", 31usize)).bounds();
            assert!(
                last.top() >= list.top() && last.bottom() <= list.bottom(),
                "{last:?} {list:?}"
            );
            for id in [28usize, 30, 31] {
                win.hover(("record-details-trigger", id), cx);
                assert_eq!(win.find(("timeline-record", 31usize)).bounds(), last);
            }
            let trigger = win.find(("record-details-trigger", 31usize)).bounds();
            win.click(("record-details-trigger", 31usize), cx);
            let titles = win.find("timeline-title-list").bounds();
            let panel = win.find("record-title-panel").bounds();
            assert!(
                panel.left() + px(8.) <= titles.left() && titles.right() + px(8.) <= panel.right()
            );
            assert!(titles.bottom() + px(8.) <= panel.bottom());
            if scale == 1.5 {
                assert!(panel.bottom() <= trigger.top(), "{panel:?} {trigger:?}");
            }
            assert!(titles.left() >= px(0.) && titles.right() <= win.viewport_size().width);
            assert!(
                titles.bottom() <= trigger.top() || titles.top() >= trigger.bottom(),
                "{titles:?} {trigger:?}"
            );
            win.scroll(
                "timeline-title-list",
                ScrollDelta::Pixels(point(px(0.), px(-10000.))),
                cx,
            );
            win.render_frame(cx);
            let end = win.find(("timeline-title", 11usize)).bounds();
            assert!(
                end.top() >= titles.top() && end.bottom() <= titles.bottom() + px(1.),
                "{titles:?} {end:?}"
            );
            if scale == 1.5 {
                assert!(list.contains(&titles.center()), "{list:?} {titles:?}");
                win.scroll(
                    "timeline-title-list",
                    ScrollDelta::Lines(point(0., 0.25)),
                    cx,
                );
                win.render_frame(cx);
                let shifted = win.find(("timeline-title", 11usize)).bounds();
                assert!(shifted.top() > end.top());
                assert_eq!(win.find(("timeline-record", 31usize)).bounds(), last);
                win.scroll(
                    "timeline-title-list",
                    ScrollDelta::Lines(point(0., -0.25)),
                    cx,
                );
                win.render_frame(cx);
            }
            for i in [9usize, 10, 11] {
                win.hover(("title-text", i), cx);
                assert_eq!(win.find(("timeline-title", 11usize)).bounds(), end);
                assert_eq!(win.find("timeline-title-list").bounds(), titles);
            }
        })
        .unwrap();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let tip = win.find("record-title-tooltip");
            assert!(tip.label().unwrap().contains("example.org/31/11"));
            let bounds = tip.bounds();
            assert!(
                bounds.left() >= px(0.)
                    && bounds.right() <= win.viewport_size().width
                    && bounds.top() >= px(0.)
                    && bounds.bottom() <= win.viewport_size().height,
                "{bounds:?}"
            );
            win.press("escape", cx);
        })
        .unwrap();
    }
}

use super::*;
use gpui_kit::{
    Context, Entity, IntoElement, Render, ScrollDelta, SharedString, Window, div, point,
    prelude::*, size,
};
use patina_activity_model::views::history::HistoryRecord;

pub(super) struct HistoryPage(pub(super) Entity<History>);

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
                    WindowRequest::History {
                        day: date,
                        web,
                        titles,
                        ..
                    } => {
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
                                titles: if titles && i == 1 {
                                    vec![(start, start + 360_000, "Draft".into(), None)]
                                } else {
                                    vec![]
                                },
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
    answer(cx);
    let check_labels = |win: &mut Window| {
        let plain = win.within(("timeline-record", 0usize));
        assert!(plain.try_find("Act 1").is_none());
        assert!(plain.try_find(("record-details-trigger", 0usize)).is_none());
        let titled = win.within(("timeline-record", 1usize));
        titled.find("Titles 1");
        titled.find(("record-details-trigger", 1usize));
    };
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        check_labels(win);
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
        check_labels(win);
        win.find(("timeline-record", 6usize));
        assert!(
            win.within("history-records-scrollbar")
                .try_find("scrollbar-thumb")
                .is_none()
        );
    })
    .unwrap();
}

fn app_usage_day(date: i64, hold_minutes: i64) -> patina_activity_model::HistoryDay {
    let mut day = history_day(date);
    day.timeline_merge_gap_ms = hold_minutes * 60_000;
    day.apps = vec![
        ("other".into(), "Other".into(), 3_600_000),
        ("editor".into(), "Editor".into(), 360_000),
    ];
    // Separate groups and member names, with gaps of exactly 3 min and 3 min + 1 ms.
    for (id, start, end) in [
        (0, date - 60_000, date + 30_000),
        (1, date + 210_000, date + 240_000),
        (2, date + 420_001, date + 660_001),
        (3, day.end - 60_000, day.end + 60_000),
    ] {
        day.records.push(HistoryRecord {
            key: "editor".into(),
            name: format!("Member {id}"),
            category: "work".into(),
            start,
            end,
            group_duration: end - start,
            group_id: id,
            current: id == 3,
            titles: vec![],
        });
    }
    day
}

#[gpui_kit::test]
fn app_usage_counts_foreground_returns_for_the_whole_day(cx: &mut TestAppContext) {
    use crate::test_support::fixtures::next_request;

    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.locale.set(patina_activity_model::Locale::ZhCn);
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
    let load = |cx: &mut TestAppContext, hold_minutes| {
        client.test_answer(
            wait_for_day(cx, &client, &requests, date),
            Reply::History(app_usage_day(date, hold_minutes)),
        );
        cx.run_until_parked();
        let icons = next_request(&requests, |r| matches!(r, WindowRequest::Icons(_)));
        client.test_answer(icons, Reply::Icons(vec![]));
        cx.run_until_parked();
    };
    let check = |cx: &mut TestAppContext, usage: &str, rows: [bool; 4]| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("detail-app-usage").label(), Some(usage));
            for (id, visible) in rows.into_iter().enumerate() {
                assert_eq!(win.try_find(("timeline-record", id)).is_some(), visible);
            }
        })
        .unwrap();
    };
    load(cx, 1);
    check(cx, "4 次 ･ 6 分钟", [true; 4]);
    cx.update(|cx| history.update(cx, History::refresh));
    load(cx, 5);
    check(cx, "2 次 ･ 6 分钟", [true; 4]);
    cx.update(|cx| history.update(cx, History::refresh));
    load(cx, 3);
    check(cx, "3 次 ･ 6 分钟", [true; 4]);
    cx.update_window(window, |_, win, cx| {
        let title = win.find("Editor").bounds();
        let usage = win.find("detail-app-usage").bounds();
        assert!(((usage.left() - title.right()) - px(33.)).abs() <= px(1.));
        win.hover("detail-app-usage", cx);
    })
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find("quietpro-text-tooltip").label(),
            Some("当天使用次数和累计使用时长")
        );
    })
    .unwrap();
    click_and_settle(cx, window, "detail-min-more");
    let write = next_request(&requests, |r| {
        matches!(r, WindowRequest::HistoryMinimum(true, 60))
    });
    client.test_answer(write, Reply::Done);
    cx.run_until_parked();
    check(cx, "3 次 ･ 6 分钟", [false, false, true, true]);
    click_and_settle(cx, window, "zoom-less");
    check(cx, "3 次 ･ 6 分钟", [false; 4]);
}

#[gpui_kit::test]
fn detail_lists_keep_the_last_record_and_title_visible_across_pointer_moves(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let date = 86_400_000;
    let long_name = "Editor ".repeat(32);
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            let page = cx.new(|cx| {
                History::new(
                    client.clone(),
                    date,
                    Some(("editor".into(), long_name.clone())),
                    win,
                    cx,
                )
            });
            cx.new(|_| HistoryPage(page))
        })
        .unwrap()
    });
    let mut data = history_day(date);
    data.timeline_merge_gap_ms = 60_000;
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
    data.records[1].titles.clear();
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
            let title = win.find(SharedString::from(long_name.clone())).bounds();
            let usage = win.find("detail-app-usage");
            assert_eq!(usage.label(), Some("1 use ･ 25 min"));
            let bounds = usage.bounds();
            assert!(title.size.width > px(0.) && title.right() + px(32.) <= bounds.left());
            assert!(bounds.right() < win.find("close-detail").bounds().left());
            assert!((title.center().y - bounds.center().y).abs() <= px(1.));
            if scale == 1. {
                win.within(("timeline-record", 0usize)).find("Titles 12");
                assert!(
                    win.within(("timeline-record", 1usize))
                        .try_find("Act 1")
                        .is_none()
                );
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

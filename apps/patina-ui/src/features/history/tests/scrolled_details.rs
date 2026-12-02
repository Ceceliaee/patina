use super::*;
use gpui_kit::{ScrollDelta, point, size};
use patina_activity_model::views::history::HistoryRecord;

#[gpui_kit::test]
fn switching_record_days_and_sources_keeps_the_dialog_height(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let first = 86_400_000 * 12;
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| History::new(client.clone(), first, None, win, cx))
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
                    WindowRequest::HistoryZoom(None) => client.test_answer(id, Reply::Zoom(4.)),
                    WindowRequest::Icons(_) => client.test_answer(id, Reply::Icons(vec![])),
                    WindowRequest::History { day: date, web, .. } => {
                        let mut data = day(date);
                        let count = match (date == first, web) {
                            (true, false) => 10,
                            (false, true) => 2,
                            _ => 0,
                        };
                        for i in 0..count {
                            let start = date + i * 600_000;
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
    let mut data = day(date);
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
                let first = win.find(("record-details-trigger", 0usize)).bounds();
                win.click(("record-details-trigger", 0usize), cx);
                assert!(win.find("record-title-panel").bounds().top() >= first.bottom());
                win.press("escape", cx);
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

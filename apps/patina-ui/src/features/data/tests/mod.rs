use crate::test_support::click_and_settle;
use crate::test_support::fixtures::answer_empty_today;
use crate::{client::Client, windows::main::MainWindow};
use chrono::{Days, Local};
use gpui_kit::{
    AppContext, Context, Entity, IntoElement, Render, SharedString, TestAppContext, Window, div,
    prelude::*, px, test::TestWindowExt,
};
use patina_activity_model::{Series, SeriesKind, Trends};
use patina_desktop_protocol::{FromWindow, Reply, RequestError, WindowRequest};
use std::sync::mpsc::Receiver;

pub(super) const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCeoBAAGgAQNhYOe6AAAAAElFTkSuQmCC";

pub(super) fn reads(client: &Client, requests: &Receiver<FromWindow>) -> Vec<u64> {
    let mut reads = Vec::new();
    for message in requests.try_iter() {
        if let FromWindow::Request(id, request) = message {
            match *request {
                WindowRequest::Trends(_, _) => reads.push(id),
                WindowRequest::HistoryModes(None) => {
                    client.test_answer(id, Reply::HistoryModes(([0; 2], true)))
                }
                WindowRequest::Icons(_) => client.test_answer(id, Reply::Icons(vec![])),
                WindowRequest::TitleIntervals { .. } => panic!("unexpected title detail read"),
                _ => {}
            }
        }
    }
    reads
}

pub(super) fn trends(name: &str) -> Reply {
    let today = Local::now().timestamp_millis();
    Reply::Trends(Trends {
        days: vec![today],
        earliest: Some(today),
        series: vec![Series {
            key: name.into(),
            name: name.into(),
            daily: [(0, 60_000)].into(),
            color: 0x4285aa,
            custom_color: None,
            favicon: None,
        }],
    })
}

mod first_visit;
mod popover_scroll;
mod scrollbars;
mod title_rules;
mod title_usage;

struct PageWindow(Entity<super::DataPage>);

impl Render for PageWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().child(self.0.clone())
    }
}

#[gpui_kit::test]
fn day_period_icons_filter_both_charts_and_title_details_without_changing_dates(
    cx: &mut TestAppContext,
) {
    use patina_activity_model::{DayPeriod, Locale};
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.locale.set(Locale::ZhCn);
    let (handle, _) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| super::DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    let settle = |cx: &mut TestAppContext, expected| {
        let mut dates = Vec::new();
        for _ in 0..4 {
            cx.run_until_parked();
            for message in requests.try_iter() {
                if let FromWindow::Request(id, request) = message {
                    let reply = match *request {
                        WindowRequest::Trends(range, _) => {
                            assert_eq!(range.period, expected);
                            dates.push(range.dates);
                            trends("Editor")
                        }
                        WindowRequest::HistoryModes(None) => Reply::HistoryModes(([0; 2], true)),
                        WindowRequest::Icons(_) => Reply::Icons(vec![]),
                        _ => panic!("unexpected trend request"),
                    };
                    client.test_answer(id, reply);
                }
            }
        }
        dates
    };
    let original = settle(cx, DayPeriod::All);
    assert_eq!(original.len(), 2);
    assert_ne!(original[0], original[1]);
    let tooltip = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.try_find("quietpro-text-tooltip")
                .and_then(|tip| tip.label().map(str::to_owned))
        })
        .unwrap()
    };
    cx.update_window(handle, |_, win, cx| win.hover("data-period", cx))
        .unwrap();
    assert_eq!(tooltip(cx), None);
    click_and_settle(cx, handle, "data-period");
    cx.update_window(handle, |_, win, cx| win.hover(("option", 1usize), cx))
        .unwrap();
    assert_eq!(tooltip(cx).as_deref(), Some("凌晨 · 00:00–06:00"));
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let trigger = win.find("data-period");
        assert_eq!(trigger.value(), Some("全天 · 00:00–24:00"));
        let bounds = trigger.bounds();
        assert_eq!(bounds.size.width, bounds.size.height);
        assert!(
            bounds.right()
                < win
                    .within("data-view")
                    .find(("segment", 0usize))
                    .bounds()
                    .left()
        );
        for (i, name) in [
            "全天 · 00:00–24:00",
            "凌晨 · 00:00–06:00",
            "上午 · 06:00–12:00",
            "下午 · 12:00–18:00",
            "晚上 · 18:00–24:00",
        ]
        .iter()
        .enumerate()
        {
            let item = win.find(("option", i));
            assert_eq!(item.label(), Some(*name));
            assert_eq!(item.selected(), Some(i == 0));
            assert_eq!(item.bounds().size.width, item.bounds().size.height);
        }
        win.press("end", cx);
        win.render_frame(cx);
        assert_eq!(win.find("option-hint").label(), Some("晚上 · 18:00–24:00"));
        win.press("enter", cx);
        win.render_frame(cx);
        assert!(win.try_find("option-hint").is_none());
    })
    .unwrap();
    assert_eq!(settle(cx, DayPeriod::Evening), original);
    assert_eq!(client.navigation.get().data_period, DayPeriod::Evening);
    let switch = |cx: &mut TestAppContext, index: usize| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("data-period").value(), Some("晚上 · 18:00–24:00"));
            win.within("data-view").click(("segment", index), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    switch(cx, 1);
    settle(cx, DayPeriod::Evening);
    switch(cx, 2);
    let (id, range) = requests
        .try_iter()
        .find_map(|m| match m {
            FromWindow::Request(id, req) => match *req {
                WindowRequest::TitleUsage(range) => Some((id, range)),
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    assert_eq!(range.period, DayPeriod::Evening);
    assert_ne!(range.dates, original[0]);
    client.test_answer(id, title_usage::title_report(1));
    settle(cx, DayPeriod::Evening);
    click_and_settle(cx, handle, ("usage-title-toggle", 0usize));
    let id = requests.try_iter().find_map(|m| match m {
        FromWindow::Request(id, req) if matches!(*req, WindowRequest::TitleIntervals { range: r, .. } if r == range) => Some(id),
        _ => None,
    }).unwrap();
    client.test_answer(id, Reply::TitleIntervals(vec![]));
    cx.run_until_parked();
    click_and_settle(cx, handle, "data-period");
    click_and_settle(cx, handle, ("option", 0usize));
    assert_eq!(client.navigation.get().data_period, DayPeriod::All);
    assert!(requests.try_iter().any(|m| matches!(m, FromWindow::Request(_, req)
        if matches!(*req, WindowRequest::TitleUsage(r) if r.period == DayPeriod::All && r.dates == range.dates))));
}
#[gpui_kit::test]
fn saved_web_detail_checks_availability_before_its_first_query(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for (start, enabled) in [
        (super::DataView::Detail, true),
        (super::DataView::Detail, false),
        (super::DataView::Overview, true),
        (super::DataView::Overview, false),
    ] {
        let expected = if enabled {
            SeriesKind::Web
        } else {
            SeriesKind::App
        };
        let (client, messages) = Client::test_connection();
        client.navigation.set(super::MainNavigation {
            data_view: start,
            data_kind: SeriesKind::Web,
            ..Default::default()
        });
        let (handle, page) = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |win, cx| {
                cx.new(|cx| super::DataPage::new(client.clone(), Default::default(), win, cx))
            })
            .unwrap()
        });
        let mode_request = || {
            let mut mode = None;
            for message in messages.try_iter() {
                if let FromWindow::Request(id, query) = message {
                    match *query {
                        WindowRequest::HistoryModes(None) => {
                            assert!(mode.replace(id).is_none(), "duplicate mode request");
                        }
                        WindowRequest::Trends(..) => {
                            panic!("requested trends before checking web availability")
                        }
                        _ => {}
                    }
                }
            }
            mode.unwrap()
        };
        let answer_trends = |expected| {
            let mut count = 0;
            for message in messages.try_iter() {
                if let FromWindow::Request(id, query) = message {
                    match *query {
                        WindowRequest::HistoryModes(_) => panic!("unexpected mode request"),
                        WindowRequest::Trends(_, kind) => {
                            assert_eq!(kind, expected);
                            client.test_answer(id, trends("Fixture"));
                            count += 1;
                        }
                        _ => {}
                    }
                }
            }
            assert_eq!(count, 2);
        };
        cx.run_until_parked();
        if start == super::DataView::Overview {
            answer_trends(SeriesKind::App);
            cx.run_until_parked();
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                win.within("data-view").click(("segment", 1usize), cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update(|cx| page.update(cx, |data, cx| data.refresh(cx)));
        client.test_reject(mode_request(), RequestError::Busy);
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.click("retry", cx);
        })
        .unwrap();
        cx.run_until_parked();
        client.test_answer(mode_request(), Reply::HistoryModes(([0; 2], enabled)));
        cx.run_until_parked();
        answer_trends(expected);
        cx.run_until_parked();
        assert!(reads(&client, &messages).is_empty());
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(page.read(cx).frame.as_ref().unwrap().request.detailed);
            assert_eq!(page.read(cx).data_kind, expected);
        });
        assert_eq!(client.navigation.get().data_kind, SeriesKind::Web);
        if start == super::DataView::Overview && enabled {
            cx.update(|cx| page.update(cx, |data, cx| data.refresh(cx)));
            client.test_answer(mode_request(), Reply::HistoryModes(([0; 2], false)));
            cx.run_until_parked();
            answer_trends(SeriesKind::App);
        }
    }
}

#[gpui_kit::test]
fn trend_icon_press_selects_once_and_reuses_the_app_read_for_the_range_end(
    cx: &mut TestAppContext,
) {
    use super::{DataPage, DataView, range_picker::RangeSelection};
    use crate::test_support::{fixtures::history_day, second_click};
    use gpui_kit::{MouseButton, test::TestEventExt};

    cx.update(gpui_kit::init);
    let date = Local::now().date_naive() - Days::new(3);
    let end = super::noon(date).unwrap();
    for (kind, key) in [
        (SeriesKind::App, "editor.exe"),
        (SeriesKind::Web, "docs.example"),
    ] {
        let (client, requests) = Client::test_connection();
        let (window, _) = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |win, cx| {
                cx.new(|cx| {
                    let mut page = DataPage::new(client.clone(), Default::default(), win, cx);
                    page.ranges[DataView::Detail as usize].chosen =
                        Some(RangeSelection::Custom(date - Days::new(2), date));
                    page.select_panel(true, kind, cx);
                    page
                })
            })
            .unwrap()
        });
        for _ in 0..4 {
            cx.run_until_parked();
            for id in reads(&client, &requests) {
                let Reply::Trends(mut data) = trends("First") else {
                    unreachable!()
                };
                data.days[0] = end;
                data.earliest = Some(end);
                data.series.push(Series {
                    key: key.into(),
                    name: "Target".into(),
                    daily: [(0, 30_000)].into(),
                    color: 0xd48e21,
                    custom_color: None,
                    favicon: None,
                });
                client.test_answer(id, Reply::Trends(data));
            }
        }
        let pending = || {
            requests
                .try_iter()
                .filter_map(|message| match message {
                    FromWindow::Request(id, req) => Some((id, *req)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let position = cx
            .update_window(window, |_, win, cx| {
                let icon = SharedString::from(format!("trend-open-{key}"));
                win.hover(icon.clone(), cx);
                let position = win.find(icon).bounds().center();
                assert_eq!(win.find("series-First").selected(), Some(true));
                win.pointer_down(position, MouseButton::Left, cx);
                position
            })
            .unwrap();
        let batch = pending();
        cx.update_window(window, |_, win, cx| {
            win.pointer_up(position, MouseButton::Left, cx);
            assert_eq!(win.find("series-First").selected(), Some(false));
            assert_eq!(
                win.find(SharedString::from(format!("series-{key}")))
                    .selected(),
                Some(true)
            );
            assert!(win.try_find("app-detail-popup").is_none());
        })
        .unwrap();
        cx.run_until_parked();
        assert!(pending().is_empty());
        if kind == SeriesKind::Web {
            assert!(
                batch.is_empty(),
                "website selection must not preload an app"
            );
            cx.update_window(window, |_, win, cx| {
                second_click(win, position, cx);
                win.within("app-detail-popup").find("Target");
            })
            .unwrap();
            continue;
        }
        let [
            (modes, WindowRequest::HistoryModes(None)),
            (zoom, WindowRequest::DetailZoom(None)),
            (
                read,
                WindowRequest::History {
                    day,
                    app: Some(app),
                    titles: true,
                    web: false,
                },
            ),
        ] = batch.as_slice()
        else {
            panic!("expected one app detail read on the first press")
        };
        assert_eq!(*day, end);
        assert_eq!(app.as_str(), key);
        client.test_answer(*modes, Reply::HistoryModes(([0; 2], true)));
        client.test_answer(*zoom, Reply::Zoom(24.));
        client.test_answer(*read, Reply::History(history_day(end - 12 * 3_600_000)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("app-detail-popup").is_none());
            second_click(win, position, cx);
            win.within("app-detail-popup").find("Target");
            assert_eq!(win.find("date-picker").label().unwrap(), date.to_string());
            win.find("detail-app-usage");
        })
        .unwrap();
        cx.run_until_parked();
        assert!(
            pending().is_empty(),
            "double-click repeated the detail read"
        );
    }
}

#[gpui_kit::test]
fn data_presents_complete_frames_and_lays_out_the_year_on_entry(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let segment = |cx: &mut TestAppContext, group: &'static str, index: usize| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.within(group).click(("segment", index), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let has = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.try_find(id).is_some()
        })
        .unwrap()
    };
    click_and_settle(cx, handle, "data.title");
    let pending = reads(&client, &requests);
    assert_eq!(pending.len(), 2);
    let Reply::Trends(mut data) = trends("Editor") else {
        unreachable!()
    };
    data.series.push(Series {
        key: "Browser".into(),
        name: "用于查看长名称的浏览器 Browser With A Long Display Name".into(),
        daily: [(0, 2_000)].into(),
        color: 0xd48e21,
        custom_color: None,
        favicon: None,
    });
    client.test_answer(pending[0], Reply::Trends(data));
    cx.run_until_parked();
    assert!(has(cx, "today-ranking-panel"));
    assert!(!has(cx, "open-range"));
    client.test_answer(pending[1], trends("Editor"));
    cx.run_until_parked();
    assert!(has(cx, "open-range"));
    segment(cx, "data-view", 1);
    assert_eq!(client.navigation.get().data_view, super::DataView::Detail);
    assert!(!has(cx, "trend-open-Editor"));
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    assert!(has(cx, "trend-open-Editor"));
    cx.update_window(handle, |_, win, cx| {
        win.click_with_modifiers("series-Browser", gpui_kit::Modifiers { control: true, ..Default::default() }, cx);
        let original_list = win.find("trend-objects").bounds();
        for query in ["no-such-application", "EDITOR"] {
            win.within("trend-search").click("input-state", cx);
            win.input(query, cx);
            win.render_frame(cx);
            assert_eq!(win.find("trend-objects").bounds(), original_list);
            assert_eq!(win.try_find("series-Editor").is_some(), query == "EDITOR");
            assert!(win.try_find("series-Browser").is_none());
            win.within("trend-search").click("clear", cx);
            win.render_frame(cx);
            assert_eq!(win.find("trend-objects").bounds(), original_list);
            for row in ["series-Editor", "series-Browser"] {
                assert_eq!(win.find(row).selected(), Some(true));
            }
        }
        let date = Local::now().date_naive();
        win.hover(SharedString::from(format!("selection-trend-{date}")), cx);
        win.render_frame(cx);
        let scale = win.scale_factor();
        let tip = win.find("trend-tooltip").bounds().scale(scale);
        assert_eq!(tip.size.width, px(144.).scale(scale));
        let quads = win.painted_quads();
        let dots = quads.iter().filter(|quad| {
            quad.bounds.size.width == px(6.).scale(scale)
                && quad.bounds.size.height == quad.bounds.size.width
        });
        let legend: Vec<_> = dots.clone().filter(|q| tip.contains(&q.bounds.center())).collect();
        assert_eq!(legend.len(), 2);
        assert_ne!(legend[0].background, legend[1].background);
        for marker in legend {
            assert!(dots.clone().any(|q| !tip.contains(&q.bounds.center()) && q.background == marker.background));
        }
        let rows = [0_usize, 1].map(|i| (
            win.within("trend-tooltip").find(("series-name", i)).bounds(),
            win.within("trend-tooltip").find(("series-time", i)).bounds(),
        ));
        assert_eq!(rows[0].0.left(), rows[1].0.left());
        assert_eq!(rows[0].1.right(), rows[1].1.right());
        assert!(rows.iter().all(|(name, time)| name.size.height == time.size.height));
        assert!(rows.iter().all(|(name, value)| name.right() < value.left()));
    })
    .unwrap();
    for (width, height, scale) in [
        (1080., 720., 1.),
        (810., 540., 1.25),
        (1600., 900., 1.5),
        (1080., 720., 1.),
    ] {
        cx.simulate_window_scale_factor_change(handle, scale);
        cx.simulate_window_resize(handle, gpui_kit::size(px(width), px(height)));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let metrics = [0usize, 1, 2, 3].map(|i| win.find(("metric", i)).bounds());
            let chart = win.find("selection-trend").bounds();
            let list = win.find("trend-objects").bounds();
            let search = win.find("trend-search").bounds();
            assert!(chart.right() < list.left() && list.right() <= win.viewport_size().width);
            assert!(search.bottom() <= list.top() && search.size.width > px(48.));
            assert!((list.left() - search.left()).abs() <= px(1.));
            assert!((list.right() - search.right()).abs() <= px(1.));
            let ticks = [0usize, 1, 2, 3].map(|i| win.find(("trend-y-label", i)).bounds());
            assert!(win.try_find(("trend-y-label", 4usize)).is_none());
            assert!(
                ticks
                    .iter()
                    .all(|tick| tick.size.height >= px(12.) && tick.size.width > px(12.))
            );
            assert!(
                ticks
                    .windows(2)
                    .all(|pair| pair[0].left() == pair[1].left()
                        && pair[0].bottom() <= pair[1].top())
            );
            assert!((metrics[0].left() - chart.left()).abs() <= px(1.));
            assert!((metrics[3].right() - chart.right()).abs() <= px(1.));
            assert!(metrics.iter().all(|metric| metric.bottom() <= chart.top()));
            assert!(
                metrics
                    .windows(2)
                    .all(
                        |pair| (pair[0].center().y - pair[1].center().y).abs() <= px(1.)
                            && pair[0].right() <= pair[1].origin.x + px(1.)
                    ),
                "{width} at {scale}x: {metrics:?}"
            );
            let date = Local::now().date_naive();
            let cell = |days| {
                win.find(SharedString::from(format!(
                    "trend-heat-{}",
                    date - Days::new(days)
                )))
                .bounds()
            };
            let first = cell(350);
            let last = cell(0);
            let neighbor = cell(343);
            assert!(first.top() >= chart.bottom() && last.right() <= chart.right() + px(1.));
            assert!(
                last.right() - first.left() >= chart.size.width * 0.65,
                "{width} {chart:?} {first:?} {last:?}"
            );
            assert!(
                first.size.width > px(3.) && first.size.height > px(3.),
                "{first:?}"
            );
            for cell in [first, neighbor, last] {
                // GPUI snaps each edge of the square to the device pixel grid.
                let physical = cell.size.to_device_pixels(scale);
                assert!(
                    physical.width.0.abs_diff(physical.height.0) <= 1,
                    "{width} at {scale}x: {cell:?}"
                );
            }
            assert!(
                last.origin.x - first.origin.x > px(300.),
                "{first:?} {last:?}"
            );
            assert!(neighbor.origin.x >= first.right() && neighbor.origin.y == first.origin.y);
            let mut rows = (7..14).map(|days| cell(days).origin.y).collect::<Vec<_>>();
            rows.sort();
            rows.dedup();
            assert_eq!(rows.len(), 7);
        })
        .unwrap();
    }

    segment(cx, "destination-mode", SeriesKind::Category as usize);
    let pending = reads(&client, &requests);
    assert_eq!(pending.len(), 2);
    client.test_answer(pending[0], trends("Work"));
    cx.run_until_parked();
    assert!(has(cx, "trend-open-Editor"));
    segment(cx, "destination-mode", SeriesKind::App as usize);
    client.test_answer(pending[1], trends("Work"));
    cx.run_until_parked();
    assert!(has(cx, "trend-open-Editor"));
    let current_frame = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let today = Local::now().date_naive();
            let bounds = [
                win.find(("metric", 0usize)).bounds(),
                win.find("selection-trend").bounds(),
                win.find(SharedString::from(format!("trend-heat-{today}")))
                    .bounds(),
                win.find("data-detail-scroll").bounds(),
                win.find("data-destination").bounds(),
            ];
            let metrics =
                [0usize, 1, 2, 3].map(|i| win.find(("metric", i)).label().unwrap().to_owned());
            assert!(win.find("open-range").value().is_some());
            (
                bounds,
                metrics,
                win.find("open-range").value().unwrap().to_owned(),
            )
        })
        .unwrap()
    };
    let committed = current_frame(cx);
    click_and_settle(cx, handle, "range-next");
    assert_eq!(current_frame(cx), committed);
    let pending = reads(&client, &requests);
    assert_eq!(pending.len(), 1);
    client.test_reject(pending[0], RequestError::Busy);
    cx.run_until_parked();
    assert!(has(cx, "trend-open-Editor"));
    assert!(has(cx, "retry"));
    click_and_settle(cx, handle, "retry");
    for id in reads(&client, &requests) {
        client.test_answer(id, trends("Writer"));
    }
    cx.run_until_parked();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    assert!(has(cx, "trend-open-Writer"));
    click_and_settle(cx, handle, "dashboard.title");
    click_and_settle(cx, handle, "data.title");
    for id in reads(&client, &requests) {
        client.test_answer(id, trends("Editor"));
    }
    cx.run_until_parked();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    assert!(has(cx, "trend-open-Editor"));
    click_and_settle(cx, handle, "dashboard.title");
    let impact = patina_activity_model::views::deletion::Impact {
        target: patina_activity_model::views::deletion::Target::App("Editor".into()),
        members: ["Editor".into()].into(),
        links: Default::default(),
        reminders: Vec::new(),
    };
    let deletion = client.delete_source("Editor".into(), false, Some(impact.clone()));
    let id = requests
        .try_iter()
        .find_map(|m| match m {
            FromWindow::Request(id, r)
                if matches!(*r, WindowRequest::DeleteApplication(_, Some(_))) =>
            {
                Some(id)
            }
            _ => None,
        })
        .unwrap();
    client.test_answer(id, Reply::Deletion(impact));
    drop(deletion);
    click_and_settle(cx, handle, "data.title");
    assert!(!has(cx, "trend-open-Editor"));
    let after_delete = reads(&client, &requests);
    assert_eq!(after_delete.len(), 2);
    for id in after_delete {
        client.test_answer(id, trends("Viewer"));
    }
    cx.run_until_parked();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    assert!(has(cx, "trend-open-Viewer"));
    assert!(!has(cx, "trend-open-Editor"));
    segment(cx, "data-view", 0);
    assert_eq!(client.navigation.get().data_view, super::DataView::Overview);
    click_and_settle(cx, handle, "dashboard.title");
    answer_empty_today(cx, &client, &requests);
    click_and_settle(cx, handle, "data.title");
    assert!(has(cx, "open-range"));
    assert!(!has(cx, "trend-open-Editor"));
    click_and_settle(cx, handle, "dashboard.title");
    drop(client.edit_app(
        "Editor".into(),
        patina_activity_model::AppEdit::Name("Updated".into()),
    ));
    click_and_settle(cx, handle, "data.title");
    assert!(!has(cx, "open-range"));
    click_and_settle(cx, handle, "dashboard.title");
    for id in reads(&client, &requests) {
        client.test_answer(id, trends("Late"));
    }
    cx.run_until_parked();
    assert!(!has(cx, "open-range"));
}

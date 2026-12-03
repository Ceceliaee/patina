use super::{reads, trends};
use crate::{
    client::Client,
    features::data::{DataCache, DataPage},
};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use patina_desktop_protocol::RequestError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prepared {
    Complete,
    PendingHeat,
    Invalidated,
    FailedHeat,
}

#[gpui_kit::test]
fn heatmap_date_cells_follow_the_selected_calendar(cx: &mut TestAppContext) {
    use crate::features::data::{DataView, MainNavigation};
    use chrono::{Datelike, Days, Local, NaiveDate};
    use gpui_kit::{ScrollDelta, SharedString, point, px};
    use patina_desktop_protocol::Reply;

    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(MainNavigation {
        data_view: DataView::Detail,
        ..Default::default()
    });
    let (handle, _) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    let today = Local::now().date_naive();
    let january = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap();
    let december = NaiveDate::from_ymd_opt(today.year(), 12, 31).unwrap();
    let scroll_to_end = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.scroll(
                "data-detail-scroll",
                ScrollDelta::Pixels(point(px(0.), px(-10000.))),
                cx,
            );
            win.render_frame(cx);
            let viewport = win.find("data-detail-scroll").bounds();
            let panel = win.find("data-destination").bounds();
            assert!(
                (panel.bottom() - viewport.bottom()).abs() <= px(1.),
                "{panel:?} {viewport:?}"
            );
            [viewport, panel]
        })
        .unwrap()
    };
    for (index, selected_year) in [false, true, false].into_iter().enumerate() {
        if index > 0 {
            let previous = scroll_to_end(cx);
            let arrow = if selected_year {
                "trend-heat-older"
            } else {
                "trend-heat-newer"
            };
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                win.click(arrow, cx);
            })
            .unwrap();
            assert_eq!(scroll_to_end(cx), previous);
        }
        for _ in 0..3 {
            cx.run_until_parked();
            for id in reads(&client, &requests) {
                let Reply::Trends(mut rows) = trends("Editor") else {
                    unreachable!()
                };
                rows.earliest = super::super::noon(january - Days::new(365));
                client.test_answer(id, Reply::Trends(rows));
            }
        }
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let cell = |date| win.try_find(SharedString::from(format!("trend-heat-{date}")));
            assert_ne!(cell(today).unwrap().disabled(), Some(true));
            if selected_year {
                assert!(cell(january - Days::new(1)).is_none());
                assert!(cell(december + Days::new(1)).is_none());
                if today < december {
                    assert_eq!(cell(today + Days::new(1)).unwrap().disabled(), Some(true));
                    assert_eq!(cell(december).unwrap().disabled(), Some(true));
                }
            } else {
                assert!(cell(today + Days::new(1)).is_none());
                assert!(cell(today - Days::new(350)).is_some());
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn heatmap_tooltip_follows_the_pointer_and_keyboard_within_the_calendar(cx: &mut TestAppContext) {
    use crate::features::data::{DataView, MainNavigation};
    use chrono::{Datelike, Days, Local, NaiveDate};
    use gpui_kit::{ScrollDelta, SharedString, Window, point, px, test::TestEventExt};

    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(MainNavigation {
        data_view: DataView::Detail,
        ..Default::default()
    });
    let (window, page) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    for _ in 0..3 {
        cx.run_until_parked();
        for id in reads(&client, &requests) {
            client.test_answer(id, trends("Editor"));
        }
    }
    cx.update_window(window, |_, win, cx| {
        let today = Local::now().date_naive();
        let week_ago = today - Days::new(7);
        let first = today - Days::new(52 * 7 + u64::from(today.weekday().num_days_from_monday()));
        let cell = |date: NaiveDate| SharedString::from(format!("trend-heat-{date}"));
        let check_tip = |win: &Window, date| {
            let tip = win.find("heatmap-tooltip");
            let tile = win.find(cell(date));
            assert!(tip.visible());
            assert_eq!(tip.label(), tile.description());
            let bounds = tip.bounds();
            assert!(bounds.left() >= px(0.) && bounds.top() >= px(0.));
            assert!(bounds.right() <= win.viewport_size().width);
            assert!(bounds.bottom() <= win.viewport_size().height);
        };
        win.render_frame(cx);
        win.scroll(
            "data-detail-scroll",
            ScrollDelta::Pixels(point(px(0.), px(-10000.))),
            cx,
        );
        win.hover(cell(week_ago), cx);
        check_tip(win, week_ago);
        win.pointer_move(point(px(-1.), px(-1.)), None, cx);
        assert!(win.try_find("heatmap-tooltip").is_none());

        let mode = page.read(cx).trend_heat_mode_focus[0].clone();
        win.focus(&mode, cx);
        for _ in 0..4 {
            win.press("tab", cx);
            if win.find(cell(today)).focused() == Some(true) {
                break;
            }
        }
        assert_eq!(win.find(cell(today)).focused(), Some(true));
        check_tip(win, today);
        for (key, date) in [
            ("right", today),
            ("left", week_ago),
            ("ctrl-home", first),
            ("up", first),
            ("left", first),
            ("ctrl-end", today),
        ] {
            win.press(key, cx);
            assert_eq!(win.find(cell(date)).focused(), Some(true), "{key}");
            check_tip(win, date);
        }
        win.press("escape", cx);
        assert_eq!(win.find(cell(today)).focused(), Some(true));
        assert!(win.try_find("heatmap-tooltip").is_none());
        win.press("shift-tab", cx);
        assert_eq!(win.find(cell(today)).focused(), Some(false));
        win.press("tab", cx);
        assert_eq!(win.find(cell(today)).focused(), Some(true));
        check_tip(win, today);
    })
    .unwrap();
}

#[gpui_kit::test]
fn first_visit_presents_one_current_overview_and_recovers_failed_preparation(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    for status in [
        Prepared::Complete,
        Prepared::PendingHeat,
        Prepared::Invalidated,
        Prepared::FailedHeat,
    ] {
        let (client, requests) = Client::test_connection();
        let mut cache = DataCache::default();
        cache.prepare_first_visit(&client);
        cache.prepare_first_visit(&client);
        let [week, year]: [u64; 2] = reads(&client, &requests).try_into().unwrap();
        client.test_answer(week, trends("Prepared week"));
        if matches!(status, Prepared::Complete | Prepared::Invalidated) {
            client.test_answer(year, trends("Prepared year"));
        }
        if status == Prepared::Invalidated {
            client
                .activity_revision
                .set(client.activity_revision.get() + 1);
        }
        let (handle, page) = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |win, cx| {
                cx.new(|cx| {
                    let page = DataPage::new(client.clone(), cache, win, cx);
                    assert_eq!(page.ready_to_present(), status == Prepared::Complete);
                    page
                })
            })
            .unwrap()
        });
        cx.run_until_parked();
        if status == Prepared::FailedHeat {
            assert!(reads(&client, &requests).is_empty());
            client.test_reject(year, RequestError::Busy);
            cx.run_until_parked();
        }
        let follow_up = reads(&client, &requests);
        let expected = match status {
            Prepared::Invalidated | Prepared::FailedHeat => {
                let [week, year]: [u64; 2] = follow_up.try_into().unwrap();
                assert!(!cx.update(|cx| page.read(cx).ready_to_present()));
                client.test_answer(week, trends("Fresh week"));
                client.test_answer(year, trends("Fresh year"));
                ["Fresh week", "Fresh year"]
            }
            Prepared::Complete | Prepared::PendingHeat => {
                assert!(follow_up.is_empty());
                if status == Prepared::PendingHeat {
                    client.test_answer(year, trends("Prepared year"));
                }
                ["Prepared week", "Prepared year"]
            }
        };
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let frame = page.read(cx).frame.as_ref().unwrap();
            assert_eq!(
                [
                    frame.trend.series[0].name.as_str(),
                    frame.heat.series[0].name.as_str()
                ],
                expected,
            );
            assert!(win.try_find("open-range").is_some(), "{status:?}");
            win.remove_window();
        })
        .unwrap();
        assert!(reads(&client, &requests).is_empty());
    }
}

#[gpui_kit::test]
fn a_failed_cold_heatmap_keeps_a_retry_until_a_complete_frame_arrives(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, messages) = Client::test_connection();
    let (window, page) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    for fail in [true, true, false] {
        cx.run_until_parked();
        let mut pending = reads(&client, &messages);
        if pending.is_empty() {
            cx.run_until_parked();
            pending = reads(&client, &messages);
        }
        let [week, year]: [u64; 2] = pending.try_into().unwrap();
        client.test_answer(week, trends("Week"));
        if fail {
            client.test_reject(year, RequestError::Busy);
        } else {
            client.test_answer(year, trends("Year"));
        }
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(page.read(cx).frame.is_some(), !fail);
            assert_eq!(win.try_find("retry").is_some(), fail);
            assert_eq!(win.try_find("open-range").is_some(), !fail);
            if fail {
                win.click("retry", cx);
            } else {
                assert_eq!(
                    page.read(cx).frame.as_ref().unwrap().heat.series[0].name,
                    "Year"
                );
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn analysis_titles_keep_the_same_left_inset_in_both_views(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    use patina_activity_model::{Locale, SeriesKind, text};
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let locale = Locale::Es;
    client.locale.set(locale);
    let (handle, page) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    let settle = |cx: &mut TestAppContext| {
        for _ in 0..3 {
            cx.run_until_parked();
            for id in reads(&client, &requests) {
                client.test_answer(id, trends("Editor"));
            }
        }
    };
    for (width, height) in [(680., 480.), (830., 580.), (1280., 760.)] {
        cx.simulate_window_resize(handle, size(px(width), px(height)));
        let mut insets = Vec::new();
        for mode in [0usize, 1] {
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                win.within("data-view").click(("segment", mode), cx);
            })
            .unwrap();
            settle(cx);
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                let (card, titles): (&str, &[&str]) = if mode == 0 {
                    (
                        "data-overview",
                        &["overview-trend-heading", "overview-heat-heading"],
                    )
                } else {
                    ("data-destination", &["destination-heading"])
                };
                let left = win.find(card).bounds().left();
                insets.extend(titles.iter().map(|id| win.find(*id).bounds().left() - left));
            })
            .unwrap();
        }
        assert_eq!(insets.len(), 3);
        assert!(insets[0] >= px(8.));
        assert!(
            insets
                .iter()
                .all(|inset| (*inset - insets[0]).abs() <= px(1.)),
            "{insets:?}"
        );
    }

    let detail_geometry = |cx: &mut TestAppContext, kind| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(page.read(cx).data_kind, kind);
            let trend = win.find("destination-heading");
            let heatmap = win.find("destination-heat-heading");
            assert_eq!(
                trend.label(),
                Some(text(locale, "data.detailTrend").as_str())
            );
            assert_eq!(
                heatmap.label(),
                Some(text(locale, "data.detailHeatmap").as_str())
            );
            let selector = win.within("destination-mode").find(("segment", 0usize));
            (
                trend.bounds().size,
                heatmap.bounds().size,
                selector.bounds(),
            )
        })
        .unwrap()
    };
    let app_geometry = detail_geometry(cx, SeriesKind::App);
    for kind in [SeriesKind::Category, SeriesKind::Web] {
        cx.update_window(handle, |_, win, cx| {
            win.within("destination-mode")
                .click(("segment", kind as usize), cx);
        })
        .unwrap();
        settle(cx);
        assert_eq!(detail_geometry(cx, kind), app_geometry);
    }
}

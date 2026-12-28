use super::{Client, History};
use crate::test_support::{
    click_and_settle,
    fixtures::{answer_empty_today, history_day},
};
use gpui_kit::{AppContext, TestAppContext, WindowOptions};
use patina_activity_model::HistoryRecord;
use patina_desktop_protocol::{FromWindow, Reply, WindowRequest};
use std::sync::mpsc::Receiver;

use crate::windows::main::MainWindow;
use gpui_kit::{px, test::TestWindowExt};
use patina_desktop_protocol::RequestError;
mod detail_press;
mod scrolled_details;

fn wait_for_day(
    cx: &TestAppContext,
    client: &Client,
    requests: &Receiver<FromWindow>,
    expected: i64,
) -> u64 {
    for _ in 0..8 {
        cx.run_until_parked();
        for msg in requests.try_iter() {
            if let FromWindow::Request(id, request) = msg {
                match *request {
                    WindowRequest::HistoryModes(None) => {
                        client.test_answer(id, Reply::HistoryModes(([0; 2], false)))
                    }
                    WindowRequest::HistoryZoom(None) => client.test_answer(id, Reply::Zoom(4.)),
                    WindowRequest::DetailZoom(None) => client.test_answer(id, Reply::Zoom(24.)),
                    WindowRequest::History { day, .. } if day == expected => return id,
                    _ => panic!("unexpected request during history load"),
                }
            }
        }
    }
    panic!("history did not request date {expected}");
}

#[gpui_kit::test]
fn browser_sites_expand_inline_and_clear_when_changing_day(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, _requests) = Client::test_connection();
    let date = 86_400_000;
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            let page = cx.new(|cx| {
                let mut page = History::unstarted(client.clone(), date, None, false, cx);
                let mut data = history_day(date);
                data.apps = vec![
                    ("msedge.exe".into(), "Microsoft Edge".into(), 90_000),
                    ("editor.exe".into(), "Editor".into(), 45_000),
                ];
                data.browser_sites.insert(
                    "msedge.exe".into(),
                    vec![
                        ("docs.example.com".into(), 65_000),
                        ("mail.example.com".into(), 500),
                    ],
                );
                page.data = Some(data.into());
                page.modes_ready = true;
                page.web_enabled = true;
                page
            });
            cx.new(|_| scrolled_details::HistoryPage(page))
        })
        .unwrap()
    });
    cx.run_until_parked();
    let toggle = "browser-toggle-msedge.exe";
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("browser-toggle-editor.exe").is_none());
        assert!(win.try_find("browser-host-0").is_none());
        assert!(win.find(toggle).bounds().size.width > px(20.));
        assert_eq!(win.find(toggle).expanded(), Some(false));
    })
    .unwrap();
    click_and_settle(cx, window, toggle);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find(toggle).expanded(), Some(true));
        assert_eq!(win.find("browser-host-0").value(), Some("docs.example.com"));
        assert_eq!(win.find("browser-host-1").value(), Some("mail.example.com"));
        assert_eq!(win.find(("browser-time", 0usize)).value(), Some("1m 5s"));
        assert_eq!(win.find(("browser-time", 1usize)).value(), Some("<1s"));
        assert_eq!(win.find("browser-unknown-time").value(), Some("24s"));
        let first = win.find("browser-host-0").bounds();
        assert!(first.top() > win.find(toggle).bounds().bottom());
        assert!(first.bottom() <= win.find("browser-host-1").bounds().top());
        assert!(win.try_find("browser-sites-unknown").is_some());
        assert!(win.try_find("open-history-msedge.exe").is_some());
    })
    .unwrap();
    click_and_settle(cx, window, toggle);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("browser-host-0").is_none());
    })
    .unwrap();
    click_and_settle(cx, window, toggle);
    click_and_settle(cx, window, "prev-date");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("browser-host-0").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_splits_available_space_after_gaps_and_dividers(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let date = 86_400_000;
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            // Give the flex panels the full viewport, as the main window does.
            let page = cx.new(|cx| History::new(client.clone(), date, None, win, cx));
            cx.new(|_| scrolled_details::HistoryPage(page))
        })
        .unwrap()
    });
    let id = wait_for_day(cx, &client, &requests, date);
    client.test_answer(id, Reply::History(history_day(date)));
    cx.run_until_parked();
    cx.simulate_window_resize(window, gpui_kit::size(px(2048.), px(1104.)));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find("history-overview-track").bounds().size.height,
            px(48.)
        );
        let duration = win.find("history.summaryDuration").bounds();
        let divider = win.find("history-summary-divider").bounds();
        let span = win.find("history.activeSpan").bounds();
        let expected = (duration.size.width + span.size.width) * 0.35;
        assert!((duration.size.width - expected).abs() <= px(1.));
        assert_eq!(duration.right(), divider.left());
        assert_eq!(span.left() - divider.right(), px(16.));
        assert_eq!(divider.size.width, px(1.));
        win.toggle_fullscreen();
        win.render_frame(cx);
        assert!(win.try_find("history-summary-divider").is_none());
        assert_eq!(
            win.find("history-overview-track").bounds().size.height,
            px(60.)
        );
        for (top, bottom, share) in [
            ("history-timeline-panel", "history-lower-panels", 0.30),
            ("history-summary-panel", "history-activity-panel", 0.40),
        ] {
            let a = win.find(top).bounds();
            let b = win.find(bottom).bounds();
            let expected = (a.size.height + b.size.height) * share;
            assert!(a.bottom() < b.top() && a.size.height > px(0.));
            assert!(
                (a.size.height - expected).abs() <= px(1.),
                "{top}: {a:?}, {bottom}: {b:?}"
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_press_completes_enabled_overviews_once_before_committing(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let date = chrono::Local::now().timestamp_millis();
    let mut cache = super::HistoryCache::default();
    let press = cx
        .update(|cx| History::prepare_on_press(client.clone(), &cache, date, cx))
        .unwrap();
    let mut sources = Vec::new();
    for _ in 0..3 {
        cx.run_until_parked();
        for message in requests.try_iter() {
            if let FromWindow::Request(id, request) = message {
                match *request {
                    WindowRequest::HistoryModes(None) => {
                        client.test_answer(id, Reply::HistoryModes(([2, 2], true)))
                    }
                    WindowRequest::HistoryZoom(None) => client.test_answer(id, Reply::Zoom(6.0)),
                    WindowRequest::History {
                        day: selected,
                        app: None,
                        titles: false,
                        web,
                    } => {
                        assert_eq!(selected, date);
                        sources.push(web);
                        client.test_answer(id, Reply::History(history_day(date)));
                    }
                    _ => {}
                }
            }
        }
    }
    assert_eq!(sources, [false, true]);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(16));
    assert!(!requests.try_iter().any(|msg| matches!(msg, FromWindow::Request(_, req) if matches!(*req, WindowRequest::History {..}))));
    cx.update_window(window, |_, win, cx| {
        let view = press
            .into_history(&client, date, &mut cache, win, cx)
            .unwrap();
        view.update(cx, |page, _| {
            assert!(page.ready_to_present() && page.web_data.is_some());
            assert!(page.by_web && page.timeline_web);
            assert_eq!(page.hours, 6.);
            cache = page.take_cache();
        });
        assert!(History::prepare_on_press(client.clone(), &cache, date, cx).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn switching_timeline_legends_shows_the_selected_names_and_colors(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let date = 86_400_000;
    let (window, history) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| History::new(client.clone(), date, None, win, cx))
        })
        .unwrap()
    });
    let id = wait_for_day(cx, &client, &requests, date);
    let mut data = history_day(date);
    data.apps = vec![("editor.exe".into(), "Editor alias".into(), 60_000)];
    data.categories = vec![("editor.exe".into(), 60_000)];
    data.colors.insert("editor.exe".into(), 0x2050b0);
    data.category_colors.insert("editor.exe".into(), 0xb05020);
    data.records.push(HistoryRecord {
        key: "editor.exe".into(),
        name: "Editor alias".into(),
        category: "Original".into(),
        start: date,
        end: date + 60_000,
        group_duration: 60_000,
        group_id: 0,
        current: false,
        titles: vec![],
    });
    data.category_segments
        .insert(0, vec![(date, date + 60_000, "editor.exe".into())]);
    client.test_answer(id, Reply::History(data));
    for _ in 0..3 {
        cx.run_until_parked();
        for message in requests.try_iter() {
            if let FromWindow::Request(id, request) = message {
                match *request {
                    WindowRequest::Icons(_) => client.test_answer(id, Reply::Icons(vec![])),
                    WindowRequest::HistoryModes(None) => {
                        client.test_answer(id, Reply::HistoryModes(([0; 2], false)))
                    }
                    WindowRequest::HistoryZoom(None) => client.test_answer(id, Reply::Zoom(4.)),
                    _ => {}
                }
            }
        }
    }
    for (index, (label, rgb)) in [
        ("Editor alias", 0x2050b0),
        ("editor.exe", 0xb05020),
        ("Editor alias", 0x2050b0),
    ]
    .into_iter()
    .enumerate()
    {
        cx.update_window(window, |_, win, cx| {
            if index != 0 {
                win.click("timeline-mode", cx);
            }
            win.render_frame(cx);
            let colors = client.palette(win);
            let dark = client.dark(win);
            let expected = quietpro::activity_display_color(rgb, colors.canvas, dark);
            let timeline = history.update(cx, |view, cx| {
                view.day_timeline(view.timeline_data(), colors, dark, 1., cx)
            });
            assert_eq!(timeline.legends, [(label.into(), expected)]);
            assert_eq!(timeline.segments.len(), 1);
            assert_eq!(timeline.segments[0].color, expected);
            assert!(timeline.segments[0].description.starts_with(label));
            let header_action = win.find("timeline-mode").bounds().scale(win.scale_factor());
            let size = px(quietpro::LEGEND_DOT_SIZE).scale(win.scale_factor());
            assert!(win.painted_quads().iter().any(|quad| {
                let bounds = quad.bounds;
                bounds.size.width == size
                    && bounds.size.height == size
                    && bounds.center().y >= header_action.top()
                    && bounds.center().y <= header_action.bottom()
                    && bounds.right() <= header_action.left()
                    && quad.background == expected.into()
            }));
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn first_history_reads_overlap_and_only_confirmed_modes_add_a_web_overview(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let date = 86_400_000;
    for (explicit_web, enabled) in [
        (false, Some(true)),
        (false, Some(false)),
        (false, None),
        (true, None),
    ] {
        let (client, requests) = Client::test_connection();
        let (window, history) = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |win, cx| {
                let target = explicit_web.then(|| ("example.test".into(), "Example".into()));
                cx.new(|cx| {
                    History::new_source(client.clone(), date, target, explicit_web, win, cx)
                })
            })
            .unwrap()
        });
        cx.run_until_parked();
        let mut mode = None;
        let mut zoom = None;
        let mut app = None;
        for message in requests.try_iter() {
            if let FromWindow::Request(id, request) = message {
                let slot = match *request {
                    WindowRequest::HistoryModes(None) => &mut mode,
                    WindowRequest::HistoryZoom(None) if !explicit_web => &mut zoom,
                    WindowRequest::DetailZoom(None) if explicit_web => &mut zoom,
                    WindowRequest::History {
                        day, web: false, ..
                    } if !explicit_web && day == date => &mut app,
                    _ => panic!("unexpected read before history mode resolved"),
                };
                assert!(slot.replace(id).is_none());
            }
        }
        assert_eq!(app.is_some(), !explicit_web);
        if let Some(app) = app {
            client.test_answer(app, Reply::History(history_day(date)));
        }
        client.test_answer(zoom.unwrap(), Reply::Zoom(4.));
        cx.run_until_parked();
        assert!(requests.try_iter().next().is_none());
        assert!(cx.update(|cx| history.read(cx).data.is_none()));
        if enabled == Some(false) {
            client
                .activity_revision
                .set(client.activity_revision.get() + 1);
        }
        if let Some(enabled) = enabled {
            let saved = if enabled { [0; 2] } else { [1; 2] };
            client.test_answer(mode.unwrap(), Reply::HistoryModes((saved, enabled)));
        } else {
            client.test_reject(mode.unwrap(), RequestError::Busy);
        }
        cx.run_until_parked();
        if enabled == Some(false) {
            assert!(cx.update(|cx| history.read(cx).data.is_none()));
            let fresh = wait_for_day(cx, &client, &requests, date);
            client.test_answer(fresh, Reply::History(history_day(date)));
            cx.run_until_parked();
            assert!(cx.update(|cx| history.read(cx).by_category && history.read(cx).timeline_categories));
        }
        if enabled == Some(true) || explicit_web {
            let FromWindow::Request(id, request) = requests.try_recv().unwrap() else {
                panic!("missing website history");
            };
            assert!(
                matches!(*request, WindowRequest::History { web: true, ref app, day, .. }
                if day == date && app.as_deref() == explicit_web.then_some("example.test"))
            );
            client.test_answer(id, Reply::History(history_day(date)));
            cx.run_until_parked();
        }
        assert!(requests.try_iter().next().is_none());
        cx.update_window(window, |_, win, cx| {
            assert_eq!(history.read(cx).data.as_ref().unwrap().start, date);
            assert_eq!(history.read(cx).web_data.is_some(), enabled == Some(true));
            win.render_frame(cx);
            assert!(win.try_find("detail-app-usage").is_none());
            win.remove_window();
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn history_favicon_refresh_coalesces_replacements_and_cancels_on_day_change(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, _requests) = Client::test_connection();
    let date = 86_400_000;
    let sites = |embedded| {
        let mut day = history_day(date);
        day.favicons
            .insert("csv.example".into(), "http://csv.example/icon".into());
        day.favicons
            .insert("old.example".into(), "https://old.example/icon".into());
        if embedded {
            day.favicons.insert(
                "local.example".into(),
                format!(
                    "data:image/png;base64,{}",
                    crate::test_support::fixtures::RANKING_ICON_PNG
                ),
            );
        }
        day
    };
    let page =
        cx.update(|cx| cx.new(|cx| History::unstarted(client.clone(), date, None, false, cx)));
    cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.web_data = Some(sites(false).into());
            p.load_favicons(cx);
            assert!(p.favicon_read.is_none());
        })
    });
    cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.web_data = Some(sites(true).into());
            p.load_favicons(cx);
            assert!(p.favicon_read.is_some());
            p.change_day(date * 2, cx);
            assert!(p.favicon_read.is_none());
        })
    });
    cx.run_until_parked();
    cx.update(|cx| {
        page.update(cx, |p, cx| {
            assert!(p.icons.is_empty());
            p.web_data = Some(sites(true).into());
            p.load_favicons(cx);
            // A second snapshot arrives before the first decode has completed.
            let mut next = sites(true);
            let png = next.favicons["local.example"].clone();
            next.favicons.insert("old.example".into(), png.clone());
            next.favicons.insert("activity:anonymous".into(), png);
            next.favicons.insert(
                "bad.example".into(),
                "data:image/png;base64,bm90LWFuLWltYWdl".into(),
            );
            p.web_data = Some(next.into());
            p.load_favicons(cx);
            assert!(p.favicon_refresh_pending);
        })
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let p = page.read(cx);
        assert!(p.favicon_read.is_none());
        assert!(!p.favicon_refresh_pending);
        assert_eq!(p.icons.len(), 2);
        assert!(p.icons.contains_key("local.example"));
        assert!(p.icons.contains_key("old.example"));
    });
}

#[gpui_kit::test]
fn failed_mode_read_keeps_the_day_but_never_writes_or_caches_unknown_modes(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let date = 86_400_000;
    let open = |cx: &TestAppContext, date, cache| {
        cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
                cx.new(|cx| History::new(client.clone(), date, None, win, cx).with_cache(cache))
            })
            .unwrap()
        })
    };
    let answer = |cx: &TestAppContext, saved: Option<[u8; 2]>| {
        cx.run_until_parked();
        let mut read_modes = false;
        for event in requests.try_iter() {
            if let FromWindow::Request(id, request) = event {
                match *request {
                    WindowRequest::HistoryModes(None) => {
                        read_modes = true;
                        if let Some(modes) = saved {
                            client.test_answer(id, Reply::HistoryModes((modes, false)));
                        } else {
                            client.test_reject(id, RequestError::Busy);
                        }
                    }
                    WindowRequest::HistoryZoom(None) => client.test_answer(id, Reply::Zoom(4.)),
                    WindowRequest::History {
                        day, web: false, ..
                    } => {
                        client.test_answer(id, Reply::History(history_day(day)));
                    }
                    _ => panic!("unexpected request before changing the distribution"),
                }
            }
        }
        assert!(read_modes);
        cx.run_until_parked();
    };
    let (window, page) = open(cx, date, Default::default());
    answer(cx, None);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(page.read(cx).ready_to_present() && !page.read(cx).modes_ready);
        win.within("distribution-mode")
            .click(("segment", 1usize), cx);
        page.update(cx, |p, cx| p.change_day(date * 2, cx));
    })
    .unwrap();
    answer(cx, None);
    let cache = cx.update(|cx| page.update(cx, |p, _| p.take_cache()));
    cx.update_window(window, |_, win, _| win.remove_window())
        .unwrap();
    let (window, page) = open(cx, date * 2, cache);
    answer(cx, None);
    cx.update_window(window, |_, win, cx| {
        assert!(!page.read(cx).modes_ready);
        win.render_frame(cx);
        win.click("retry-history", cx);
    })
    .unwrap();
    answer(cx, Some([1, 1]));
    cx.update_window(window, |_, win, cx| {
        assert_eq!(page.read(cx).modes(), [1, 1]);
        win.render_frame(cx);
        win.within("distribution-mode")
            .click(("segment", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let FromWindow::Request(id, request) = requests.try_recv().unwrap() else {
        panic!("expected the two confirmed modes");
    };
    assert!(matches!(
        *request,
        WindowRequest::HistoryModes(Some([0, 1]))
    ));
    client.test_answer(id, Reply::HistoryModes(([0, 1], false)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, _| win.remove_window())
        .unwrap();
    let (_, reopened) = open(cx, date, Default::default());
    answer(cx, Some([0, 1]));
    cx.update(|cx| {
        assert_eq!(reopened.read(cx).modes(), [0, 1]);
        assert!(!reopened.read(cx).web_enabled);
    });
}

#[gpui_kit::test]
fn late_history_response_cannot_replace_the_selected_day(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let first = 86_400_000;
    let second = 2 * first;
    let open = |cx: &TestAppContext, date: i64| {
        cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| {
                    History::new(
                        client.clone(),
                        date,
                        Some(("example".into(), "Example".into())),
                        window,
                        cx,
                    )
                })
            })
            .unwrap()
        })
    };
    let (window, view) = open(cx, first);
    let old = wait_for_day(cx, &client, &requests, first);
    cx.update(|cx| view.update(cx, |history, cx| history.change_day(second, cx)));
    let current = wait_for_day(cx, &client, &requests, second);
    let mut detail_day = history_day(second);
    detail_day.apps = vec![
        ("example".into(), "Example".into(), 60_000),
        ("another".into(), "Another".into(), 30_000),
    ];
    client.test_answer(current, Reply::History(detail_day));
    cx.run_until_parked();
    let FromWindow::Request(id, request) = requests.try_recv().unwrap() else {
        panic!("expected the detail icon request");
    };
    assert!(matches!(*request, WindowRequest::Icons(keys) if keys == ["example"]));
    client.test_answer(id, Reply::Icons(vec![]));
    cx.run_until_parked();
    client.test_answer(old, Reply::History(history_day(first)));
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(view.read(cx).date, second);
        assert_eq!(view.read(cx).data.as_ref().unwrap().start, second);
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("detail-app-usage").label(), Some("— uses ･ 1 min"));
        win.find("Daily use count unavailable");
    })
    .unwrap();

    cx.update(|cx| view.update(cx, |history, cx| history.change_day(first, cx)));
    let closing = wait_for_day(cx, &client, &requests, first);
    let weak = view.downgrade();
    drop(view);
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|_| weak.upgrade().is_none()));
    let (_, reopened) = open(cx, second);
    let fresh = wait_for_day(cx, &client, &requests, second);
    client.test_answer(closing, Reply::History(history_day(first)));
    cx.run_until_parked();
    cx.update(|cx| assert!(reopened.read(cx).data.is_none()));
    client.test_answer(fresh, Reply::History(history_day(second)));
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(reopened.read(cx).data.as_ref().unwrap().start, second));
}

#[gpui_kit::test]
fn open_timeline_blocks_its_background_tooltip(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let date = 86_400_000;
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| History::new(client.clone(), date, None, win, cx))
        })
        .unwrap()
    });
    let id = wait_for_day(cx, &client, &requests, date);
    client.test_answer(id, Reply::History(history_day(date)));
    cx.run_until_parked();
    let tips = crate::test_support::observe_tooltips(cx);
    let hover = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| win.hover("records", cx))
            .unwrap()
    };
    let name = patina_i18n::text(client.locale.get(), "history.openTimeline");
    hover(cx);
    crate::test_support::assert_tooltip(cx, &tips, Some(&name));
    cx.update_window(window, |_, win, cx| win.click("records", cx))
        .unwrap();
    hover(cx);
    crate::test_support::assert_tooltip(cx, &tips, None);
    cx.update_window(window, |_, win, cx| win.click("close-records", cx))
        .unwrap();
    hover(cx);
    crate::test_support::assert_tooltip(cx, &tips, Some(&name));
}

#[gpui_kit::test]
fn overview_keeps_its_layout_and_only_restores_the_selected_day(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let layout = |cx: &mut TestAppContext, editor: bool| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.try_find("open-history-editor.exe").is_some(), editor);
            [
                "history-overview",
                "timeline-mode",
                "history.activeSpan",
                "history-hourly-chart",
                "history-apps",
            ]
            .map(|id| win.find(id).bounds())
        })
        .unwrap()
    };
    let next_read = |cx: &TestAppContext| {
        for _ in 0..8 {
            cx.run_until_parked();
            let mut overview = None;
            for message in requests.try_iter() {
                if let FromWindow::Request(id, request) = message {
                    match *request {
                        WindowRequest::HistoryModes(None) => {
                            client.test_answer(id, Reply::HistoryModes(([0; 2], false)))
                        }
                        WindowRequest::HistoryZoom(None) => client.test_answer(id, Reply::Zoom(4.)),
                        WindowRequest::History {
                            day,
                            app: None,
                            web: false,
                            ..
                        } => {
                            assert!(overview.replace((id, day)).is_none(), "duplicate overview");
                        }
                        WindowRequest::History { .. } => panic!("unexpected history source"),
                        _ => {}
                    }
                }
            }
            if let Some(request) = overview {
                return request;
            }
        }
        panic!("missing overview request");
    };
    let waiting_on_previous_page = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("history-overview").is_none());
            assert!(win.try_find("date-picker").is_none());
        })
        .unwrap();
    };
    let populated_day = |date| {
        let local = chrono::DateTime::from_timestamp_millis(date)
            .unwrap()
            .with_timezone(&chrono::Local);
        let mut data = history_day(
            local
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_local_timezone(chrono::Local)
                .earliest()
                .unwrap()
                .timestamp_millis(),
        );
        data.apps
            .push(("editor.exe".into(), "Editor".into(), 60_000));
        for hour in [8, 11, 12, 18] {
            data.hours[hour] = 15_000;
        }
        data.category_hours.insert("work".into(), data.hours);
        data
    };
    click_and_settle(cx, window, "history.title");
    let (first, date) = next_read(cx);
    waiting_on_previous_page(cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    waiting_on_previous_page(cx);
    client.test_answer(first, Reply::History(populated_day(date)));
    cx.run_until_parked();
    let icons = requests
        .try_iter()
        .find_map(|m| match m {
            FromWindow::Request(id, request) if matches!(*request, WindowRequest::Icons(_)) => {
                Some(id)
            }
            _ => None,
        })
        .unwrap();
    waiting_on_previous_page(cx);
    client.test_answer(icons, Reply::Icons(vec![]));
    cx.run_until_parked();
    let ready = layout(cx, true);
    assert!(
        ready
            .iter()
            .all(|b| b.size.height > px(0.) && b.size.width > px(0.))
    );
    let caption = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find("date-picker").label().unwrap().to_owned()
        })
        .unwrap()
    };
    let today_caption = caption(cx);

    click_and_settle(cx, window, "prev-date");
    let (previous, yesterday) = next_read(cx);
    assert!(yesterday < date);
    assert_eq!(layout(cx, true), ready);
    assert_eq!(caption(cx), today_caption);
    click_and_settle(cx, window, "prev-date");
    let (earlier, earlier_date) = next_read(cx);
    assert!(earlier_date < yesterday);
    client.test_answer(previous, Reply::History(history_day(yesterday)));
    cx.run_until_parked();
    assert_eq!(layout(cx, true), ready);
    assert_eq!(caption(cx), today_caption);
    let start = populated_day(earlier_date).start;
    client.test_answer(earlier, Reply::History(history_day(start)));
    cx.run_until_parked();
    assert_eq!(layout(cx, false), ready);
    assert_ne!(caption(cx), today_caption);
    click_and_settle(cx, window, "next-date");
    let _previous = next_read(cx);
    click_and_settle(cx, window, "next-date");
    let (_, restored_date) = next_read(cx);
    assert_eq!(
        populated_day(restored_date).start,
        populated_day(date).start
    );
    assert_eq!(layout(cx, true), ready);
    assert_eq!(caption(cx), today_caption);

    click_and_settle(cx, window, "dashboard.title");
    click_and_settle(cx, window, "history.title");
    assert_eq!(layout(cx, true), ready);
    let (refresh, _) = next_read(cx);
    client.test_reject(refresh, RequestError::Busy);
    cx.run_until_parked();
    assert_eq!(layout(cx, true), ready);
    click_and_settle(cx, window, "retry-history");
    let (retry, _) = next_read(cx);
    client.test_answer(retry, Reply::History(populated_day(date)));
    cx.run_until_parked();
    for message in requests.try_iter() {
        if let FromWindow::Request(id, req) = message
            && matches!(*req, WindowRequest::Icons(_))
        {
            client.test_answer(id, Reply::Icons(vec![]));
        }
    }
    cx.run_until_parked();
    if !client.navigation.get().hourly_by_category {
        click_and_settle(cx, window, "history-hour-mode");
    }
    for (width, height, scale) in [(1080., 720., 1.), (860., 600., 1.25), (1600., 900., 1.5)] {
        cx.simulate_window_scale_factor_change(window, scale);
        cx.simulate_window_resize(window, gpui_kit::size(px(width), px(height)));
        for hour in [8usize, 11, 12, 18] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let column = ("hour", hour);
                let bar = win.find(column).bounds();
                // The previous hour's scrollable tooltip can cover this column's center.
                win.dispatch_event(
                    gpui_kit::PlatformInput::MouseMove(gpui_kit::MouseMoveEvent {
                        position: gpui_kit::point(bar.center().x, bar.top() + px(1.)),
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                let tooltip = win.find("history-hour-tooltip");
                let tip = tooltip.bounds();
                assert_eq!(tooltip.label(), win.find(column).value());
                let chart = win.find("history-hourly-chart").bounds();
                crate::test_support::assert_hour_axis_fits(win);
                assert!(
                    tip.left() >= chart.left() - px(1.)
                        && tip.right() <= chart.right() + px(1.)
                        && tip.top() >= chart.top() - px(1.)
                        && tip.bottom() <= chart.bottom() + px(1.),
                    "{width}×{height} hour {hour}: chart {chart:?}, bar {bar:?}, tip {tip:?}"
                );
                assert!(if hour < 12 {
                    tip.left() >= bar.right() - px(1.)
                } else {
                    tip.right() <= bar.left() + px(1.)
                });
                assert!((bar.bottom() - tip.bottom() - px(4.)).abs() <= px(1.));
            })
            .unwrap();
        }
    }
    click_and_settle(cx, window, "dashboard.title");
    drop(client.edit_app(
        "editor.exe".into(),
        patina_activity_model::AppEdit::Name("Changed".into()),
    ));
    click_and_settle(cx, window, "history.title");
    waiting_on_previous_page(cx);
    let (abandoned, selected) = next_read(cx);
    click_and_settle(cx, window, "dashboard.title");
    client.test_answer(
        abandoned,
        Reply::History(history_day(populated_day(selected).start)),
    );
    cx.run_until_parked();
    waiting_on_previous_page(cx);
    click_and_settle(cx, window, "history.title");
    let (failed, _) = next_read(cx);
    client.test_reject(failed, RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.find("retry-history");
        win.find("history-overview");
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_context_key_renames_and_escape_returns_to_the_app(cx: &mut TestAppContext) {
    use crate::test_support::fixtures::next_request;
    use patina_activity_model::{AppRule, ClassificationRules};
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let date = 86_400_000;
    let (window, history) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| History::new(client.clone(), date, None, win, cx))
        })
        .unwrap()
    });
    let id = wait_for_day(cx, &client, &requests, date);
    let mut data = history_day(date);
    data.apps = vec![
        ("editor.exe".into(), "Editor".into(), 60_000),
        ("activity:anonymous".into(), "Anonymous".into(), 30_000),
    ];
    client.test_answer(id, Reply::History(data));
    for _ in 0..3 {
        cx.run_until_parked();
        for message in requests.try_iter() {
            if let FromWindow::Request(id, request) = message {
                match *request {
                    WindowRequest::Icons(_) => client.test_answer(id, Reply::Icons(vec![])),
                    WindowRequest::HistoryModes(None) => {
                        client.test_answer(id, Reply::HistoryModes(([0; 2], false)))
                    }
                    WindowRequest::HistoryZoom(None) => client.test_answer(id, Reply::Zoom(4.)),
                    _ => {}
                }
            }
        }
    }
    let focus = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("open-history-activity:anonymous").is_none());
            win.click("open-history-editor.exe", cx);
            let focus = win.focused(cx).unwrap();
            win.press("shift-f10", cx);
            focus
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.find("quick-edit");
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let _ = requests.try_iter().count();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(history.read(cx).quick_edit.is_none());
        assert!(win.try_find("quick-edit").is_none());
        assert!(focus.is_focused(win));
        win.press("menu", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let id = next_request(&requests, |r| matches!(r, WindowRequest::Rules));
    client.test_answer(
        id,
        Reply::Rules(ClassificationRules {
            websites: Default::default(),
            web_enabled: false,
            web_mode: false,
            titles_enabled: true,
            apps: vec![AppRule {
                exe: "editor.exe".into(),
                name: "Editor".into(),
                original_name: Some("Editor".into()),
                category: "other".into(),
                color: String::new(),
                track: true,
                titles: true,
                original: None,
            }],
            app_links: Default::default(),
            categories: vec![],
            category_colors: Default::default(),
            category_color_overrides: Default::default(),
            category_default_colors: Default::default(),
        }),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("down", cx);
        win.press("enter", cx);
        win.render_frame(cx);
        win.find("save-quick-name");
        win.input("Writer", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let write = next_request(
        &requests,
        |r| matches!(r, WindowRequest::SaveRules(apps, None, _, _) if apps.len() == 1 && apps[0].name == "Writer" && apps[0].exe == "editor.exe"),
    );
    client.test_answer(write, Reply::Done);
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(history.read(cx).quick_edit.is_none());
        assert!(focus.is_focused(win));
    })
    .unwrap();
}

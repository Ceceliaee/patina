use super::*;
use crate::test_support::click_and_settle;
use crate::test_support::fixtures::answer_empty_today;
use gpui_kit::InputEvent as _;

const LONG_TITLE: &str = "Document 0000 — reviewing the project proposal, implementation schedule, and release checklist with the team";

mod refresh;

pub(super) fn title_report(count: usize) -> Reply {
    use patina_activity_model::window_titles::{TitleReport, TitleUsage};
    Reply::TitleUsage(TitleReport {
        last_sample: None,
        titles_enabled: true,
        capture: (0..count.min(2))
            .map(|i| (format!("app{i}.exe"), true))
            .collect(),
        rows: (0..count)
            .map(|i| TitleUsage {
                app: format!("app{}.exe", i % 2),
                name: if i % 2 == 0 {
                    "Reader".into()
                } else {
                    "Writer".into()
                },
                title: if i == 0 {
                    LONG_TITLE.into()
                } else {
                    format!("Document {:04}", i / 2)
                },
                duration: 30_000,
                interval_count: 3,
                intervals_hash: None,
            })
            .collect(),
    })
}

fn title_request(requests: &Receiver<FromWindow>) -> (u64, Option<(i64, i64)>) {
    let mut reads = requests.try_iter().filter_map(|message| match message {
        FromWindow::Request(id, request) => match *request {
            WindowRequest::TitleUsage(range) => Some((id, range.dates)),
            _ => None,
        },
        _ => None,
    });
    let request = reads.next().expect("one title report for the new range");
    assert!(reads.next().is_none());
    request
}

pub(super) fn next_title_read(requests: &Receiver<FromWindow>) -> u64 {
    title_request(requests).0
}

/// Inspect the rendered row identities. Filtering may preserve row indices or compact them.
pub(super) fn assert_title_page_rows(
    window: &mut Window,
    cx: &mut gpui_kit::App,
    expected: &[usize],
    phase: &str,
) {
    window.render_frame(cx);
    for id in [
        "title-search",
        "blocked-titles",
        "open-range",
        "usage-title-headings",
    ] {
        assert!(
            window.try_find(id).is_some(),
            "{phase}: missing title page control {id}"
        );
    }
    let Reply::TitleUsage(seed) = title_report(4) else {
        unreachable!()
    };
    let actual: Vec<_> = (0..4usize)
        .filter_map(|i| {
            window.try_find(("usage-title", i))?;
            let row = window.within(("usage-title", i));
            Some((
                row.find("icon").label().unwrap().to_owned(),
                row.find(("usage-title-caption", i))
                    .value()
                    .unwrap()
                    .to_owned(),
            ))
        })
        .collect();
    let expected: Vec<_> = expected
        .iter()
        .map(|i| {
            let row = &seed.rows[*i];
            (row.name.clone(), row.title.clone())
        })
        .collect();
    assert_eq!(actual, expected, "{phase}: unexpected visible title rows");
}

#[gpui_kit::test]
fn title_ranges_offer_relative_shortcuts_and_pick_or_step_one_day(cx: &mut TestAppContext) {
    use super::super::{DataPage, DataView, MainNavigation, noon};
    use chrono::NaiveDate;

    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.locale.set(patina_activity_model::Locale::ZhCn);
    client.navigation.set(MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    let (handle, _) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    cx.run_until_parked();
    let check_read = |cx: &mut TestAppContext, dates: Option<(NaiveDate, NaiveDate)>| {
        let (id, range) = title_request(&requests);
        assert_eq!(
            range,
            dates.map(|(a, b)| (noon(a).unwrap(), noon(b).unwrap()))
        );
        client.test_answer(id, title_report(0));
        cx.run_until_parked();
    };
    let click = |id: &'static str, cx: &mut TestAppContext| click_and_settle(cx, handle, id);
    let caption = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.find("open-range").value().unwrap().to_owned()
        })
        .unwrap()
    };
    let today = Local::now().date_naive();
    let yesterday = today - Days::new(1);
    let seven = Some((today - Days::new(6), today));
    check_read(cx, Some((today, today)));
    assert_eq!(caption(cx), "今天");
    for (button, label, dates) in [
        ("range-prev", "昨天", Some((yesterday, yesterday))),
        ("range-prev", "累计", None),
        ("range-next", "昨天", Some((yesterday, yesterday))),
        ("range-next", "今天", Some((today, today))),
        ("range-next", "近 7 天", seven),
        (
            "range-next",
            "近 30 天",
            Some((today - Days::new(29), today)),
        ),
    ] {
        click(button, cx);
        check_read(cx, dates);
        assert_eq!(caption(cx), label);
    }
    cx.update_window(handle, |_, win, _| {
        assert_eq!(win.find("range-next").disabled(), Some(true));
    })
    .unwrap();

    click("open-range", cx);
    assert_eq!(caption(cx), "自定义");
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let footer = win.find("apply-dates").bounds();
        for key in ["enter", "left", "left", "enter"] {
            win.press(key, cx);
        }
        win.render_frame(cx);
        assert_eq!(win.find("apply-dates").bounds(), footer);
    })
    .unwrap();
    click("apply-dates", cx);
    check_read(cx, Some((today - Days::new(2), today)));
    click("open-range", cx);
    for mode in ["日", "周", "月", "年"] {
        click("range-next", cx);
        assert_eq!(caption(cx), mode);
    }
    for mode in ["月", "周", "日"] {
        click("range-prev", cx);
        assert_eq!(caption(cx), mode);
    }
    click_and_settle(cx, handle, SharedString::from(format!("range-{today}")));
    check_read(cx, Some((today, today)));
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("data-range-picker").is_none());
        assert_eq!(win.find("range-next").disabled(), Some(true));
    })
    .unwrap();
    click("range-prev", cx);
    check_read(cx, Some((yesterday, yesterday)));
    click("range-next", cx);
    check_read(cx, Some((today, today)));

    click("reset-range", cx);
    check_read(cx, Some((today, today)));
    assert_eq!(caption(cx), "今天");
    click("open-range", cx);
    click("range-next", cx);
    cx.update_window(handle, |_, win, cx| {
        win.press("left", cx);
        win.press("enter", cx);
        win.render_frame(cx);
        assert!(win.try_find("data-range-picker").is_none());
    })
    .unwrap();
    cx.run_until_parked();
    check_read(cx, Some((yesterday, yesterday)));
}

#[gpui_kit::test]
fn title_ranges_stay_independent_of_overview_and_detail(cx: &mut TestAppContext) {
    use super::super::{DataPage, DataView, MainNavigation, noon};
    use patina_activity_model::Locale;
    cx.update(gpui_kit::init);
    for (start, other) in [
        (DataView::Overview, DataView::Detail),
        (DataView::Detail, DataView::Overview),
    ] {
        let (client, requests) = Client::test_connection();
        client.locale.set(Locale::ZhCn);
        client.navigation.set(MainNavigation {
            data_view: start,
            ..Default::default()
        });
        let (window, _) = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |win, cx| {
                cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
            })
            .unwrap()
        });
        let settle_trends = |cx: &mut TestAppContext| {
            for _ in 0..3 {
                cx.run_until_parked();
                for id in reads(&client, &requests) {
                    client.test_answer(id, trends("Editor"));
                }
            }
            cx.run_until_parked();
        };
        let switch = |tab: DataView, cx: &mut TestAppContext| {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.within("data-view").click(("segment", tab as usize), cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let check = |label: &str, cx: &mut TestAppContext| {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(win.find("open-range").value(), Some(label));
            })
            .unwrap();
        };
        let answer_day = |day, cx: &mut TestAppContext| {
            let stamp = noon(day).unwrap();
            let (id, range) = title_request(&requests);
            assert_eq!(range, Some((stamp, stamp)));
            client.test_answer(id, title_report(0));
            cx.run_until_parked();
        };
        settle_trends(cx);
        check("近 7 天", cx);
        switch(DataView::Titles, cx);
        let today = Local::now().date_naive();
        answer_day(today, cx);
        check("今天", cx);
        click_and_settle(cx, window, "range-prev");
        answer_day(today - Days::new(1), cx);
        check("昨天", cx);

        switch(start, cx);
        settle_trends(cx);
        check("近 7 天", cx);
        click_and_settle(cx, window, "range-next");
        settle_trends(cx);
        check("近 30 天", cx);
        switch(DataView::Titles, cx);
        check("昨天", cx);
        switch(other, cx);
        settle_trends(cx);
        check("近 7 天", cx);
        switch(start, cx);
        settle_trends(cx);
        check("近 30 天", cx);
        cx.update_window(window, |_, win, _| win.remove_window())
            .unwrap();
    }
}

#[gpui_kit::test]
fn finished_title_ranges_refresh_only_after_changes(cx: &mut TestAppContext) {
    use super::super::{DataPage, DataView, range_picker::RangeSelection};
    use patina_activity_model::{
        AppLinkEdit, AppRule, Locale, StorageRequest, views::storage::StorageReply,
    };
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(super::super::MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    let yesterday = Local::now().date_naive() - Days::new(1);
    let (handle, page) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    cx.update_window(handle, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    let live = next_title_read(&requests);
    cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.ranges[DataView::Titles as usize].chosen =
                Some(RangeSelection::Custom(yesterday, yesterday));
            p.load_panel(false, cx);
        })
    });
    cx.run_until_parked();
    let settle = |cx: &mut TestAppContext, count| {
        client.test_answer(next_title_read(&requests), title_report(count));
        cx.run_until_parked();
        assert!(reads(&client, &requests).is_empty());
        cx.run_until_parked();
    };
    settle(cx, 4);
    client.test_answer(live, title_report(0));
    cx.run_until_parked();
    for _ in 0..2 {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(30));
        cx.run_until_parked();
        assert!(
            requests.try_iter().next().is_none(),
            "a closed range was read again"
        );
    }
    for change in 0..5 {
        match change {
            0 => drop(client.storage(StorageRequest::Import {
                path: "test.csv".into(),
                fingerprint: "fixture".into(),
            })),
            1 => drop(client.storage(StorageRequest::DeleteBatch("imported".into()))),
            2 => drop(client.save_classification_rules(
                vec![],
                None,
                vec![AppLinkEdit {
                    member: "app1.exe".into(),
                    parent: Some("app0.exe".into()),
                    original: None,
                }],
                vec![],
            )),
            3 => drop(client.save_classification_rules(
                vec![AppRule {
                    exe: "app0.exe".into(),
                    name: "Reader".into(),
                    original_name: Some("Reader".into()),
                    category: "other".into(),
                    color: String::new(),
                    track: false,
                    titles: false,
                    original: None,
                }],
                None,
                vec![],
                vec![],
            )),
            _ => client.locale.set(Locale::ZhCn),
        }
        if change < 4 {
            let FromWindow::Request(id, _) = requests.try_recv().unwrap() else {
                panic!("missing edit")
            };
            client.test_answer(
                id,
                if change < 2 {
                    Reply::Storage(StorageReply::Done)
                } else {
                    Reply::Done
                },
            );
        }
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(30));
        cx.run_until_parked();
        settle(cx, if change >= 3 { 0 } else { 2 });
    }
    cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.ranges[DataView::Titles as usize].chosen = Some(RangeSelection::Rolling(7));
            p.load_panel(false, cx);
        })
    });
    cx.run_until_parked();
    settle(cx, 1);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(30));
    cx.run_until_parked();
    settle(cx, 2);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 1usize)).is_some());
    })
    .unwrap();
}

fn title_details(requests: &Receiver<FromWindow>, client: &Client) {
    let details: Vec<_> = requests
        .try_iter()
        .filter_map(|msg| match msg {
            FromWindow::Request(id, req) => match *req {
                WindowRequest::TitleIntervals { app, title, .. } => Some((id, app, title)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(details.len(), 1);
    let (id, app, title) = &details[0];
    assert_eq!((app.as_str(), title.as_str()), ("app0.exe", LONG_TITLE));
    client.test_answer(
        *id,
        Reply::TitleIntervals(
            [120_000, 90_000, 60_000]
                .into_iter()
                .map(
                    |start| patina_activity_model::window_titles::TitleInterval {
                        start,
                        end: start + 25_000,
                        source: app.clone(),
                        duration: 10_000,
                    },
                )
                .collect(),
        ),
    );
}

#[gpui_kit::test]
fn changed_title_data_closes_the_old_details_and_reconciles_the_ranking(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(super::super::MainNavigation {
        data_view: super::super::DataView::Titles,
        ..Default::default()
    });
    let (handle, _) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| super::super::DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(2));
    cx.run_until_parked();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    let close = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| win.press("escape", cx))
            .unwrap();
        cx.run_until_parked();
    };
    click_and_settle(cx, handle, ("usage-title-toggle", 0usize));
    let FromWindow::Request(late, _) = requests.try_recv().unwrap() else {
        panic!("missing first detail read")
    };
    close(cx);
    click_and_settle(cx, handle, ("usage-title-toggle", 1usize));
    let FromWindow::Request(current, query) = requests.try_recv().unwrap() else {
        panic!("missing second detail read")
    };
    assert!(matches!(*query, WindowRequest::TitleIntervals { app, .. } if app == "app1.exe"));
    client.test_reject(late, RequestError::Busy);
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("usage-title-details").is_none());
        let loading = patina_activity_model::text(client.locale.get(), "common.loading");
        assert!(
            win.find(("usage-title-toggle", 1usize))
                .label()
                .unwrap()
                .contains(&loading)
        );
        assert!(win.try_find("retry-title-intervals").is_none());
    })
    .unwrap();
    client.test_answer(current, Reply::Done);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("retry-title-intervals").is_some());
    })
    .unwrap();
    close(cx);
    click_and_settle(cx, handle, ("usage-title-toggle", 0usize));
    let FromWindow::Request(first, _) = requests.try_recv().unwrap() else {
        panic!("missing detail read")
    };
    client.test_reject(first, RequestError::Busy);
    cx.run_until_parked();
    click_and_settle(cx, handle, "retry-title-intervals");
    let FromWindow::Request(id, query) = requests.try_recv().unwrap() else {
        panic!("missing detail retry")
    };
    assert!(
        matches!(*query, WindowRequest::TitleIntervals { app, title, .. } if app == "app0.exe" && title == LONG_TITLE)
    );
    client.test_answer(id, Reply::TitleIntervals(vec![]));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 0usize)).is_none());
        assert!(win.try_find("usage-title-details").is_none());
    })
    .unwrap();
    client.test_answer(next_title_read(&requests), title_report(0));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            win.try_find(SharedString::from(patina_activity_model::text(
                client.locale.get(),
                "data.titleEmpty"
            )))
            .is_some()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn app_icon_names_and_capture_policy_follow_the_app(cx: &mut TestAppContext) {
    use patina_activity_model::AppEdit;
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(super::super::MainNavigation {
        data_view: super::super::DataView::Titles,
        ..Default::default()
    });
    let (handle, page) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| super::super::DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(4));
    cx.run_until_parked();
    let icons = requests
        .try_iter()
        .find_map(|msg| match msg {
            FromWindow::Request(id, req) => match *req {
                WindowRequest::Icons(keys) => Some((id, keys)),
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    assert_eq!(icons.1, ["app0.exe", "app1.exe"]);
    client.test_answer(icons.0, Reply::Icons(vec![("app0.exe".into(), "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCeoBAAGgAQNhYOe6AAAAAElFTkSuQmCC".into())]));
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(
            page.read(cx)
                .cache
                .icons
                .app("app0.exe")
                .unwrap()
                .raster()
                .is_some()
        )
    });
    let settle = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
    };
    let hover = |i: usize, cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| win.hover("usage-title-headings", cx))
            .unwrap();
        settle(cx);
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("usage-title-policy").is_none());
            win.hover(("usage-app-icon", i), cx);
        })
        .unwrap();
        settle(cx);
    };
    for (i, name) in [(0usize, "Reader"), (1usize, "Writer")] {
        hover(i, cx);
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let icon = win.within(("usage-app-icon", i)).find("icon");
            assert_eq!(icon.label(), Some(name));
            assert_eq!(icon.role(), Some(gpui_kit::Role::Image));
            assert!(win.try_find(SharedString::from(name)).is_some());
            assert!(
                win.find("usage-title-policy")
                    .label()
                    .unwrap()
                    .contains(name)
            );
        })
        .unwrap();
    }
    let icon = ("usage-app-icon", 1usize);
    cx.update_window(handle, |_, win, cx| {
        win.click(icon, cx);
        win.hover("usage-title-headings", cx);
    })
    .unwrap();
    settle(cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("usage-title-policy").is_none());
    })
    .unwrap();
    let click = |idx, cx: &mut TestAppContext| {
        hover(idx, cx);
        cx.update_window(handle, |_, win, cx| win.hover("usage-title-policy", cx))
            .unwrap();
        settle(cx);
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.click("usage-title-policy", cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let edit = |enabled| {
        requests
            .try_iter()
            .find_map(|msg| match msg {
                FromWindow::Request(id, req) => match *req {
                    WindowRequest::Edit(app, AppEdit::CaptureTitles(value)) => {
                        assert_eq!(app, "app0.exe");
                        assert_eq!(value, enabled);
                        Some(id)
                    }
                    _ => None,
                },
                _ => None,
            })
            .unwrap()
    };
    let assert_page = |phase: &str, cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            assert_title_page_rows(win, cx, &[0, 1, 2, 3], phase)
        })
        .unwrap();
    };
    click(0usize, cx);
    let first = edit(false);
    assert_page("capture write pending", cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("usage-title-policy").disabled(), Some(true));
        assert_eq!(
            win.find(("usage-title-toggle", 0usize)).expanded(),
            Some(false)
        );
    })
    .unwrap();
    client.test_reject(first, RequestError::Busy);
    cx.run_until_parked();
    assert_page("capture write rejected, report pending", cx);
    client.test_answer(next_title_read(&requests), title_report(4));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            win.try_find(SharedString::from(patina_activity_model::text(
                client.locale.get(),
                "mapping.quickSaveFailed"
            )))
            .is_some()
        );
    })
    .unwrap();
    let previous = client.activity_revision.get();
    click(2usize, cx);
    let sent = client.activity_revision.get();
    assert_ne!(previous, sent);
    let id = edit(false);
    assert_page("capture retry pending", cx);
    client.test_answer(id, Reply::Done);
    assert_ne!(sent, client.activity_revision.get());
    cx.run_until_parked();
    let refresh = next_title_read(&requests);
    assert_page("capture write committed, report pending", cx);
    let Reply::TitleUsage(mut report) = title_report(4) else {
        unreachable!()
    };
    report.capture.insert("app0.exe".into(), false);
    client.test_answer(refresh, Reply::TitleUsage(report));
    cx.run_until_parked();
    assert_page("capture report loaded", cx);
    click(0, cx);
    client.test_answer(edit(true), Reply::Done);
    cx.run_until_parked();
    let Reply::TitleUsage(mut report) = title_report(4) else {
        unreachable!()
    };
    report.titles_enabled = false;
    client.test_answer(next_title_read(&requests), Reply::TitleUsage(report));
    cx.run_until_parked();
    hover(0, cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("usage-title-policy").disabled(), Some(true));
        assert!(win.try_find(("usage-title", 2usize)).is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn title_page_search_expansion_and_stale_replies(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, page) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| super::super::DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    cx.run_until_parked();
    for id in reads(&client, &requests) {
        client.test_answer(id, trends("Editor"));
    }
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.within("data-view").click(("segment", 2usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let initial = next_title_read(&requests);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("open-range").is_some());
        assert!(win.try_find("title-search").is_none());
        win.within("data-view").click(("segment", 0usize), cx);
        win.render_frame(cx);
        win.within("data-view").click(("segment", 2usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let changed = next_title_read(&requests);
    client.test_answer(initial, title_report(4));
    client.test_reject(changed, RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 0usize)).is_none());
        win.click("title-retry", cx);
    })
    .unwrap();
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(4));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("open-range").is_some());
        assert!(win.try_find("title-search").is_none());
    })
    .unwrap();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    let check_columns = |win: &mut gpui_kit::Window| {
        let row = win.find(("usage-title", 0usize)).bounds();
        let x = |fraction| row.left() + row.size.width * fraction;
        let headings = win.within("usage-title-headings");
        assert_eq!(headings.find_all_by_role(gpui_kit::Role::Label).len(), 3);
        for (key, center) in [
            ("data.destinationApp", 0.05),
            ("data.titles", 0.475),
            ("data.foregroundTime", 0.925),
        ] {
            let id = SharedString::from(patina_activity_model::text(client.locale.get(), key));
            assert!((headings.find(id).bounds().center().x - x(center)).abs() <= px(1.));
        }
        for (id, boundary) in [("usage-title-divider", 0.10), ("usage-time-divider", 0.85)] {
            let bounds = headings.find(id).bounds();
            assert!((bounds.center().x - x(boundary)).abs() <= px(1.));
        }
        let first = win.within(("usage-title", 0usize));
        let title = first.find(("usage-title-caption", 0usize)).bounds();
        let app = first.find(("usage-app-icon", 0usize)).bounds();
        let time = first.find("30s").bounds();
        let button = first.find(("usage-title-toggle", 0usize)).bounds();
        assert!((app.center().x - x(0.05)).abs() <= px(1.));
        assert!((title.left() - x(0.10) - px(8.)).abs() <= px(1.));
        assert!((title.right() + px(8.) - x(0.85)).abs() <= px(1.));
        assert!((row.right() - button.right() - px(8.)).abs() <= px(1.));
        assert!((button.left() - time.right() - px(4.)).abs() <= px(1.));
    };
    cx.simulate_window_resize(handle, gpui_kit::size(px(810.), px(540.)));
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("usage-hour-start").is_none());
        let tr = |key| SharedString::from(patina_activity_model::text(client.locale.get(), key));
        let heading = win.find(tr("data.titleUsage")).bounds();
        let search = win.find("title-search").bounds();
        let dates = win.find("range-prev").bounds();
        assert_eq!(search.left() - heading.right(), px(12.));
        assert_eq!(search.size.height, px(28.));
        assert_eq!(search.top(), dates.top());
        assert_eq!(search.bottom(), dates.bottom());
        assert!(search.right() < dates.left());
        check_columns(win);
        let row_center = win
            .find(("usage-title", 0usize))
            .bounds()
            .center()
            .scale(win.scale_factor());
        let background_at_row = |win: &gpui_kit::Window| {
            win.painted_quads()
                .into_iter()
                .filter(|quad| quad.bounds.contains(&row_center))
                .map(|quad| quad.background)
                .collect::<Vec<_>>()
        };
        win.hover("usage-title-headings", cx);
        win.render_frame(cx);
        let resting = background_at_row(win);
        win.hover(("usage-title-caption", 0usize), cx);
        win.render_frame(cx);
        assert_eq!(background_at_row(win), resting);
    })
    .unwrap();
    let wait_for_hover = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
    };
    wait_for_hover(cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let tip = win.find("quietpro-text-tooltip");
        assert_eq!(tip.label(), Some(LONG_TITLE));
        let separator = win.find("usage-title-headings").bounds().bottom();
        assert!(tip.bounds().bottom() + px(4.) <= separator);
    })
    .unwrap();
    cx.simulate_window_resize(handle, gpui_kit::size(px(1600.), px(900.)));
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        check_columns(win);
        assert!(
            win.try_find("quietpro-text-tooltip").is_none(),
            "a visible tooltip should close when the full title fits"
        );
        win.hover("usage-title-headings", cx);
        // Hover the text itself even when the cell has empty space on the right.
        let bounds = win.find(("usage-title-caption", 0usize)).bounds();
        win.dispatch_event(
            gpui_kit::MouseMoveEvent {
                position: gpui_kit::point(bounds.left() + px(8.), bounds.center().y),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    wait_for_hover(cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("quietpro-text-tooltip").is_none());
        let toggle = ("usage-title-toggle", 0usize);
        win.click(("usage-title-caption", 0usize), cx);
        win.click(("usage-app-icon", 0usize), cx);
        win.within(("usage-title", 0usize)).click("30s", cx);
        assert_eq!(win.find(toggle).role(), Some(gpui_kit::Role::Button));
        assert_eq!(
            win.find(toggle).bounds().size,
            gpui_kit::size(px(28.), px(28.))
        );
        assert_eq!(win.find(toggle).expanded(), Some(false));
        assert!(win.try_find("usage-title-details").is_none());
        let next_row = win.find(("usage-title", 1usize)).bounds();
        win.click(toggle, cx);
        assert_eq!(win.find(toggle).expanded(), Some(true));
        assert_eq!(win.find(("usage-title", 1usize)).bounds(), next_row);
    })
    .unwrap();
    cx.run_until_parked();
    title_details(&requests, &client);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let toggle = ("usage-title-toggle", 0usize);
        let popup = win.find("usage-title-details").bounds();
        let trigger = win.find(toggle).bounds();
        assert!((popup.right() - trigger.right()).abs() <= px(1.));
        assert!((popup.top() - trigger.bottom() - px(8.)).abs() <= px(1.));
        let details = win.within("usage-title-details");
        assert_eq!(details.find_all("10s").len(), 3);
        assert!(details.try_find(("usage-source-icon", 0usize)).is_some());
        let minute = crate::features::page_controls::stamp(60_000, "%H:%M");
        let same_minute = SharedString::from(format!("{minute} – {minute}"));
        assert_eq!(details.find_all(same_minute.clone()).len(), 2);
        let interval = win.within(("usage-interval", 2usize));
        let elapsed = interval.find("10s").bounds();
        let clock = interval.find(same_minute).bounds();
        assert!(clock.top() >= elapsed.bottom() - px(1.));
        assert!((elapsed.right() - clock.right()).abs() <= px(1.));
        win.press("escape", cx);
        assert!(win.try_find("usage-title-details").is_none());
        win.press("space", cx);
        assert_eq!(win.find(toggle).expanded(), Some(true));
        win.click("usage-title-headings", cx);
        assert_eq!(win.find(toggle).expanded(), Some(false));
        win.within("title-search").click("input-state", cx);
        win.input("Document 0000", cx);
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 0usize)).is_some());
        assert!(win.try_find(("usage-title", 1usize)).is_some());
        assert!(win.try_find(("usage-title", 2usize)).is_none());
        win.within("title-search").click("clear", cx);
        win.input("WRITER", cx);
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 0usize)).is_none());
        assert!(win.try_find(("usage-title", 1usize)).is_some());
        win.input("zzz", cx);
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 1usize)).is_none());
        assert!(
            win.try_find(SharedString::from(patina_activity_model::text(
                client.locale.get(),
                "data.titleNoMatch"
            )))
            .is_some()
        );
        win.within("title-search").click("clear", cx);
        assert!(win.try_find(("usage-title", 0usize)).is_some());
    })
    .unwrap();
    assert!(requests.try_iter().all(
        |m| !matches!(m,FromWindow::Request(_,r) if matches!(*r,WindowRequest::TitleUsage(..)))
    ));
    cx.update_window(handle, |_, win, cx| win.click("range-prev", cx))
        .unwrap();
    cx.run_until_parked();
    let stale = next_title_read(&requests);
    cx.update(|cx| {
        use super::super::range_picker::RangeSelection;
        assert_eq!(
            page.read(cx).titles.selection(),
            Some(RangeSelection::Today)
        );
        assert_eq!(
            page.read(cx).selected_range(super::super::DataView::Titles),
            RangeSelection::Yesterday
        );
    });
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 3usize)).is_some());
        win.within("data-view").click(("segment", 1usize), cx)
    })
    .unwrap();
    cx.run_until_parked();
    client.test_answer(stale, title_report(2));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 3usize)).is_some());
        win.within("data-view").click(("segment", 2usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let old_revision = next_title_read(&requests);
    client
        .activity_revision
        .set(client.activity_revision.get() + 1);
    client.test_answer(old_revision, title_report(4));
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(0));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 0usize)).is_none());
        assert!(
            win.try_find(SharedString::from(patina_activity_model::text(
                client.locale.get(),
                "data.titleEmpty"
            )))
            .is_some()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn returning_to_titles_presents_cached_rows_and_refreshes_in_place(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(super::super::MainNavigation {
        data_view: super::super::DataView::Titles,
        ..Default::default()
    });
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let has_row = |cx: &mut TestAppContext, i| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.try_find(("usage-title", i)).is_some()
        })
        .unwrap()
    };
    click_and_settle(cx, handle, "data.title");
    client.test_answer(next_title_read(&requests), title_report(4));
    cx.run_until_parked();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    assert!(has_row(cx, 3usize));
    let switch_view = |cx: &mut TestAppContext, index| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.within("data-view").click(("segment", index), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    switch_view(cx, 0usize);
    assert!(has_row(cx, 3usize));
    for id in reads(&client, &requests) {
        client.test_answer(id, trends("Editor"));
    }
    cx.run_until_parked();
    assert!(!has_row(cx, 3usize));
    switch_view(cx, 2usize);
    assert!(has_row(cx, 3usize));
    assert!(requests.try_iter().all(
        |m| !matches!(m,FromWindow::Request(_,r) if matches!(*r,WindowRequest::TitleUsage(..)))
    ));
    click_and_settle(cx, handle, "dashboard.title");
    click_and_settle(cx, handle, "data.title");
    assert!(has_row(cx, 3usize));
    client.test_reject(next_title_read(&requests), RequestError::Busy);
    cx.run_until_parked();
    assert!(has_row(cx, 3usize));
    click_and_settle(cx, handle, "title-retry");
    assert!(has_row(cx, 3usize));
    client.test_answer(next_title_read(&requests), title_report(1));
    cx.run_until_parked();
    assert!(has_row(cx, 0usize));
    assert!(!has_row(cx, 1usize));
    click_and_settle(cx, handle, "dashboard.title");
    client
        .activity_revision
        .set(client.activity_revision.get() + 1);
    click_and_settle(cx, handle, "data.title");
    assert!(!has_row(cx, 0usize));
    client.test_answer(next_title_read(&requests), title_report(0));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            win.try_find(SharedString::from(patina_activity_model::text(
                client.locale.get(),
                "data.titleEmpty"
            )))
            .is_some()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn truncated_title_tooltip_follows_the_window_scale(cx: &mut TestAppContext) {
    use gpui_kit::base::TestSupportExt;

    struct TitleCell;
    impl Render for TitleCell {
        fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    super::super::titles::single_line_label(
                        LONG_TITLE.into(),
                        quietpro::Palette::from(win.appearance()),
                    )
                    .id("clipped-title")
                    .test_support()
                    .w(px(128.)),
                )
        }
    }

    cx.update(gpui_kit::init);
    for (fullscreen, width) in [(false, 320.), (true, 400.)] {
        let (handle, _) = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| TitleCell)).unwrap()
        });
        cx.simulate_window_resize(handle, gpui_kit::size(px(2048.), px(1104.)));
        cx.update_window(handle, |_, win, cx| {
            if fullscreen {
                win.toggle_fullscreen();
            }
            win.render_frame(cx);
            win.hover("clipped-title", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let tip = win.find("quietpro-text-tooltip");
            assert_eq!(tip.label(), Some(LONG_TITLE));
            assert_eq!(tip.bounds().size.width, px(width));
            assert!(tip.bounds().bottom() < win.find("clipped-title").bounds().top());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn title_cells_keep_long_names_in_column_and_descenders_visible(cx: &mut TestAppContext) {
    use gpui_kit::{prelude::*, *};

    struct Cells;
    impl Render for Cells {
        fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().flex_col().p(px(16.)).children(
                ["Google Chrome", "Google Chrome with a long profile name"].map(|name| {
                    super::super::titles::single_line_label(
                        name.into(),
                        quietpro::Palette::from(win.appearance()),
                    )
                    .w(px(128.))
                    .underline()
                }),
            )
        }
    }

    cx.update(|cx| {
        gpui_kit::init(cx);
        quietpro::init_fonts(cx).unwrap();
    });
    let (handle, _) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| Cells)).unwrap()
    });
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let lines = win.painted_underlines();
        assert_eq!(lines.len(), 2);
        for line in lines {
            assert!(line.bounds.size.width <= px(128.).scale(win.scale_factor()));
            assert!(
                line.content_mask.bounds.bottom()
                    >= line.bounds.bottom() + px(2.).scale(win.scale_factor())
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
#[ignore = "measures search, expansion and idle resources on a synthetic title page"]
fn title_page_interaction_measurement(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(super::super::MainNavigation {
        data_view: super::super::DataView::Titles,
        ..Default::default()
    });
    let (handle, _) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| super::super::DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    cx.run_until_parked();
    let id = next_title_read(&requests);
    let payload = title_report(2000);
    let begin = std::time::Instant::now();
    client.test_answer(id, payload);
    cx.run_until_parked();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 0usize)).is_some());
    })
    .unwrap();
    println!("first frame with 2000 rows: {:?}", begin.elapsed());
    let begin = std::time::Instant::now();
    let mut cycles = Vec::new();
    for term in ["writer", "Document 0", "19", "reader"]
        .into_iter()
        .cycle()
        .take(20)
    {
        let start = std::time::Instant::now();
        cx.update_window(handle, |_, win, cx| {
            win.within("title-search").click("input-state", cx);
            win.input(term, cx);
            win.render_frame(cx);
            win.within("title-search").click("clear", cx);
            win.click(("usage-title-toggle", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        title_details(&requests, &client);
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.within("usage-title-details").find_all("10s").len(), 3);
            win.press("escape", cx);
        })
        .unwrap();
        cycles.push(start.elapsed());
    }
    cycles.sort_unstable();
    println!(
        "20 search/clear/expand/collapse cycles: {:?}; p50 {:?}, p95 {:?}, max {:?}",
        begin.elapsed(),
        cycles[9],
        cycles[18],
        cycles[19]
    );
    assert!(requests.try_iter().all(
        |m| !matches!(m,FromWindow::Request(_,r) if matches!(*r,WindowRequest::TitleUsage(..)))
    ));
    println!("idle checkpoint");
    for _ in 0..150 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
    }
    let switch = |cx: &mut TestAppContext, tab: usize, marker: &'static str| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find(marker).is_some());
            win.within("data-view").click(("segment", tab), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    switch(cx, 1, "title-search");
    for id in reads(&client, &requests) {
        client.test_answer(id, trends("Editor"));
    }
    cx.run_until_parked();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(600));
    cx.run_until_parked();
    for _ in 0..20 {
        switch(cx, 2, "trend-open-Editor");
        switch(cx, 1, "title-search");
    }
    switch(cx, 2, "trend-open-Editor");
    assert!(requests.try_iter().all(
        |m| !matches!(m,FromWindow::Request(_,r) if matches!(*r,WindowRequest::TitleUsage(..)))
    ));
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 0usize)).is_some());
    })
    .unwrap();
    println!("reopened checkpoint");
}

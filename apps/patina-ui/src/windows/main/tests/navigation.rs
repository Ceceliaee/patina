use super::*;
use crate::test_support::click_and_settle;
use crate::test_support::fixtures::answer_empty_today;
use patina_activity_model::Trends;
use patina_desktop_protocol::RequestError;

#[gpui_kit::test]
fn a_second_open_cannot_reveal_the_previous_pages_frame(cx: &mut TestAppContext) {
    use patina_desktop_protocol::{MainNavigation, MainTarget};
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    client.navigation.set(MainNavigation {
        section: Section::About,
        ..Default::default()
    });
    let (window, main) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.run_until_parked();
    client.test_answer(
        about_status_request(&requests),
        Reply::Update(Snapshot::idle("1.0.0")),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        main.update(cx, |m, cx| {
            assert!(m.awaiting_first_frame && matches!(m.page, Page::About(_)));
            m.reopen(MainTarget::Today, win, cx);
        })
        .unwrap();
        win.simulate_next_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| main.upgrade().unwrap().read(cx).awaiting_first_frame));
    answer_empty_today(cx, &client, &requests);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.find("apps");
        win.simulate_next_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let main = main.upgrade().unwrap();
        assert!(
            !main.read(cx).awaiting_first_frame && matches!(main.read(cx).page, Page::Today(_))
        );
    });
}

#[gpui_kit::test]
fn a_new_main_window_can_present_prepared_data_on_the_first_click(cx: &mut TestAppContext) {
    use super::super::MainWindowOpen;
    use patina_desktop_protocol::MainTarget;
    cx.update(gpui_kit::init);
    let (client, messages) = crate::client::Client::test_connection();
    let start = MainWindowOpen::prepare(&client, MainTarget::Resume);
    let mut reads = 0;
    let mut rules = 0;
    for message in messages.try_iter() {
        if let FromWindow::Request(id, request) = message {
            match *request {
                WindowRequest::Trends(..) => {
                    reads += 1;
                    client.test_answer(
                        id,
                        Reply::Trends(Trends {
                            earliest: None,
                            days: Vec::new(),
                            series: Vec::new(),
                        }),
                    );
                }
                WindowRequest::Rules => rules += 1,
                _ => panic!("unexpected read before the window was built"),
            }
        }
    }
    assert_eq!((reads, rules), (2, 1));
    let (window, main) =
        cx.update(|cx| MainWindow::open_prepared(cx, client.clone(), start).unwrap());
    answer_empty_today(cx, &client, &messages);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("data.title", cx);
        assert_eq!(
            main.upgrade().unwrap().read(cx).page.section(),
            Section::Data
        );
        win.render_frame(cx);
        win.find("open-range");
    })
    .unwrap();
    assert!(!messages.try_iter().any(|message| matches!(
        message, FromWindow::Request(_, query) if matches!(*query, WindowRequest::Trends(..))
    )));
}

#[gpui_kit::test]
fn fast_navigation_keeps_the_presented_page_selected_and_ignores_late_replies(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, messages) = crate::client::Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &messages);

    let mut inbox = Vec::new();
    let mut requests_for = |wanted: fn(&WindowRequest) -> bool| {
        inbox.extend(messages.try_iter().filter_map(|message| match message {
            FromWindow::Request(id, request) => Some((id, request)),
            _ => None,
        }));
        let requests: Vec<_> = inbox
            .extract_if(.., |(_, query)| wanted(query))
            .map(|(id, _)| id)
            .collect();
        assert!(!requests.is_empty(), "expected a pending request");
        requests
    };
    let check_frame = |cx: &mut TestAppContext, selected: &str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            for id in [
                "dashboard.title",
                "data.title",
                "mapping.title",
                "history.title",
            ] {
                assert_eq!(win.find(id).selected(), Some(id == selected), "{id}");
            }
            let history = selected == "history.title";
            assert_eq!(win.try_find("today-ranking-panel").is_some(), !history);
            assert_eq!(win.try_find("retry-history").is_some(), history);
        })
        .unwrap();
    };

    click_and_settle(cx, window, "data.title");
    let trends = requests_for(|r| matches!(r, WindowRequest::Trends(..)));
    check_frame(cx, "dashboard.title");
    click_and_settle(cx, window, "mapping.title");
    let rules = requests_for(|r| matches!(r, WindowRequest::Rules));
    check_frame(cx, "dashboard.title");
    cx.update_window(window, |_, win, cx| {
        win.press("shift-tab", cx);
        win.press("shift-tab", cx);
        win.render_frame(cx);
        assert_eq!(win.find("history.title").focused(), Some(true));
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let mut history = Vec::new();
    for message in messages.try_iter() {
        if let FromWindow::Request(id, request) = message {
            match *request {
                WindowRequest::HistoryModes(None) => {
                    client.test_answer(id, Reply::HistoryModes(([0; 2], false)));
                }
                WindowRequest::HistoryZoom(None) => client.test_answer(id, Reply::Zoom(4.)),
                WindowRequest::History { web: false, .. } => history.push(id),
                _ => panic!("unexpected history request"),
            }
        }
    }
    cx.run_until_parked();
    assert_eq!(history.len(), 1);
    check_frame(cx, "dashboard.title");
    for id in history {
        client.test_reject(id, RequestError::Busy);
    }
    cx.run_until_parked();
    check_frame(cx, "history.title");

    for id in rules {
        client.test_reject(id, RequestError::Busy);
    }
    for id in trends {
        client.test_answer(
            id,
            Reply::Trends(Trends {
                days: vec![],
                earliest: None,
                series: vec![],
            }),
        );
    }
    cx.run_until_parked();
    check_frame(cx, "history.title");
    cx.update_window(window, |_, win, cx| {
        assert_eq!(win.find("history.title").focused(), Some(true));
        win.click("retry-history", cx);
    })
    .unwrap();
    cx.run_until_parked();
    requests_for(|r| matches!(r, WindowRequest::History { .. }));
}

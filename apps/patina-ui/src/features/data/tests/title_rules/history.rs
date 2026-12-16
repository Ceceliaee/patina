use super::*;
use gpui_kit::AnyWindowHandle;
use patina_desktop_protocol::MainNavigation;
use std::rc::Rc;

fn row(app: &str, title: &str, has_records: Option<bool>) -> BlockedTitle {
    BlockedTitle {
        app: format!("{}.exe", app.to_ascii_lowercase()),
        name: app.into(),
        title: title.into(),
        has_records,
        captures_titles: true,
    }
}

fn key(row: &BlockedTitle) -> (String, String) {
    (row.app.clone(), row.title.clone())
}

struct Manager {
    window: AnyWindowHandle,
    client: Rc<Client>,
    requests: Receiver<FromWindow>,
}

impl Manager {
    fn new(cx: &mut TestAppContext) -> Self {
        cx.update(gpui_kit::init);
        let (client, requests) = Client::test_connection();
        client.navigation.set(MainNavigation {
            data_view: DataView::Titles,
            ..Default::default()
        });
        let (window, _) = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |win, cx| {
                cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
            })
            .unwrap()
        });
        cx.run_until_parked();
        client.test_answer(next_title_read(&requests), title_report(0));
        cx.run_until_parked();
        click_and_settle(cx, window, "blocked-titles");
        Self {
            window,
            client,
            requests,
        }
    }

    fn list_request(&self) -> u64 {
        let mut read = None;
        for message in self.requests.try_iter() {
            if let FromWindow::Request(id, request) = message {
                match *request {
                    WindowRequest::BlockedTitles => assert!(read.replace(id).is_none()),
                    WindowRequest::TitleUsage(_) => self.client.test_answer(id, title_report(0)),
                    _ => panic!("unexpected request before the list arrived"),
                }
            }
        }
        read.expect("one list request")
    }

    fn answer_list(&self, cx: &mut TestAppContext, rows: &[BlockedTitle]) -> (u64, u64) {
        self.client
            .test_answer(self.list_request(), Reply::BlockedTitles(rows.to_vec()));
        cx.run_until_parked();
        let (history, icons) = self.pending(rows);
        (
            history,
            icons.expect("icons requested before history completed"),
        )
    }

    fn pending(&self, rows: &[BlockedTitle]) -> (u64, Option<u64>) {
        let mut history = None;
        let mut icons = None;
        for message in self.requests.try_iter() {
            if let FromWindow::Request(id, request) = message {
                match *request {
                    WindowRequest::BlockedTitleHistory(keys) => {
                        assert!(history.replace(id).is_none());
                        let expected: Vec<_> = rows
                            .iter()
                            .filter(|r| r.has_records.is_none())
                            .map(key)
                            .collect();
                        assert_eq!(keys, expected);
                    }
                    WindowRequest::Icons(_) => assert!(icons.replace(id).is_none()),
                    _ => panic!("unexpected request after the list arrived"),
                }
            }
        }
        (history.expect("one history request"), icons)
    }

    fn commit(&self, cx: &mut TestAppContext, row: &BlockedTitle, action: TitleRuleEdit) {
        let mut write = None;
        for message in self.requests.try_iter() {
            if let FromWindow::Request(id, request) = message {
                let WindowRequest::EditTitleRule { app, title, edit } = *request else {
                    panic!("unexpected request before committing the edit")
                };
                assert_eq!((app, title), key(row));
                assert_eq!(edit, action);
                assert!(write.replace(id).is_none());
            }
        }
        self.client.test_answer(
            write.expect("one edit while history is pending"),
            Reply::Done,
        );
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn escape_and_navigation_cancel_opening_before_rules_arrive(cx: &mut TestAppContext) {
    let manager = Manager::new(cx);
    let window = manager.window;
    for navigate in [false, true] {
        let list = manager.list_request();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if navigate {
                win.within("data-view").click(("segment", 0usize), cx);
            } else {
                win.press("escape", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            manager.client.navigation.get().data_view == DataView::Overview,
            navigate
        );
        manager.client.test_answer(
            list,
            Reply::BlockedTitles(vec![row("Reader", "Draft", None)]),
        );
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("title-rules-close").is_none());
        })
        .unwrap();
        assert!(!manager.requests.try_iter().any(|message| {
            matches!(message, FromWindow::Request(_, req) if matches!(*req, WindowRequest::BlockedTitleHistory(_) | WindowRequest::Icons(_)))
        }));
        if !navigate {
            click_and_settle(cx, window, "blocked-titles");
        }
    }
}

#[gpui_kit::test]
fn returning_to_titles_starts_a_new_open_even_if_the_old_list_is_in_flight(
    cx: &mut TestAppContext,
) {
    let manager = Manager::new(cx);
    let old = manager.list_request();
    let select = |cx: &mut TestAppContext, tab: DataView| {
        cx.update_window(manager.window, |_, win, cx| {
            win.render_frame(cx);
            win.within("data-view").click(("segment", tab as usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(manager.client.navigation.get().data_view, tab);
    };
    select(cx, DataView::Overview);
    for id in reads(&manager.client, &manager.requests) {
        manager.client.test_answer(id, trends("Editor"));
    }
    cx.run_until_parked();
    select(cx, DataView::Titles);
    click_and_settle(cx, manager.window, "blocked-titles");
    let new = manager.list_request();
    assert_ne!(old, new);
    manager
        .client
        .test_answer(old, Reply::BlockedTitles(vec![row("Reader", "Old", None)]));
    cx.run_until_parked();
    cx.update_window(manager.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("title-rules-close").is_none());
    })
    .unwrap();
    manager.client.test_answer(
        new,
        Reply::BlockedTitles(vec![row("Reader", "Current", Some(true))]),
    );
    cx.run_until_parked();
    cx.update_window(manager.window, |_, win, cx| {
        win.render_frame(cx);
        assert_blocked_row(win, 0, "Reader", "Current");
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_retry_preserves_confirmed_rows_and_does_not_wait_for_icons(cx: &mut TestAppContext) {
    let manager = Manager::new(cx);
    let window = manager.window;
    let rows = [
        row("Reader", "Saved", Some(true)),
        row("Reader", "Draft", None),
        row("Writer", "Draft", None),
        row("Writer", "Removed", Some(false)),
    ];
    let (history, icons) = manager.answer_list(cx, &rows);
    let check = |cx: &mut TestAppContext, enabled: [bool; 4]| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            for (i, row) in rows.iter().enumerate() {
                assert_blocked_row(win, i, &row.name, &row.title);
                assert_eq!(
                    win.find(("title-rule-purge", i)).disabled() != Some(true),
                    enabled[i]
                );
                for action in ["title-rule-unblock", "title-rule-purge-disable"] {
                    assert_ne!(win.find((action, i)).disabled(), Some(true));
                }
            }
            win.find(("blocked-title-row", 1usize)).bounds()
        })
        .unwrap()
    };
    let waiting = [true, false, false, false];
    let bounds = check(cx, waiting);
    manager.client.test_reject(history, RequestError::Busy);
    cx.run_until_parked();
    assert_eq!(check(cx, waiting), bounds);
    click_and_settle(cx, window, "title-history-retry");
    let (retry, extra_icons) = manager.pending(&rows);
    assert!(extra_icons.is_none());
    click_and_settle(cx, window, ("title-rule-purge-disable", 1usize));
    manager
        .client
        .test_answer(retry, Reply::BlockedTitleHistory([key(&rows[2])].into()));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("title-history-retry").is_none());
        assert!(win.try_find("title-rule-confirm").is_some());
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(win.try_find("title-rule-confirm").is_none());
        win.press("enter", cx);
        win.render_frame(cx);
        assert!(win.try_find("title-rule-confirm").is_some());
        win.press("escape", cx);
    })
    .unwrap();
    let done = [true, false, true, false];
    assert_eq!(check(cx, done), bounds);
    manager.client.test_answer(icons, Reply::Icons(vec![]));
    cx.run_until_parked();
    assert_eq!(check(cx, done), bounds);
}

#[gpui_kit::test]
fn reopening_and_unblocking_discard_late_history_for_identical_keys(cx: &mut TestAppContext) {
    let manager = Manager::new(cx);
    let window = manager.window;
    let rows = [row("Reader", "Draft", None), row("Writer", "Draft", None)];
    let (old, _) = manager.answer_list(cx, &rows);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(win.try_find("title-rules-close").is_none());
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let (before_edit, icons) = manager.answer_list(cx, &rows);
    let late = |id| {
        manager
            .client
            .test_answer(id, Reply::BlockedTitleHistory([key(&rows[1])].into()))
    };
    late(old);
    manager.client.test_answer(icons, Reply::Icons(vec![]));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find(("title-rule-purge", 1usize)).disabled(),
            Some(true)
        );
    })
    .unwrap();
    click_and_settle(cx, window, ("title-rule-unblock", 0usize));
    manager.commit(cx, &rows[0], TitleRuleEdit::Unblock);
    let (after_edit, _) = manager.answer_list(cx, &rows[1..]);
    late(before_edit);
    cx.run_until_parked();
    let check = |cx: &mut TestAppContext, enabled| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_blocked_row(win, 0, "Writer", "Draft");
            assert!(win.try_find(("blocked-title-row", 1usize)).is_none());
            assert_eq!(
                win.find(("title-rule-purge", 0usize)).disabled() != Some(true),
                enabled
            );
        })
        .unwrap();
    };
    check(cx, false);
    late(after_edit);
    cx.run_until_parked();
    check(cx, true);
}

#[gpui_kit::test]
fn stale_history_cannot_reenable_cleanup_after_clear_or_disable(cx: &mut TestAppContext) {
    let manager = Manager::new(cx);
    let window = manager.window;
    let mut rows = [
        row("Reader", "Saved", Some(true)),
        row("Reader", "Draft", None),
        row("Writer", "Draft", None),
    ];
    let (first, _) = manager.answer_list(cx, &rows);
    click_and_settle(cx, window, ("title-rule-purge", 0usize));
    click_and_settle(cx, window, "title-rule-confirm");
    manager.commit(cx, &rows[0], TitleRuleEdit::ClearHistory);
    rows[0].has_records = None;
    let (second, _) = manager.answer_list(cx, &rows);
    manager
        .client
        .test_answer(first, Reply::BlockedTitleHistory([key(&rows[1])].into()));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for i in 0..3usize {
            assert_eq!(win.find(("title-rule-purge", i)).disabled(), Some(true));
        }
    })
    .unwrap();
    click_and_settle(cx, window, ("title-rule-purge-disable", 1usize));
    click_and_settle(cx, window, "title-rule-confirm");
    manager.commit(cx, &rows[1], TitleRuleEdit::ClearHistoryAndDisableAppTitles);
    let (third, _) = manager.answer_list(cx, &rows[2..]);
    manager
        .client
        .test_answer(second, Reply::BlockedTitleHistory([key(&rows[2])].into()));
    cx.run_until_parked();
    let check = |cx: &mut TestAppContext, pending: bool| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_blocked_row(win, 0, "Writer", "Draft");
            assert!(win.try_find(("blocked-title-row", 1usize)).is_none());
            let purge = win.find(("title-rule-purge", 0usize));
            assert_eq!(purge.disabled(), Some(true));
            let loading =
                patina_activity_model::text(manager.client.locale.get(), "common.loading");
            assert_eq!(purge.label().unwrap().contains(&loading), pending);
        })
        .unwrap();
    };
    check(cx, true);
    manager
        .client
        .test_answer(third, Reply::BlockedTitleHistory(Default::default()));
    cx.run_until_parked();
    check(cx, false);
}

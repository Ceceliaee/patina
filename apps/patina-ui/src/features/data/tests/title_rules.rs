use super::super::{DataPage, DataView};
use super::*;
use patina_activity_model::window_titles::{BlockedTitle, TitleRuleEdit};
use title_usage::{assert_title_page_rows, next_title_read, title_report};

mod history;

#[gpui_kit::test]
fn localized_purge_confirmation_wraps_inside_its_surface(cx: &mut TestAppContext) {
    use patina_activity_model::Locale;
    let (client, requests) = Client::test_connection();
    client.locale.set(Locale::RuRu);
    client.navigation.set(super::super::MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    cx.update(gpui_kit::init);
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    cx.simulate_window_resize(window, gpui_kit::size(px(1080.), px(720.)));
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(0));
    cx.run_until_parked();
    click_and_settle(cx, window, "blocked-titles");
    let read = requests
        .try_iter()
        .find_map(|message| match message {
            FromWindow::Request(id, req) if matches!(*req, WindowRequest::BlockedTitles) => {
                Some(id)
            }
            _ => None,
        })
        .expect("blocked titles request");
    client.test_answer(
        read,
        Reply::BlockedTitles(vec![BlockedTitle {
            app: "reader.exe".into(),
            name: "Reader".into(),
            title: "Document".into(),
            has_records: Some(true),
            captures_titles: true,
        }]),
    );
    cx.run_until_parked();
    click_and_settle(cx, window, ("title-rule-purge-disable", 0usize));

    for width in [1080., 320.] {
        cx.simulate_window_resize(window, gpui_kit::size(px(width), px(720.)));
        let [single_line, wrapped] = [Locale::ZhCn, Locale::RuRu].map(|locale| {
            client.locale.set(locale);
            cx.update(|cx| view.update(cx, |_, cx| cx.notify()));
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let text = patina_activity_model::text(locale, "data.confirmClearAndDisableTitle");
                let title = win.find(SharedString::from(text.clone()));
                assert_eq!(title.label(), Some(text.as_str()));
                let title = title.bounds();
                let surface = win.find("title-rule-confirm-surface").bounds();
                let object = win.find("title-rule-object").bounds();
                let cancel = win.find("title-rule-cancel").bounds();
                let confirm = win.find("title-rule-confirm").bounds();
                assert!(surface.left() >= px(0.) && surface.right() <= px(width));
                assert!(surface.top() < title.top() && title.bottom() < object.top());
                assert!(surface.left() < object.left() && object.right() < surface.right());
                assert!(
                    title.left() >= object.left() - px(1.)
                        && title.right() <= object.right() + px(1.),
                    "heading extends past the dialog content at {width}px: {title:?}, {object:?}"
                );
                assert!(object.bottom() < cancel.top() && object.bottom() < confirm.top());
                assert!(cancel.right() <= confirm.left() && confirm.right() < surface.right());
                assert!(cancel.bottom() < surface.bottom() && confirm.bottom() < surface.bottom());
                title.size.height
            })
            .unwrap()
        });
        assert!(
            wrapped >= single_line * 2. - px(1.),
            "Russian heading must occupy at least two complete lines at {width}px: {wrapped:?} vs {single_line:?}"
        );
    }
}

#[gpui_kit::test]
fn blocked_titles_load_their_own_icons_and_keep_them_during_a_report_refresh(
    cx: &mut TestAppContext,
) {
    use super::super::MainNavigation;
    use std::sync::Arc;

    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(0));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let frame = win.find("title-search").bounds();
        let search = win.within("title-search");
        let manager = search.find("blocked-titles").bounds();
        assert!(manager.right() <= frame.right());
        assert!(search.try_find("clear").is_none());
        win.within("title-search").click("input-state", cx);
        win.input("Chat", cx);
        win.render_frame(cx);
        let search = win.within("title-search");
        let clear = search.find("clear").bounds();
        let manager = search.find("blocked-titles").bounds();
        assert!(search.find("input-state").bounds().right() <= clear.left());
        assert!(clear.right() <= manager.left() && manager.right() <= frame.right());
        assert_eq!(manager.center().y, frame.center().y);
        win.within("title-search").click("blocked-titles", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("title-rules-close").is_none());
    })
    .unwrap();
    click_and_settle(cx, window, "blocked-titles");
    let blocked_reads: Vec<_> = requests
        .try_iter()
        .filter_map(|request| match request {
            FromWindow::Request(id, req) if matches!(*req, WindowRequest::BlockedTitles) => {
                Some(id)
            }
            _ => None,
        })
        .collect();
    let [id] = blocked_reads.as_slice() else {
        panic!("opening the manager twice must share the pending read: {blocked_reads:?}");
    };
    let app = "chat.exe";
    let rows = ["Chat", "Settings"]
        .into_iter()
        .map(|title| BlockedTitle {
            app: app.into(),
            name: "Chat".into(),
            title: title.into(),
            has_records: Some(false),
            captures_titles: true,
        })
        .collect();
    client.test_answer(*id, Reply::BlockedTitles(rows));
    cx.run_until_parked();
    let dialog_extent = |win: &gpui_kit::Window| {
        (
            win.find("title-rules-close").bounds().top(),
            win.find(("blocked-title-row", 1usize)).bounds().bottom(),
        )
    };
    let first_extent = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("title-rules-close").is_some());
            for idx in [0usize, 1] {
                assert!(win.try_find(("blocked-title-row", idx)).is_some());
                assert!(win.try_find(("title-rule-unblock", idx)).is_some());
            }
            dialog_extent(win)
        })
        .unwrap();
    let icon_reads: Vec<_> = requests
        .try_iter()
        .filter_map(|request| match request {
            FromWindow::Request(id, req) => match *req {
                WindowRequest::Icons(keys) => Some((id, keys)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(icon_reads.len(), 1);
    let (id, keys) = &icon_reads[0];
    assert_eq!(keys, &[app]);
    client.test_answer(*id, Reply::Icons(vec![(app.into(), PNG.into())]));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(dialog_extent(win), first_extent);
    })
    .unwrap();
    let icon = cx.update(|cx| {
        let page = view.read(cx);
        page.cache
            .icons
            .app(app)
            .unwrap()
            .prepared()
            .unwrap()
            .pixels
            .clone()
    });
    assert!(icon.as_bytes(0).is_some());
    cx.update(|cx| view.update(cx, |page, cx| page.refresh(cx)));
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(0));
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(Arc::ptr_eq(
            &view
                .read(cx)
                .cache
                .icons
                .app(app)
                .unwrap()
                .prepared()
                .unwrap()
                .pixels,
            &icon
        ));
    });
    click_and_settle(cx, window, "title-rules-close");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.within("title-search").click("clear", cx);
        win.render_frame(cx);
        let search = win.within("title-search");
        assert!(search.try_find("clear").is_none());
        assert!(search.try_find("blocked-titles").is_some());
    })
    .unwrap();
    cx.update(|cx| assert!(view.read(cx).cache.icons.app(app).is_none()));
}

#[gpui_kit::test]
fn blocked_title_list_fits_up_to_seven_rows_and_scrolls_to_the_eighth(cx: &mut TestAppContext) {
    use gpui_kit::{Role, ScrollDelta, point, size};

    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(super::super::MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    let handle = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
        .0
    });
    cx.simulate_window_resize(handle, size(px(900.), px(1000.)));
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(0));
    cx.run_until_parked();
    let bar = "blocked-titles-scroll";
    let row = |idx: usize| ("blocked-title-row", idx);
    for count in [3usize, 8] {
        click_and_settle(cx, handle, "blocked-titles");
        let read = requests
            .try_iter()
            .find_map(|message| match message {
                FromWindow::Request(id, req) if matches!(*req, WindowRequest::BlockedTitles) => {
                    Some(id)
                }
                _ => None,
            })
            .unwrap();
        let rows = (0..count)
            .map(|i| BlockedTitle {
                app: "reader.exe".into(),
                name: "Reader".into(),
                title: if i == 2 {
                    "A longer window title that wraps on multiple lines ".repeat(4)
                } else {
                    format!("Document {i}")
                },
                has_records: Some(true),
                captures_titles: true,
            })
            .collect();
        client.test_answer(read, Reply::BlockedTitles(rows));
        cx.run_until_parked();
        reads(&client, &requests);
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let viewport = win.find(bar).bounds();
            let last = win.find(row(count.min(7) - 1)).bounds();
            assert!((win.find(row(0)).bounds().top() - viewport.top()).abs() <= px(1.));
            assert!((last.bottom() - viewport.bottom()).abs() <= px(1.));
            assert_eq!(win.find(bar).role() == Some(Role::ScrollBar), count > 7);
            if count > 7 {
                assert!(
                    win.try_find(row(7))
                        .is_none_or(|r| r.bounds().top() >= viewport.bottom() - px(1.))
                );
                win.scroll(bar, ScrollDelta::Pixels(point(px(0.), px(-4000.))), cx);
                let eighth = win.find(row(7)).bounds();
                assert!(eighth.top() >= viewport.top());
                assert!((eighth.bottom() - viewport.bottom()).abs() <= px(1.));
            }
        })
        .unwrap();
        if count < 7 {
            click_and_settle(cx, handle, "title-rules-close");
        }
    }
    cx.simulate_window_resize(handle, size(px(420.), px(360.)));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let viewport = win.find(bar).bounds();
        assert!(viewport.top() >= px(0.) && viewport.bottom() <= win.viewport_size().height);
        assert_eq!(win.find(bar).role(), Some(Role::ScrollBar));
        win.scroll(bar, ScrollDelta::Pixels(point(px(0.), px(-4000.))), cx);
        let last = win.find(row(7)).bounds();
        assert!(
            last.top() >= viewport.top() && (last.bottom() - viewport.bottom()).abs() <= px(1.)
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn title_action_card_delays_hover_opens_on_click_and_centers_above_the_icon(
    cx: &mut TestAppContext,
) {
    use gpui_kit::AssetSource;

    let glyph = quietpro::QuietProAssets
        .load(&quietpro::Icon::CircleSlash.path())
        .unwrap()
        .expect("title blocking controls need the circle-slash asset");
    assert!(glyph.starts_with(b"<svg"));
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(super::super::MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    let handle = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
        .0
    });
    cx.simulate_window_resize(handle, gpui_kit::size(px(2700.), px(800.)));
    cx.run_until_parked();
    let Reply::TitleUsage(mut report) = title_report(3) else {
        unreachable!()
    };
    report.rows[0].name = "Google Chrome".into();
    report.rows[1].name = "A considerably longer application name".into();
    client.test_answer(next_title_read(&requests), Reply::TitleUsage(report));
    cx.run_until_parked();
    reads(&client, &requests);
    cx.run_until_parked();
    let hover = |idx: usize, cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| win.hover(("usage-app-icon", idx), cx))
            .unwrap();
    };
    let advance = |ms, cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(ms));
        cx.run_until_parked();
    };
    let assert_closed = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(
                win.try_find("usage-app-surface").is_none(),
                "brief hover must not show title actions"
            );
        })
        .unwrap();
    };
    // Crossing over another row cancels the first timer even after its original deadline.
    hover(0, cx);
    advance(550, cx);
    assert_closed(cx);
    hover(1, cx);
    advance(100, cx);
    assert_closed(cx);
    cx.update_window(handle, |_, win, cx| win.hover("usage-title-headings", cx))
        .unwrap();
    advance(600, cx);
    assert_closed(cx);
    let tips = crate::test_support::observe_tooltips(cx);
    let block_label = patina_activity_model::text(client.locale.get(), "data.blockTitle");
    for idx in [0usize, 1] {
        hover(idx, cx);
        advance(599, cx);
        assert_closed(cx);
        advance(1, cx);
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let trigger = win.within(("usage-app-icon", idx)).find("icon").bounds();
            let surface = win.find("usage-app-surface").bounds();
            let ideal = trigger.center().x - surface.size.width / 2.;
            let left = ideal
                .max(px(8.))
                .min(win.viewport_size().width - px(8.) - surface.size.width);
            assert!(
                (surface.left() - left).abs() <= px(1.),
                "trigger {trigger:?}, surface {surface:?}"
            );
            assert_eq!(
                surface.bottom(),
                win.find(("usage-app-icon", idx)).bounds().top()
            );
            if idx == 0 {
                assert!((surface.center().x - trigger.center().x).abs() <= px(1.));
            }
            let capture = win.find("usage-title-policy").bounds();
            let block = win.find("usage-title-block").bounds();
            assert!(
                block.right() <= surface.right(),
                "{block:?} outside {surface:?}"
            );
            assert_eq!(capture.size, gpui_kit::size(px(28.), px(28.)));
            assert_eq!(capture.size, block.size);
            assert_eq!(capture.center().y, block.center().y);
            assert!((block.left() - capture.right()).abs() <= px(1.));
            assert_eq!(
                win.within("usage-title-policy")
                    .find("glyph")
                    .bounds()
                    .size
                    .width,
                px(16.)
            );
            assert_eq!(
                win.within("usage-title-block")
                    .find("glyph")
                    .bounds()
                    .size
                    .width,
                px(13.)
            );
            win.hover("usage-title-block", cx);
        })
        .unwrap();
        crate::test_support::assert_tooltip(cx, &tips, Some(&block_label));
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.hover(("usage-app-icon", idx), cx);
            win.render_frame(cx);
            win.hover("usage-title-policy", cx);
            win.render_frame(cx);
            assert!(
                win.try_find("usage-title-policy").is_some()
                    && win.try_find("usage-title-block").is_some()
            );
            win.hover("usage-title-headings", cx);
        })
        .unwrap();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
    }
    cx.simulate_window_resize(handle, gpui_kit::size(px(560.), px(540.)));
    cx.run_until_parked();
    hover(1, cx);
    advance(100, cx);
    assert_closed(cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.click(("usage-app-icon", 1usize), cx);
        win.render_frame(cx);
        let bounds = win.find("usage-app-surface").bounds();
        assert!(bounds.left() >= px(7.) && bounds.right() <= win.viewport_size().width - px(7.));
    })
    .unwrap();
}

#[gpui_kit::test]
fn blocking_keeps_the_list_visible_then_removes_only_the_matching_title(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(super::super::MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    let handle = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
        .0
    });
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(4));
    cx.run_until_parked();
    reads(&client, &requests);
    cx.run_until_parked();
    let assert_rows = |phase: &str, indices: &[usize], cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            assert_title_page_rows(win, cx, indices, phase)
        })
        .unwrap();
    };
    let revision = client.activity_revision.get();
    click_and_settle(cx, handle, ("usage-app-icon", 2usize));
    click_and_settle(cx, handle, "usage-title-block");
    let sent_revision = client.activity_revision.get();
    assert_ne!(revision, sent_revision);
    assert_rows("block write pending", &[0, 1, 2, 3], cx);
    cx.update_window(handle, |_, win, _| {
        assert!(win.try_find("usage-title-block").is_none());
        assert!(win.try_find("title-rule-confirm").is_none());
        assert!(win.try_find("title-rules-close").is_none());
    })
    .unwrap();
    let mut edits = requests.try_iter().filter_map(|message| match message {
        FromWindow::Request(id, req) => match *req {
            WindowRequest::EditTitleRule { app, title, edit } => Some((id, app, title, edit)),
            _ => None,
        },
        _ => None,
    });
    let (id, app, title, edit) = edits
        .next()
        .expect("clicking block sends an edit immediately");
    assert_eq!(
        (app.as_str(), title.as_str()),
        ("app0.exe", "Document 0001")
    );
    assert_eq!(
        edit,
        TitleRuleEdit::Block {
            clear_history: false
        }
    );
    assert!(edits.next().is_none());
    client.test_answer(id, Reply::Done);
    assert_ne!(sent_revision, client.activity_revision.get());
    cx.run_until_parked();
    let refresh = next_title_read(&requests);
    assert_rows("block committed, report pending", &[0, 1, 3], cx);
    let Reply::TitleUsage(mut filtered) = title_report(4) else {
        unreachable!()
    };
    filtered.rows.remove(2);
    client.test_answer(refresh, Reply::TitleUsage(filtered));
    cx.run_until_parked();
    assert_rows("filtered report loaded", &[0, 1, 3], cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.within("title-search").click("input-state", cx);
        win.input("Document 0001", cx);
        win.render_frame(cx);
        assert!(win.try_find(("usage-title", 1usize)).is_none());
        assert_eq!(win.find_all(("usage-title", 2usize)).len(), 1);
        assert_eq!(
            win.within(("usage-title", 2usize)).find("icon").label(),
            Some("Writer")
        );
    })
    .unwrap();
}

fn assert_blocked_row(win: &mut Window, index: usize, name: &str, title: &str) {
    let row = win.within(("blocked-title-row", index));
    assert!(row.try_find(SharedString::from(name.to_owned())).is_some());
    assert!(row.try_find(SharedString::from(title.to_owned())).is_some());
}

#[gpui_kit::test]
fn clearing_a_blocked_title_and_disabling_capture_removes_its_apps_rules(cx: &mut TestAppContext) {
    use gpui_kit::{ScrollDelta, point};

    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(super::super::MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    let handle = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
        .0
    });
    cx.simulate_window_resize(handle, gpui_kit::size(px(460.), px(480.)));
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(0));
    cx.run_until_parked();
    click_and_settle(cx, handle, "blocked-titles");
    let next_manager_read = || {
        let mut read = None;
        for message in requests.try_iter() {
            if let FromWindow::Request(id, req) = message {
                match *req {
                    WindowRequest::BlockedTitles => assert!(read.replace(id).is_none()),
                    WindowRequest::Icons(_) => client.test_answer(id, Reply::Icons(vec![])),
                    WindowRequest::TitleUsage(_) => client.test_answer(id, title_report(0)),
                    _ => panic!("unexpected request while reading blocked titles"),
                }
            }
        }
        read.expect("expected one blocked title list request")
    };
    let rows = [
        ("reader.exe", "Reader", "New tab", false),
        ("reader.exe", "Reader", "Settings", true),
        ("reader.exe", "Reader", "Welcome", true),
        ("writer.exe", "Writer", "Settings", true),
        ("writer.exe", "Writer", "Drafts", false),
        ("csrss.exe", "System", "Archive", true),
    ]
    .map(|(app, name, title, has_records)| BlockedTitle {
        app: app.into(),
        name: name.into(),
        title: title.into(),
        has_records: Some(has_records),
        captures_titles: app == "reader.exe",
    });
    let remaining = rows[3..].to_vec();
    client.test_answer(next_manager_read(), Reply::BlockedTitles(rows.into()));
    cx.run_until_parked();
    let edits = || {
        requests
            .try_iter()
            .filter_map(|message| match message {
                FromWindow::Request(id, req) => match *req {
                    WindowRequest::EditTitleRule { app, title, edit } => {
                        assert_eq!((app.as_str(), title.as_str()), ("reader.exe", "Settings"));
                        assert_eq!(edit, TitleRuleEdit::ClearHistoryAndDisableAppTitles);
                        Some(id)
                    }
                    WindowRequest::Icons(_) => {
                        client.test_answer(id, Reply::Icons(vec![]));
                        None
                    }
                    WindowRequest::TitleUsage(_) => {
                        client.test_answer(id, title_report(0));
                        None
                    }
                    _ => panic!("unexpected request while clearing a blocked title"),
                },
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let assert_actions = |win: &Window, idx, purge: bool, combined: bool| {
        assert_eq!(
            win.find(("title-rule-purge", idx)).disabled() != Some(true),
            purge
        );
        assert_eq!(
            win.find(("title-rule-purge-disable", idx)).disabled() != Some(true),
            combined,
        );
    };
    let manager_position = |win: &Window| {
        (
            win.find("title-rules-close").bounds(),
            win.find(("blocked-title-row", 1usize)).bounds(),
        )
    };
    let scrolled = cx
        .update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_actions(win, 0usize, false, true);
            let before = manager_position(win);
            win.scroll(
                ("blocked-title-row", 1usize),
                ScrollDelta::Pixels(point(px(0.), px(-28.))),
                cx,
            );
            let scrolled = manager_position(win);
            assert_eq!(scrolled.0, before.0);
            assert!(scrolled.1.top() < before.1.top());
            win.click(("title-rule-purge-disable", 1usize), cx);
            win.render_frame(cx);
            assert!(win.try_find("title-rule-confirm").is_some());
            assert_eq!(manager_position(win), scrolled);
            assert_blocked_row(win, 0, "Reader", "New tab");
            assert_blocked_row(win, 1, "Reader", "Settings");
            assert_blocked_row(win, 2, "Reader", "Welcome");
            win.press("enter", cx);
            win.render_frame(cx);
            assert!(
                win.try_find("title-rule-confirm").is_none(),
                "Cancel initially has focus"
            );
            assert_eq!(manager_position(win), scrolled);
            win.press("enter", cx);
            win.render_frame(cx);
            let title = patina_activity_model::text(
                client.locale.get(),
                "data.confirmClearAndDisableTitle",
            );
            assert_eq!(
                win.find(SharedString::from(title.clone())).label(),
                Some(title.as_str())
            );
            let confirm = patina_activity_model::text(client.locale.get(), "common.confirm");
            assert_eq!(
                win.find("title-rule-confirm").label(),
                Some(confirm.as_str())
            );
            let object = win.within("title-rule-object");
            assert!(object.try_find(SharedString::from("Reader")).is_some());
            assert!(object.try_find(SharedString::from("Settings")).is_some());
            scrolled
        })
        .unwrap();
    assert!(edits().is_empty());
    let confirm = |cx: &mut TestAppContext| {
        click_and_settle(cx, handle, "title-rule-confirm");
        let sent = edits();
        let [id] = sent[..] else {
            panic!("expected a single confirmed edit, got {sent:?}")
        };
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(manager_position(win), scrolled);
            assert_eq!(win.find("title-rule-confirm").disabled(), Some(true));
        })
        .unwrap();
        id
    };
    client.test_reject(confirm(cx), RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let error = patina_activity_model::text(client.locale.get(), "data.titleRuleSaveFailed");
        assert!(win.try_find(SharedString::from(error)).is_some());
        assert_ne!(win.find("title-rule-confirm").disabled(), Some(true));
        assert_eq!(manager_position(win), scrolled);
        assert_blocked_row(win, 0, "Reader", "New tab");
        assert_blocked_row(win, 1, "Reader", "Settings");
        assert_blocked_row(win, 2, "Reader", "Welcome");
    })
    .unwrap();
    client.test_answer(confirm(cx), Reply::Done);
    cx.run_until_parked();
    let assert_remaining = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("title-rule-confirm").is_none());
            assert!(win.try_find("title-rules-close").is_some());
            for (index, row) in remaining.iter().enumerate() {
                assert_blocked_row(win, index, &row.name, &row.title);
                assert_actions(win, index, row.has_records.unwrap(), row.app != "csrss.exe");
            }
            assert!(
                win.try_find(("blocked-title-row", remaining.len()))
                    .is_none()
            );
        })
        .unwrap();
    };
    assert_remaining(cx);
    client.test_answer(next_manager_read(), Reply::BlockedTitles(remaining.clone()));
    cx.run_until_parked();
    assert_remaining(cx);
    click_and_settle(cx, handle, "title-rules-close");
    click_and_settle(cx, handle, "blocked-titles");
    client.test_answer(next_manager_read(), Reply::BlockedTitles(remaining.clone()));
    cx.run_until_parked();
    assert_remaining(cx);
}

#[gpui_kit::test]
fn title_rules_block_manage_and_clear_only_the_selected_title(cx: &mut TestAppContext) {
    use gpui_kit::{AssetSource, ScrollDelta, point};

    let brush = quietpro::QuietProAssets
        .load(&quietpro::Icon::BrushCleaning.path())
        .unwrap()
        .expect("clearing title records needs the brush-cleaning asset");
    assert!(brush.starts_with(b"<svg"));
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.locale.set(patina_activity_model::Locale::ZhCn);
    client.navigation.set(super::super::MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    let handle = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
        .0
    });
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), title_report(4));
    cx.run_until_parked();
    reads(&client, &requests);
    cx.run_until_parked();
    let click = |id: &'static str, cx: &mut TestAppContext| click_and_settle(cx, handle, id);
    let row_click =
        |id: (&'static str, usize), cx: &mut TestAppContext| click_and_settle(cx, handle, id);
    let selected_visible = std::cell::Cell::new(true);
    let request = |matches: fn(&WindowRequest) -> bool| {
        requests
            .try_iter()
            .find_map(|m| match m {
                FromWindow::Request(id, req) if matches(&req) => Some((id, req)),
                FromWindow::Request(id, req) => {
                    match *req {
                        WindowRequest::TitleUsage(..) => {
                            let Reply::TitleUsage(mut report) = title_report(4) else {
                                unreachable!()
                            };
                            if !selected_visible.get() {
                                report.rows.remove(2);
                            }
                            client.test_answer(id, Reply::TitleUsage(report));
                        }
                        WindowRequest::Icons(_) => client.test_answer(id, Reply::Icons(vec![])),
                        _ => panic!("unexpected request while loading title rules"),
                    }
                    None
                }
                _ => None,
            })
            .expect("expected a title rule request")
    };
    let blocked_read = || request(|q| matches!(q, WindowRequest::BlockedTitles)).0;
    let edit = |expected| {
        let (id, req) = request(|q| matches!(q, WindowRequest::EditTitleRule { .. }));
        assert!(
            matches!(*req,WindowRequest::EditTitleRule{ref app,ref title,edit} if app=="app0.exe"&&title=="Document 0001"&&edit==expected)
        );
        id
    };
    // Two rows from the same application expose independent title actions.
    row_click(("usage-app-icon", 0), cx);
    row_click(("usage-app-icon", 2), cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            win.find("usage-title-block")
                .label()
                .unwrap()
                .contains("Document 0001")
        );
        let trigger = win.find(("usage-app-icon", 2usize)).bounds();
        let surface = win.find("usage-app-surface").bounds();
        assert_eq!(surface.bottom(), trigger.top());
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(win.try_find("usage-title-block").is_none());
        win.within(("usage-app-icon", 2usize)).press("enter", cx);
        win.render_frame(cx);
        assert!(win.try_find("usage-title-block").is_some());
        win.within("usage-title-policy").press("tab", cx);
        win.within("usage-title-block").press("enter", cx);
        win.render_frame(cx);
        assert!(win.try_find("title-rule-confirm").is_none());
    })
    .unwrap();
    let block = TitleRuleEdit::Block {
        clear_history: false,
    };
    client.test_reject(edit(block), RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        assert_title_page_rows(win, cx, &[0, 1, 2, 3], "failed block is retryable");
        assert!(win.try_find("title-block-error").is_some());
        assert!(win.try_find("title-rule-confirm").is_none());
    })
    .unwrap();
    row_click(("usage-app-icon", 2), cx);
    click("usage-title-block", cx);
    client.test_answer(edit(block), Reply::Done);
    selected_visible.set(false);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        assert_title_page_rows(win, cx, &[0, 1, 3], "retried block committed");
        assert!(win.try_find("title-block-error").is_none());
    })
    .unwrap();
    click("blocked-titles", cx);
    client.test_reject(blocked_read(), RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("title-rules-close").is_some());
        assert!(win.try_find("title-rules-retry").is_some());
    })
    .unwrap();
    click("title-rules-retry", cx);
    let sample = BlockedTitle {
        app: "app0.exe".into(),
        name: "Reader".into(),
        title: "Document 0001".into(),
        has_records: Some(true),
        captures_titles: true,
    };
    let long = BlockedTitle {
        app: "other.exe".into(),
        name: "Other".into(),
        title: "A long title and a second line of meaningful text ".repeat(5),
        has_records: Some(true),
        captures_titles: true,
    };
    let mut rows = vec![sample.clone(), long.clone()];
    rows.extend((1..=5).map(|n| BlockedTitle {
        title: format!("Document {n}"),
        ..sample.clone()
    }));
    client.test_answer(blocked_read(), Reply::BlockedTitles(rows.clone()));
    cx.run_until_parked();
    cx.simulate_window_resize(handle, gpui_kit::size(px(430.), px(560.)));
    cx.run_until_parked();
    let tips = crate::test_support::observe_tooltips(cx);
    for (action, key) in [
        ("title-rule-unblock", "data.unblockTitle"),
        ("title-rule-purge", "data.clearTitleRecords"),
        (
            "title-rule-purge-disable",
            "data.clearTitleAndDisableAppCapture",
        ),
    ] {
        let label = patina_activity_model::text(client.locale.get(), key);
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let id = (action, 0usize);
            let button = win.find(id);
            assert_eq!(button.role(), Some(gpui_kit::Role::Button));
            assert_eq!(
                button.label(),
                Some(format!("{label} · Reader · Document 0001").as_str())
            );
            let bounds = button.bounds();
            assert_eq!(bounds.size, gpui_kit::size(px(28.), px(28.)));
            let glyph = win.within(id).find("glyph").bounds();
            assert_eq!(glyph.size, gpui_kit::size(px(16.), px(16.)));
            assert_eq!(glyph.center(), bounds.center());
            win.hover(id, cx);
        })
        .unwrap();
        crate::test_support::assert_tooltip(cx, &tips, Some(&label));
    }
    let first_row = cx
        .update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("title-rule-cancel").is_none());
            assert!(win.try_find("title-rules-close").is_some());
            let first = win.find(("blocked-title-row", 0usize)).bounds();
            let second = win.find(("blocked-title-row", 1usize)).bounds();
            assert!(second.top() >= first.bottom() - px(1.));
            let purge = win.find(("title-rule-purge", 1usize)).bounds();
            let combined = win.find(("title-rule-purge-disable", 1usize)).bounds();
            let title = win
                .within(("blocked-title-row", 1usize))
                .find(SharedString::from(long.title.clone()))
                .bounds();
            assert!(title.size.height > px(30.) && purge.top() >= title.bottom());
            assert!(
                purge.right() <= combined.left() && combined.right() < win.viewport_size().width
            );
            win.scroll(
                ("blocked-title-row", 0usize),
                ScrollDelta::Pixels(point(px(0.), px(-18.))),
                cx,
            );
            let scrolled = win.find(("blocked-title-row", 0usize)).bounds();
            assert!(scrolled.top() < first.top());
            scrolled
        })
        .unwrap();
    let revision_before_purge = client.activity_revision.get();
    row_click(("title-rule-purge", 0), cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let title =
            patina_activity_model::text(client.locale.get(), "data.confirmDeleteTitleRecords");
        assert_eq!(
            win.find(SharedString::from(title.clone())).label(),
            Some(title.as_str())
        );
        assert_eq!(win.find("title-rule-confirm").label(), Some("确认"));
        assert_eq!(win.find(("blocked-title-row", 0usize)).bounds(), first_row);
        let object = win.within("title-rule-object");
        assert!(
            object
                .try_find(SharedString::from("Document 0001"))
                .is_some()
        );
        assert!(object.try_find(SharedString::from("Reader")).is_some());
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(win.try_find("title-rule-confirm").is_none());
        assert_eq!(win.find(("blocked-title-row", 0usize)).bounds(), first_row);
        win.within(("title-rule-purge", 0usize)).press("enter", cx);
        assert!(win.try_find("title-rule-confirm").is_some());
    })
    .unwrap();
    click("title-rule-cancel", cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("title-rule-confirm").is_none());
        assert_eq!(win.find(("blocked-title-row", 0usize)).bounds(), first_row);
    })
    .unwrap();
    assert_eq!(client.activity_revision.get(), revision_before_purge);
    row_click(("title-rule-purge", 0), cx);
    click("title-rule-confirm", cx);
    cx.update_window(handle, |_, win, cx| {
        assert_title_page_rows(win, cx, &[0, 1, 3], "purge pending");
        assert!(win.try_find("title-rule-confirm").is_some());
        assert_eq!(win.find(("blocked-title-row", 0usize)).bounds(), first_row);
    })
    .unwrap();
    client.test_reject(edit(TitleRuleEdit::ClearHistory), RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let error = patina_activity_model::text(client.locale.get(), "data.titleRuleSaveFailed");
        assert!(win.try_find(SharedString::from(error)).is_some());
        assert_ne!(win.find("title-rule-confirm").disabled(), Some(true));
        assert_eq!(win.find(("blocked-title-row", 0usize)).bounds(), first_row);
    })
    .unwrap();
    click("title-rule-confirm", cx);
    client.test_answer(edit(TitleRuleEdit::ClearHistory), Reply::Done);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        assert_title_page_rows(win, cx, &[0, 1, 3], "purge committed");
        assert!(win.try_find("title-rule-confirm").is_none());
        assert_eq!(win.find(("blocked-title-row", 0usize)).bounds(), first_row);
        assert_blocked_row(win, 0, &sample.name, &sample.title);
        assert_eq!(
            win.find(("title-rule-purge", 0usize)).disabled(),
            Some(true)
        );
        assert_blocked_row(win, 1, &long.name, &long.title);
    })
    .unwrap();
    rows[0].has_records = Some(false);
    client.test_answer(blocked_read(), Reply::BlockedTitles(rows.clone()));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find(("title-rule-purge", 0usize)).disabled(),
            Some(true)
        );
    })
    .unwrap();
    row_click(("title-rule-unblock", 0), cx);
    cx.update_window(handle, |_, win, cx| {
        assert_title_page_rows(win, cx, &[0, 1, 3], "unblock pending")
    })
    .unwrap();
    client.test_answer(edit(TitleRuleEdit::Unblock), Reply::Done);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        assert_title_page_rows(win, cx, &[0, 1, 3], "unblock after erasure")
    })
    .unwrap();
    rows.remove(0);
    client.test_answer(blocked_read(), Reply::BlockedTitles(rows));
    cx.run_until_parked();
    click("title-rules-close", cx);
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.press("enter", cx);
        win.render_frame(cx);
        assert!(win.try_find("title-rules-close").is_none());
    })
    .unwrap();
    cx.run_until_parked();
    client.test_answer(blocked_read(), Reply::BlockedTitles(vec![]));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("title-rules-close").is_some());
        let empty = patina_activity_model::text(client.locale.get(), "data.noBlockedTitles");
        assert!(win.try_find(SharedString::from(empty)).is_some());
        assert!(win.try_find(("blocked-title-row", 0usize)).is_none());
    })
    .unwrap();
}

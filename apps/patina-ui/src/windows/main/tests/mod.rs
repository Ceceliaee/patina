use super::{MainWindow, Page, Section};
use crate::test_support::click_and_settle;
use crate::test_support::fixtures::answer_empty_today;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, TestAppContext};
use patina_activity_model::{AppPreferences, Theme};
use patina_desktop_protocol::{FromWindow, Reply, WindowRequest};
use patina_updater::{Request as UpdateRequest, Snapshot};

mod navigation;

#[cfg(feature = "native-tests")]
mod first_frame;

#[gpui_kit::test]
fn sidebar_toggle_tooltip_describes_its_next_state(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, _requests) = crate::client::Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    let tips = crate::test_support::observe_tooltips(cx);
    for _ in 0..2 {
        let visible = client.navigation.get().sidebar_labels;
        cx.update_window(window, |_, win, cx| win.hover("nav-labels", cx))
            .unwrap();
        let key = if visible {
            "accessibility.sidebar.hideNavigationLabels"
        } else {
            "accessibility.sidebar.showNavigationLabels"
        };
        crate::test_support::assert_tooltip(
            cx,
            &tips,
            Some(&patina_i18n::text(client.locale.get(), key)),
        );
        cx.update_window(window, |_, win, cx| {
            win.click("nav-labels", cx);
            win.hover("about.title", cx);
        })
        .unwrap();
        assert_ne!(client.navigation.get().sidebar_labels, visible);
    }
}

fn external_request(requests: &std::sync::mpsc::Receiver<FromWindow>, expected: &str) -> u64 {
    let (id, url) = requests
        .try_iter()
        .find_map(|message| match message {
            FromWindow::Request(id, request) => match *request {
                WindowRequest::OpenExternal(url) => Some((id, url)),
                _ => None,
            },
            _ => None,
        })
        .expect("expected a browser request");
    assert_eq!(url, expected);
    id
}

fn about_status_request(requests: &std::sync::mpsc::Receiver<FromWindow>) -> u64 {
    requests
        .try_iter()
        .find_map(|message| match message {
            FromWindow::Request(id, query)
                if matches!(*query, WindowRequest::Update(UpdateRequest::Status)) =>
            {
                Some(id)
            }
            _ => None,
        })
        .expect("expected local updater status request")
}

fn about_check_request(requests: &std::sync::mpsc::Receiver<FromWindow>) -> u64 {
    requests
        .try_iter()
        .find_map(|message| match message {
            FromWindow::Request(id, query)
                if matches!(
                    *query,
                    WindowRequest::Update(UpdateRequest::Check | UpdateRequest::Recheck)
                ) =>
            {
                Some(id)
            }
            _ => None,
        })
        .expect("expected update check request")
}

#[gpui_kit::test]
fn cold_resume_builds_only_the_saved_page_and_normal_reopen_keeps_it(cx: &mut TestAppContext) {
    use patina_desktop_protocol::{MainNavigation, MainTarget};
    cx.update(gpui_kit::init);
    let (client, messages) = crate::client::Client::test_connection();
    client.navigation.set(MainNavigation {
        section: Section::About,
        ..Default::default()
    });
    let (handle, main) =
        cx.update(|cx| MainWindow::open_at(cx, client.clone(), MainTarget::Resume).unwrap());
    cx.run_until_parked();
    let mut status = None;
    for message in messages.try_iter() {
        match message {
            FromWindow::Request(id, query) => match *query {
                WindowRequest::Update(UpdateRequest::Status) => status = Some(id),
                WindowRequest::Today | WindowRequest::Recent => {
                    panic!("opened Today during resume")
                }
                _ => {}
            },
            FromWindow::Navigation(_) => panic!("remembered a page before it was ready"),
            _ => {}
        }
    }
    let reopen = |cx: &mut TestAppContext, target| {
        cx.update_window(handle, |_, win, cx| {
            main.update(cx, |main, cx| main.reopen(target, win, cx))
                .unwrap();
        })
        .unwrap();
        cx.run_until_parked();
    };
    reopen(cx, MainTarget::Resume);
    client.test_answer(status.unwrap(), Reply::Update(Snapshot::idle("1.0.0")));
    cx.run_until_parked();
    assert!(
        messages
            .try_iter()
            .any(|m| matches!(m, FromWindow::Navigation(n) if n.section == Section::About))
    );
    reopen(cx, MainTarget::Resume);
    assert!(messages.try_iter().next().is_none());
    cx.update(|cx| {
        assert_eq!(
            main.upgrade().unwrap().read(cx).page.section(),
            Section::About
        )
    });
    reopen(cx, MainTarget::Today);
    cx.update(|cx| {
        assert_eq!(
            main.upgrade().unwrap().read(cx).page.section(),
            Section::About
        )
    });
    answer_empty_today(cx, &client, &messages);
    cx.update(|cx| {
        assert_eq!(
            main.upgrade().unwrap().read(cx).page.section(),
            Section::Today
        )
    });
}

#[gpui_kit::test]
fn tools_waits_for_the_initial_panel_and_discards_a_cancelled_entry(cx: &mut TestAppContext) {
    use patina_desktop_protocol::tools::{Installed, Manifest, ToolRequest};

    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, main) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let tool_request = || {
        requests
            .try_iter()
            .find_map(|message| {
                if let FromWindow::Request(id, request) = message
                    && let WindowRequest::Tools(query) = *request
                {
                    return Some((id, query));
                }
                None
            })
            .expect("expected tool request")
    };
    let visible =
        |cx: &mut TestAppContext| cx.update(|cx| main.upgrade().unwrap().read(cx).page.section());
    let tool = Installed {
        disabled: false,
        manifest: Manifest {
            presentation: None,
            id: "fixture".into(),
            name: "Fixture".into(),
            version: "1".into(),
            api: 1,
            requires_service: false,
            entry: "fixture.wasm".into(),
            capabilities: vec![],
        },
        generation: "first".into(),
    };
    for cancel in [true, false] {
        click_and_settle(cx, handle, "tools.title");
        let (list, ToolRequest::List) = tool_request() else {
            panic!("expected list")
        };
        assert!(visible(cx) == Section::Today);
        if cancel {
            click_and_settle(cx, handle, "dashboard.title");
        }
        client.test_answer(list, Reply::Tools((vec![tool.clone()], false, None)));
        cx.run_until_parked();
        assert_eq!(visible(cx), Section::Today);
        if !cancel {
            let (
                panel,
                ToolRequest::Panel {
                    id, remember: true, ..
                },
            ) = tool_request()
            else {
                panic!("expected to remember the first enabled plugin")
            };
            assert_eq!(id, "fixture");
            client.test_answer(panel, Reply::Panel(vec![]));
            cx.run_until_parked();
        }
        assert!(
            visible(cx)
                == if cancel {
                    Section::Today
                } else {
                    Section::Tools
                }
        );
    }
    click_and_settle(cx, handle, "dashboard.title");
    click_and_settle(cx, handle, "tools.title");
    let (list, _) = tool_request();
    client.test_answer(
        list,
        Reply::Tools((vec![tool], false, Some("fixture".into()))),
    );
    cx.run_until_parked();
    assert_eq!(visible(cx), Section::Today);
    let (panel, ToolRequest::Panel { id, remember, .. }) = tool_request() else {
        panic!("expected the saved plugin panel")
    };
    assert_eq!(id, "fixture");
    assert!(
        !remember,
        "restoring the saved panel only reads the selection"
    );
    client.test_answer(panel, Reply::Panel(vec![]));
    cx.run_until_parked();
    assert_eq!(visible(cx), Section::Tools);
    click_and_settle(cx, handle, "dashboard.title");
    click_and_settle(cx, handle, "tools.title");
    let (list, _) = tool_request();
    client.test_reject(list, patina_desktop_protocol::RequestError::Disconnected);
    cx.run_until_parked();
    assert!(visible(cx) == Section::Tools);
}

fn preferences() -> AppPreferences {
    AppPreferences {
        cli_enabled: false,
        web: Default::default(),
        remote: Default::default(),
        desktop: patina_activity_model::DesktopBehaviorSettings {
            launch_at_login: true,
            ..Default::default()
        },
        timeline_merge_gap_secs: 180,
        idle_timeout_secs: 900,
        min_session_secs: 0,
        refresh_interval_secs: 1,
        paused: false,
        titles: false,
        locale: patina_i18n::Locale::EnUs,
        theme: Theme::System,
        window_scale: 100,
        schemes: Default::default(),
    }
}

fn storage_info() -> Reply {
    use patina_activity_model::views::storage::{StorageInfo, StorageReply};
    Reply::Storage(StorageReply::Info(StorageInfo {
        install: "Patina".into(),
        install_bytes: 100,
        data: None,
        default: "Profile".into(),
        bytes: 50,
        pending: None,
        move_error: None,
        dav: None,
    }))
}

#[gpui_kit::test]
fn remote_endpoint_checks_guard_both_save_buttons(cx: &mut TestAppContext) {
    use crate::test_support::fixtures::next_request;
    use gpui_kit::{px, size};
    cx.update(gpui_kit::init);
    for url in [
        "",
        "https://example.org",
        "ws://example.org/#page",
        "wss://example.org/ws",
    ] {
        let (client, requests) = crate::client::Client::test_connection();
        let (window, main) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        cx.simulate_window_resize(window, size(px(1080.), px(1800.)));
        answer_empty_today(cx, &client, &requests);
        click_and_settle(cx, window, "settings.title");
        let mut saved = preferences();
        saved.remote.url = url.into();
        saved.remote.token = "fixture".into();
        let id = next_request(&requests, |r| matches!(r, WindowRequest::Preferences));
        client.test_answer(id, Reply::Preferences(saved));
        cx.run_until_parked();
        click_and_settle(cx, window, "settings.timelineMergeGapLabel-1");
        click_and_settle(cx, window, "settings.remoteStatusBridgeTitle");
        let writes = || {
            requests
                .try_iter()
                .filter_map(|m| match m {
                    FromWindow::Request(_, r) => match *r {
                        WindowRequest::SavePreferences(_, p) => Some(p.remote),
                        _ => None,
                    },
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let valid = url == "wss://example.org/ws";
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.try_find(("service-error", 2usize)).is_none(), valid);
        })
        .unwrap();
        if !valid {
            click_and_settle(cx, window, "save");
            click_and_settle(cx, window, "close");
            click_and_settle(cx, window, "save-before-switch");
            assert!(writes().is_empty());
            cx.update(|cx| assert!(main.upgrade().unwrap().read(cx).pending.is_some()));
            click_and_settle(cx, window, "keep-editing");
            click_and_settle(cx, window, "settings.remoteStatusBridgeTitle");
        }
        click_and_settle(cx, window, "save");
        let saved = writes();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].enabled, valid);
        assert_eq!(saved[0].url, url);
    }
}

#[gpui_kit::test]
fn cli_service_draft_guide_and_save_are_independent(cx: &mut TestAppContext) {
    use gpui_kit::{ScrollDelta, point, px, size};
    use patina_i18n::messages;
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.simulate_window_resize(window, size(px(1080.), px(1800.)));
    answer_empty_today(cx, &client, &requests);
    click_and_settle(cx, window, "settings.title");
    for msg in requests.try_iter() {
        if let FromWindow::Request(id, request) = msg
            && matches!(*request, WindowRequest::Preferences)
        {
            client.test_answer(id, Reply::Preferences(preferences()));
        }
    }
    cx.run_until_parked();
    let locale = client.locale.get();
    let skill_url = "https://github.com/Ceceliaee/patina/tree/main/skills/patina-cli";
    let prompt = messages::settings_cli_assistant_prompt(locale, skill_url);
    let copied = messages::settings_web_activity_help_copied_action(locale);
    let classification = messages::settings_cli_example_classification(locale);
    let weekly = messages::settings_cli_example_weekly(locale);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let top = win.find("settings.webActivityTitle").bounds().top();
        let cli = win.find("settings.cliTitle").bounds().top();
        let bottom = win.find("settings.remoteStatusBridgeTitle").bounds().top();
        assert!(top < cli && cli < bottom);
        assert!(win.try_find("cli-view-skill").is_none());
        assert!(win.try_find("cli-copy-assistant").is_none());
        win.click("cli-guide", cx);
        win.render_frame(cx);
        assert!(win.try_find("cli-guide-view-skill").is_none());
        assert!(win.try_find("cli-install-method").is_none());
        let first = win.find(classification.clone()).bounds();
        let second = win.find(weekly.clone()).bounds();
        let assistant = win.find("cli-guide-assistant").bounds();
        assert!(assistant.bottom() <= first.top());
        assert!(first.bottom() <= second.top());
        assert!(second.bottom() <= win.find("cli-guide-status").bounds().top());
        win.click("cli-guide-assistant", cx);
        win.render_frame(cx);
        let feedback = win.find("cli-guide-assistant");
        assert_eq!(feedback.label(), Some(copied.as_str()));
        assert_eq!(feedback.bounds(), assistant);
    })
    .unwrap();
    let clipboard = |cx: &TestAppContext| cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(clipboard(cx).as_deref(), Some(prompt.as_str()));
    let tips = crate::test_support::observe_tooltips(cx);
    let icon = px(quietpro::ICON_CONTROL_SIZE);
    for (id, key, expected) in [
        (
            "cli-guide-classification",
            "settings.cliCopyClassification",
            classification.as_str(),
        ),
        (
            "cli-guide-weekly",
            "settings.cliCopyWeekly",
            weekly.as_str(),
        ),
        (
            "cli-guide-status",
            "settings.cliCopyStatus",
            "patina tracking status",
        ),
        (
            "cli-guide-install",
            "settings.cliCopyInstall",
            "npx skills add Ceceliaee/patina --skill patina-cli",
        ),
        (
            "cli-guide-update",
            "settings.cliCopyUpdate",
            "npx skills update patina-cli",
        ),
        ("cli-guide-path", "settings.cliCopyPath", "where.exe patina"),
    ] {
        cx.update_window(window, |_, win, cx| win.hover(id, cx))
            .unwrap();
        crate::test_support::assert_tooltip(cx, &tips, None);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let button = win.find(id);
            let label = patina_i18n::text(locale, key);
            let value = win.find(expected.to_owned()).bounds();
            assert!(value.right() <= button.bounds().left(), "{id}");
            assert_eq!(button.bounds().size, size(icon, icon), "{id}");
            assert_eq!(button.label(), Some(label.as_str()), "{id}");
            win.click(id, cx);
            win.render_frame(cx);
            assert_eq!(win.find(id).bounds(), button.bounds(), "{id}");
        })
        .unwrap();
        assert_eq!(clipboard(cx).as_deref(), Some(expected), "{id}");
    }
    click_and_settle(cx, window, "close-sync-guide");
    click_and_settle(cx, window, "settings.cliTitle");
    click_and_settle(cx, window, "cli-view-skill");
    client.test_answer(external_request(&requests, skill_url), Reply::Done);
    cx.run_until_parked();
    let (action_bounds, view_bounds) = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let top = win.find("settings.cliTitle").bounds().bottom();
            let view = win.find("cli-view-skill").bounds();
            let row = win.find("cli-copy-assistant").bounds();
            let remote = win.find("settings.remoteStatusBridgeTitle").bounds().top();
            assert!(top <= row.top() && row.bottom() <= remote);
            assert_eq!(view.top(), row.top());
            assert!(view.right() <= row.left());
            for _ in 0..2 {
                win.click("cli-copy-assistant", cx);
                win.render_frame(cx);
                let feedback = win.find("cli-copy-assistant");
                assert_eq!(feedback.label(), Some(copied.as_str()));
                assert_eq!(feedback.bounds(), row);
                assert_eq!(win.find("cli-view-skill").bounds(), view);
            }
            assert_eq!(
                remote,
                win.find("settings.remoteStatusBridgeTitle").bounds().top()
            );
            assert!(win.try_find("cli-guide-update").is_none());
            (row, view)
        })
        .unwrap();
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let restored = win.find("cli-copy-assistant");
        let action = messages::settings_cli_copy_assistant(locale);
        assert_eq!(restored.label(), Some(action.as_str()));
        assert_eq!(restored.bounds(), action_bounds);
        assert_eq!(win.find("cli-view-skill").bounds(), view_bounds);
    })
    .unwrap();
    assert_eq!(clipboard(cx).as_deref(), Some(prompt.as_str()));
    assert!(prompt.contains(skill_url));
    assert!(!prompt.contains("npx skills"));
    click_and_settle(cx, window, "cli-guide");
    cx.simulate_window_resize(window, size(px(1080.), px(720.)));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let close = win.find("close-sync-guide").bounds();
        let body = win.find("web-sync-guide-body").bounds();
        assert!(win.find("cli-guide-assistant").visible());
        assert!(
            win.try_find("cli-guide-path")
                .is_none_or(|button| !button.visible())
        );
        for _ in 0..10 {
            win.press("tab", cx);
            win.render_frame(cx);
            if win
                .try_find("cli-guide-path")
                .is_some_and(|button| button.focused() == Some(true))
            {
                break;
            }
        }
        let path = win.find("cli-guide-path");
        assert_eq!(path.focused(), Some(true));
        assert!(path.bounds().top() >= body.top() && path.bounds().bottom() <= body.bottom());
        win.press("enter", cx);
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("where.exe patina")
        );
        win.scroll(
            "web-sync-guide-body",
            ScrollDelta::Pixels(point(px(0.), px(2000.))),
            cx,
        );
        assert!(win.find("cli-guide-assistant").visible());
        win.scroll(
            "web-sync-guide-body",
            ScrollDelta::Pixels(point(px(0.), px(-2000.))),
            cx,
        );
        let last = win.find("cli-guide-path").bounds();
        assert!(last.top() >= body.top() && last.bottom() <= body.bottom());
        assert_eq!(win.find("close-sync-guide").bounds(), close);
        win.press("escape", cx);
        assert!(win.try_find("cli-guide-assistant").is_none());
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(1080.), px(1800.)));
    click_and_settle(cx, window, "settings.cliTitle");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("cli-copy-assistant").is_none());
    })
    .unwrap();
    click_and_settle(cx, window, "settings.cliTitle");
    click_and_settle(cx, window, "cancel");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("cli-view-skill").is_none());
        assert!(win.try_find("cli-copy-assistant").is_none());
    })
    .unwrap();
    assert!(!requests.try_iter().any(|msg| {
        matches!(msg, FromWindow::Request(_, request) if matches!(*request, WindowRequest::SavePreferences(..)))
    }));
    click_and_settle(cx, window, "settings.cliTitle");
    click_and_settle(cx, window, "save");
    let (old, new) = requests
        .try_iter()
        .find_map(|msg| match msg {
            FromWindow::Request(_, request) => match *request {
                WindowRequest::SavePreferences(old, new) => Some((old, new)),
                _ => None,
            },
            _ => None,
        })
        .expect("CLI change sent on Save");
    assert!(!old.cli_enabled && new.cli_enabled);
    assert!(old.web == new.web && old.remote == new.remote);
}

#[gpui_kit::test]
fn settings_scrollbar_moves_the_body_and_keeps_save_in_place(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.simulate_window_resize(window, size(px(1080.), px(720.)));
    answer_empty_today(cx, &client, &requests);
    click_and_settle(cx, window, "settings.title");
    let id = requests
        .try_iter()
        .find_map(|message| match message {
            FromWindow::Request(id, request) if matches!(*request, WindowRequest::Preferences) => {
                Some(id)
            }
            _ => None,
        })
        .unwrap();
    client.test_answer(id, Reply::Preferences(preferences()));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let save = win.find("save").bounds();
        let viewport = win.find("settings-scroll").bounds();
        let gutter = win.find("settings-scrollbar").bounds();
        assert_eq!(gutter.top(), viewport.top());
        assert_eq!(gutter.bottom(), viewport.bottom());
        assert_eq!(gutter.left(), viewport.right());
        let first = win.find("settings.trackingPausedLabel").bounds();
        win.click("scrollbar-down", cx);
        assert_eq!(
            first.top() - win.find("settings.trackingPausedLabel").bounds().top(),
            px(quietpro::SETTINGS_ROW_HEIGHT)
        );
        assert_eq!(win.find("save").bounds(), save);
        assert_eq!(win.find("settings-scroll").bounds(), viewport);
    })
    .unwrap();
}

#[gpui_kit::test]
fn refreshing_language_choices_and_confirming_or_canceling_a_scheme_preserve_the_language_draft(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{px, size};
    use patina_i18n::Locale;
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.simulate_window_resize(handle, size(px(1200.), px(1600.)));
    answer_empty_today(cx, &client, &requests);
    click_and_settle(cx, handle, "settings.title");
    let id = requests
        .try_iter()
        .find_map(|m| match m {
            FromWindow::Request(id, r) if matches!(*r, WindowRequest::Preferences) => Some(id),
            _ => None,
        })
        .unwrap();
    let mut saved = preferences();
    saved.schemes = ["default".into(), "default".into()];
    client.test_answer(id, Reply::Preferences(saved));
    cx.run_until_parked();
    click_and_settle(cx, handle, "language-select");
    cx.update_window(handle, |_, win, cx| {
        win.press("home", cx);
        cx.refresh_windows();
        win.render_frame(cx);
        win.press("enter", cx);
        win.render_frame(cx);
        assert_eq!(client.locale.get(), Locale::ZhCn);
        assert_eq!(
            win.find("settings.title").label(),
            Some(patina_i18n::text(Locale::ZhCn, "settings.title").as_str())
        );
    })
    .unwrap();
    let committed = client.schemes.borrow().clone();
    for confirm in [false, true] {
        click_and_settle(cx, handle, "settings.themeLibraryOptions.dark");
        click_and_settle(cx, handle, "nord");
        assert_eq!(
            client.scheme_preview.get().map(|(_, dark, id)| (dark, id)),
            Some((true, "nord"))
        );
        assert_eq!(*client.schemes.borrow(), committed);
        click_and_settle(
            cx,
            handle,
            if confirm {
                "scheme-confirm"
            } else {
                "scheme-cancel"
            },
        );
        let writes: Vec<_> = requests
            .try_iter()
            .filter_map(|m| match m {
                FromWindow::Request(id, r) => match *r {
                    WindowRequest::SavePreferences(before, after) => Some((id, before, after)),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if confirm {
            assert_eq!(writes.len(), 1);
            let (id, before, after) = &writes[0];
            assert_eq!(before.locale, Locale::EnUs);
            assert_eq!(after.locale, Locale::EnUs);
            assert_eq!(after.schemes[1], "nord");
            client.test_answer(*id, Reply::Done);
            cx.run_until_parked();
            assert_eq!(client.schemes.borrow()[1], "nord");
        } else {
            assert!(writes.is_empty());
            assert_eq!(*client.schemes.borrow(), committed);
        }
        assert!(client.scheme_preview.get().is_none());
        assert_eq!(client.locale.get(), Locale::ZhCn);
    }
    click_and_settle(cx, handle, "cancel");
    assert_eq!(client.locale.get(), Locale::EnUs);
    assert_eq!(client.schemes.borrow()[1], "nord");
}

#[gpui_kit::test]
fn only_an_explicit_enable_of_a_windows_disabled_item_opens_settings(cx: &mut TestAppContext) {
    use crate::features::settings::Settings;
    use gpui_kit::{Bounds, WindowBounds, WindowOptions, point, px, size};
    use patina_desktop_protocol::LoginStatus;

    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let prefs = preferences();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(1200.), px(1600.)),
        ))),
        ..Default::default()
    };
    let (handle, settings) = cx.update(|cx| {
        gpui_kit::open_window(options, cx, |win, cx| {
            cx.new(|cx| {
                Settings::new(
                    client.clone(),
                    Box::pin(std::future::ready(Ok(prefs))),
                    win,
                    cx,
                )
            })
        })
        .unwrap()
    });
    let answer = |cx: &mut TestAppContext, repair: bool, status| {
        cx.run_until_parked();
        let id = requests
            .try_iter()
            .find_map(|m| match m {
                FromWindow::Request(id, query)
                    if matches!(*query, WindowRequest::RepairLogin) && repair =>
                {
                    Some(id)
                }
                FromWindow::Request(id, query)
                    if matches!(*query, WindowRequest::LoginStatus) && !repair =>
                {
                    Some(id)
                }
                _ => None,
            })
            .expect("login request");
        client.test_answer(id, Reply::Login(status));
        cx.run_until_parked();
    };
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.click(id, cx);
        })
        .unwrap();
    };
    answer(cx, false, LoginStatus::Unavailable);
    assert!(cx.opened_url().is_none());
    click(cx, "retry");
    answer(cx, false, LoginStatus::DisabledByWindows);
    assert!(cx.opened_url().is_none());
    click(cx, "settings.launchAtLoginLabel");
    answer(cx, true, LoginStatus::DisabledByWindows);
    assert_eq!(cx.opened_url().as_deref(), Some("ms-settings:startupapps"));
    for status in [LoginStatus::DisabledByWindows, LoginStatus::Registered] {
        gpui_kit::VisualTestContext::from_window(handle, cx).deactivate_window();
        cx.update_window(handle, |_, win, _| win.activate_window())
            .unwrap();
        answer(cx, false, status);
        click(cx, "settings.launchAtLoginLabel");
        if status == LoginStatus::DisabledByWindows {
            answer(cx, true, status);
        } else {
            assert!(cx.read(|cx| settings.read(cx).dirty()));
        }
    }
}

fn available_update() -> Snapshot {
    use patina_updater::{Phase, Release, Target};
    let mut snapshot = Snapshot::idle("1.0.0");
    snapshot.phase = Phase::Available;
    snapshot.release = Some(Release {
        version: "1.1.0".into(),
        notes: String::new(),
        target: Target::current().unwrap(),
        url: "https://example.invalid/update".into(),
        signature: String::new(),
        size: 1024,
    });
    snapshot
}

#[gpui_kit::test]
fn settings_press_reads_once_and_first_frame_uses_the_saved_values(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, test::TestEventExt};

    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, weak) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let preferences_request = || {
        requests.try_iter().find_map(|message| match message {
            FromWindow::Request(id, query) if matches!(*query, WindowRequest::Preferences) => {
                Some(id)
            }
            _ => None,
        })
    };
    cx.update(|cx| {
        handle
            .update(cx, |_, win, cx| {
                win.render_frame(cx);
                let target = win.find("settings.title").bounds().center();
                let outside = win.find("dashboard.title").bounds().center();
                win.pointer_move(target, None, cx);
                win.pointer_down(target, MouseButton::Left, cx);
                let abandoned = preferences_request().unwrap();
                win.pointer_move(outside, Some(MouseButton::Left), cx);
                win.pointer_up(outside, MouseButton::Left, cx);
                assert!(weak.upgrade().unwrap().read(cx).pressed.is_none());
                client.test_answer(abandoned, Reply::Preferences(preferences()));
                win.pointer_move(target, None, cx);
                win.pointer_down(target, MouseButton::Left, cx);
                let id = preferences_request().expect("mouse down starts reading preferences");
                let mut saved = preferences();
                saved.timeline_merge_gap_secs = 300;
                client.test_answer(id, Reply::Preferences(saved));
                assert!(matches!(
                    weak.upgrade().unwrap().read(cx).page,
                    Page::Today(_)
                ));
                win.pointer_up(target, MouseButton::Left, cx);
                assert!(matches!(
                    weak.upgrade().unwrap().read(cx).page,
                    Page::Settings(_)
                ));
                assert_eq!(
                    win.find("settings.timelineMergeGapLabel-1").disabled(),
                    Some(true)
                );
                assert_eq!(win.find("save").disabled(), Some(true));
                assert!(
                    preferences_request().is_none(),
                    "click reuses the read from mouse down"
                );
            })
            .unwrap()
    });
}

#[gpui_kit::test]
fn slow_settings_read_can_be_cancelled_and_failed_reads_can_be_retried(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, weak) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update(|cx| {
            handle
                .update(cx, |_, win, cx| {
                    win.render_frame(cx);
                    win.click(id, cx);
                })
                .unwrap()
        });
        cx.run_until_parked();
    };
    let request = || {
        requests
            .try_iter()
            .find_map(|message| match message {
                FromWindow::Request(id, query) if matches!(*query, WindowRequest::Preferences) => {
                    Some(id)
                }
                _ => None,
            })
            .expect("settings request")
    };

    click(cx, "settings.title");
    let abandoned = request();
    cx.update(|cx| {
        let main = weak.upgrade().unwrap();
        assert!(matches!(main.read(cx).page, Page::Today(_)));
        assert!(matches!(
            main.read(cx).opening_page,
            Some((Page::Settings(_), _))
        ));
    });
    click(cx, "about.title");
    client.test_answer(
        about_status_request(&requests),
        Reply::Update(Snapshot::idle("1.0.0")),
    );
    client.test_answer(abandoned, Reply::Preferences(preferences()));
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(matches!(
            weak.upgrade().unwrap().read(cx).page,
            Page::About(_)
        ))
    });

    click(cx, "settings.title");
    client.test_reject(
        request(),
        patina_desktop_protocol::RequestError::Disconnected,
    );
    cx.run_until_parked();
    click(cx, "retry");
    client.test_answer(request(), Reply::Preferences(preferences()));
    cx.run_until_parked();
    cx.update(|cx| {
        handle
            .update(cx, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.try_find("retry").is_none());
                win.click("settings.timelineMergeGapLabel-1", cx);
                assert!(weak.upgrade().unwrap().read(cx).dirty(cx));
            })
            .unwrap()
    });
}

#[gpui_kit::test]
fn keeping_a_settings_draft_restores_focus_and_cancel_discards_changes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, weak) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    cx.update(|cx| {
        handle
            .update(cx, |_, win, cx| {
                weak.update(cx, |main, cx| main.select(Section::Settings, win, cx))
                    .unwrap();
            })
            .unwrap()
    });
    cx.run_until_parked();
    let mut delivered = false;
    for msg in requests.try_iter() {
        if let FromWindow::Request(id, request) = msg
            && matches!(*request, WindowRequest::Preferences)
        {
            client.test_answer(id, Reply::Preferences(preferences()));
            delivered = true;
        }
    }
    assert!(delivered);
    cx.run_until_parked();
    cx.update(|cx| {
        handle
            .update(cx, |_, win, cx| {
                win.render_frame(cx);
                win.click("settings.timelineMergeGapLabel-1", cx);
                let main = weak.upgrade().unwrap();
                let Page::Settings(settings) = &main.read(cx).page else {
                    panic!("expected settings")
                };
                let settings = settings.clone();
                assert!(settings.read(cx).dirty());

                let previous = win.focused(cx).unwrap_or_else(|| cx.focus_handle());
                win.focus(&previous, cx);
                main.update(cx, |main, cx| main.select(Section::History, win, cx));
                assert!(main.read(cx).pending.is_some());
                win.render_frame(cx);
                let first = win.find("keep-editing").bounds();
                let opposite = win.find("save-before-switch").bounds();
                assert!(opposite.right() > first.left());
                win.render_frame(cx);
                assert_eq!(win.find("keep-editing").bounds(), first);
                assert_eq!(win.find("save-before-switch").bounds(), opposite);
                win.click("keep-editing", cx);
                assert!(main.read(cx).pending.is_none());
                assert!(settings.read(cx).dirty());
                assert!(previous.is_focused(win));
                win.render_frame(cx);
                win.click("cancel", cx);
                assert!(!settings.read(cx).dirty());
                win.render_frame(cx);
                win.click("settings.timelineMergeGapLabel-1", cx);
                main.update(cx, |main, cx| main.select(Section::History, win, cx));
                win.render_frame(cx);
                win.click("discard-edits", cx);
                assert!(main.read(cx).pending.is_none());
                assert!(!settings.read(cx).dirty());
                assert!(matches!(
                    main.read(cx).opening_page,
                    Some((Page::History(_), _))
                ));
            })
            .unwrap()
    });
}

#[gpui_kit::test]
fn closing_a_settings_draft_retains_focus_on_error_and_discard_sends_only_close(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    client
        .navigation
        .set(patina_desktop_protocol::MainNavigation {
            section: Section::Settings,
            ..client.navigation.get()
        });
    let (window, main) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.run_until_parked();
    let mut storage = None;
    for m in requests.try_iter() {
        if let FromWindow::Request(id, query) = m {
            match *query {
                WindowRequest::Preferences => {
                    client.test_answer(id, Reply::Preferences(preferences()))
                }
                WindowRequest::Storage(patina_activity_model::StorageRequest::Info) => {
                    storage = Some(id)
                }
                _ => {}
            }
        }
    }
    cx.run_until_parked();
    let login = requests
        .try_iter()
        .find_map(|m| match m {
            FromWindow::Request(id, query) if matches!(*query, WindowRequest::LoginStatus) => {
                Some(id)
            }
            _ => None,
        })
        .unwrap();
    client.test_answer(
        login,
        Reply::Login(patina_desktop_protocol::LoginStatus::Registered),
    );
    cx.run_until_parked();
    assert!(cx.update(|cx| matches!(main.upgrade().unwrap().read(cx).page, Page::Opening(_))));
    client.test_answer(storage.unwrap(), storage_info());
    cx.run_until_parked();
    click_and_settle(cx, window, "settings.timelineMergeGapLabel-1");
    let editor_focus = cx
        .update_window(window, |_, win, cx| {
            let focus = win.focused(cx).unwrap_or_else(|| cx.focus_handle());
            win.focus(&focus, cx);
            focus
        })
        .unwrap();
    click_and_settle(cx, window, "close");
    cx.update_window(window, |_, win, cx| {
        let main = main.upgrade().unwrap();
        win.press("escape", cx);
        assert!(main.read(cx).pending.is_none());
        assert!(main.read(cx).dirty(cx));
        assert!(editor_focus.is_focused(win));
    })
    .unwrap();
    click_and_settle(cx, window, "close");
    click_and_settle(cx, window, "save-before-switch");
    let writes: Vec<_> = requests
        .try_iter()
        .filter_map(|m| match m {
            FromWindow::Request(id, req) if matches!(*req, WindowRequest::SavePreferences(..)) => {
                Some(id)
            }
            FromWindow::MainClosed => panic!("closed before save"),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 1);
    cx.update_window(window, |_, win, cx| {
        main.upgrade()
            .unwrap()
            .update(cx, |m, cx| m.discard(win, cx));
        assert!(main.upgrade().unwrap().read(cx).pending.is_some());
    })
    .unwrap();
    client.test_reject(writes[0], patina_desktop_protocol::RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        let main = main.upgrade().unwrap();
        assert!(main.read(cx).pending.is_none());
        assert!(main.read(cx).dirty(cx));
        assert!(editor_focus.is_focused(win));
    })
    .unwrap();
    click_and_settle(cx, window, "close");
    click_and_settle(cx, window, "discard-edits");
    assert!(main.upgrade().is_none());
    let mut closed = 0;
    for m in requests.try_iter() {
        match m {
            FromWindow::MainClosed => closed += 1,
            FromWindow::Request(_, req) if matches!(*req, WindowRequest::SavePreferences(..)) => {
                panic!("discard wrote preferences")
            }
            _ => (),
        }
    }
    assert_eq!(closed, 1);
}

#[gpui_kit::test]
fn failed_save_retries_the_same_draft_and_conflict_cancel_loads_latest(cx: &mut TestAppContext) {
    use patina_desktop_protocol::RequestError;

    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, weak) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    cx.update(|cx| {
        handle
            .update(cx, |_, win, cx| {
                weak.update(cx, |main, cx| main.select(Section::Settings, win, cx))
                    .unwrap();
            })
            .unwrap()
    });
    let request = || {
        requests
            .try_iter()
            .find_map(|message| match message {
                FromWindow::Request(id, query)
                    if matches!(
                        query.as_ref(),
                        WindowRequest::SavePreferences(..) | WindowRequest::Preferences
                    ) =>
                {
                    Some((id, *query))
                }
                _ => None,
            })
            .expect("expected settings request")
    };
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update(|cx| {
            handle
                .update(cx, |_, win, cx| {
                    win.render_frame(cx);
                    win.click(id, cx);
                })
                .unwrap()
        });
        cx.run_until_parked();
    };
    cx.run_until_parked();
    let (id, WindowRequest::Preferences) = request() else {
        panic!("expected initial load")
    };
    let initial = preferences();
    client.test_answer(id, Reply::Preferences(initial.clone()));
    cx.run_until_parked();
    cx.update(|cx| assert!(weak.upgrade().unwrap().read(cx).save_toast.is_none()));
    click(cx, "settings.timelineMergeGapLabel-1");
    cx.update(|cx| {
        assert_eq!(
            weak.upgrade()
                .unwrap()
                .read(cx)
                .save_toast
                .as_ref()
                .unwrap()
                .message,
            "settings.unsaved"
        )
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(30));
    cx.run_until_parked();
    click(cx, "settings.timelineMergeGapLabel-1");
    cx.update(|cx| assert!(weak.upgrade().unwrap().read(cx).save_toast.is_some()));
    click(cx, "cancel");
    cx.update(|cx| assert!(weak.upgrade().unwrap().read(cx).save_toast.is_none()));
    click(cx, "settings.timelineMergeGapLabel-1");
    cx.update(|cx| {
        assert_eq!(
            weak.upgrade()
                .unwrap()
                .read(cx)
                .save_toast
                .as_ref()
                .unwrap()
                .message,
            "settings.unsaved"
        )
    });
    click(cx, "save");
    let (id, WindowRequest::SavePreferences(old, draft)) = request() else {
        panic!("expected save")
    };
    assert!(old == initial && old != draft);
    client.test_reject(id, RequestError::Rejected("disk unavailable".into()));
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(
            weak.upgrade()
                .unwrap()
                .read(cx)
                .save_toast
                .as_ref()
                .is_none_or(|toast| toast.message != "common.saved")
        )
    });
    click(cx, "retry");
    let (id, WindowRequest::SavePreferences(retried_old, retried_draft)) = request() else {
        panic!("Retry must resend the edited draft")
    };
    assert!(old == retried_old && draft == retried_draft);
    client.test_reject(id, RequestError::Conflict("concurrent edit".into()));
    cx.run_until_parked();
    cx.update(|cx| {
        let main = weak.upgrade().unwrap();
        let Page::Settings(s) = &main.read(cx).page else {
            panic!("expected Settings")
        };
        assert!(s.read(cx).dirty());
    });
    click(cx, "cancel");
    let (id, WindowRequest::Preferences) = request() else {
        panic!("Cancel must reload committed values after a conflict")
    };
    cx.update(|cx| {
        handle
            .update(cx, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(
                    win.find("settings.timelineMergeGapLabel-1").disabled(),
                    Some(true)
                );
                assert_eq!(win.find("save").disabled(), Some(true));
            })
            .unwrap()
    });
    let mut latest = initial;
    latest.timeline_merge_gap_secs = 60;
    client.test_answer(id, Reply::Preferences(latest.clone()));
    cx.run_until_parked();
    click(cx, "settings.timelineMergeGapLabel-1");
    click(cx, "save");
    let (id, WindowRequest::SavePreferences(base, edit)) = request() else {
        panic!("expected saving against the reloaded values")
    };
    assert!(base == latest && edit.timeline_merge_gap_secs == 120);
    client.test_answer(id, Reply::Done);
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            weak.upgrade()
                .unwrap()
                .read(cx)
                .save_toast
                .as_ref()
                .unwrap()
                .message,
            "common.saved"
        )
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    cx.update(|cx| assert!(weak.upgrade().unwrap().read(cx).save_toast.is_none()));
}

#[gpui_kit::test]
fn titlebar_update_retains_settings_and_guards_installation_of_a_ready_update(
    cx: &mut TestAppContext,
) {
    use patina_activity_model::StorageRequest;
    use patina_updater::Phase;
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, weak) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    click_and_settle(cx, handle, "settings.title");
    let id = requests
        .try_iter()
        .find_map(|msg| match msg {
            FromWindow::Request(id, r) if matches!(*r, WindowRequest::Preferences) => Some(id),
            _ => None,
        })
        .expect("settings draft");
    client.test_answer(id, Reply::Preferences(preferences()));
    cx.run_until_parked();
    click_and_settle(cx, handle, "settings.timelineMergeGapLabel-1");
    cx.update_window(handle, |_, win, cx| win.simulate_next_frame(cx))
        .unwrap();
    cx.run_until_parked();
    gpui_kit::VisualTestContext::from_window(handle, cx).deactivate_window();
    cx.update(|cx| {
        let main = weak.upgrade().unwrap();
        assert!(main.read(cx).dirty(cx));
        assert!(!main.read(cx).can_background_install(cx));
    });
    cx.update_window(handle, |_, win, _| win.activate_window())
        .unwrap();
    let mut status = available_update();
    status.phase = Phase::Ready;
    cx.update_window(handle, |_, win, cx| {
        weak.update(cx, |w, cx| w.update_changed(status.clone(), win, cx))
            .unwrap()
    })
    .unwrap();
    for action in ["later-update", "install-detail"] {
        click_and_settle(cx, handle, "titlebar-update");
        client.test_answer(
            about_status_request(&requests),
            Reply::Update(status.clone()),
        );
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.find("release-link");
            assert!(win.try_find("about-update-card").is_none());
        })
        .unwrap();
        click_and_settle(cx, handle, action);
        cx.update(|cx| {
            let main = weak.upgrade().unwrap();
            assert!(main.read(cx).dirty(cx));
            assert_eq!(main.read(cx).page.section(), Section::Settings);
        });
    }
    assert!(!requests.try_iter().any(
        |msg| matches!(msg, FromWindow::Request(_, r) if matches!(*r, WindowRequest::InstallUpdate))
    ));
    click_and_settle(cx, handle, "keep-editing");
    click_and_settle(cx, handle, "install-detail");
    click_and_settle(cx, handle, "discard-edits");
    assert!(requests.try_iter().any(|msg| matches!(msg, FromWindow::Request(_, r)
        if matches!(*r, WindowRequest::Storage(StorageRequest::ResumeAfterUpdate(Some(ref section))) if section == "Settings"))));
}

#[gpui_kit::test]
fn about_automatic_updates_commits_the_switch_and_retains_its_value_on_write_failure(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    click_and_settle(cx, handle, "about.title");
    let mut snapshot = Snapshot::idle("1.0.0");
    client.test_answer(
        about_status_request(&requests),
        Reply::Update(snapshot.clone()),
    );
    cx.run_until_parked();
    let toggle = |cx: &mut TestAppContext, expected| {
        click_and_settle(cx, handle, "automatic-updates");
        requests.try_iter().find_map(|msg| match msg {
            FromWindow::Request(id, r) if matches!(*r, WindowRequest::SetAutomaticUpdates(v) if v==expected) => Some(id),
            _ => None,
        }).expect("switch sent the new value")
    };
    let id = toggle(cx, true);
    snapshot.automatic = true;
    client.test_answer(id, Reply::Update(snapshot));
    cx.run_until_parked();
    let id = toggle(cx, false);
    client.test_reject(id, patina_desktop_protocol::RequestError::Busy);
    cx.run_until_parked();
    toggle(cx, false);
}

#[gpui_kit::test]
fn about_shows_the_actual_update_actions_on_first_frame_and_reentry(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, px, test::TestEventExt};
    use patina_desktop_protocol::RequestError;
    use patina_updater::Phase;

    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let has = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.try_find(id).is_some()
        })
        .unwrap()
    };
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let about = win.find("about.title").bounds().center();
        let today = win.find("dashboard.title").bounds().center();
        win.pointer_move(about, None, cx);
        win.pointer_down(about, MouseButton::Left, cx);
        let cancelled = about_status_request(&requests);
        win.pointer_move(today, Some(MouseButton::Left), cx);
        win.pointer_up(today, MouseButton::Left, cx);
        client.test_answer(cancelled, Reply::Update(available_update()));
    })
    .unwrap();
    cx.run_until_parked();
    assert!(has(cx, "today-ranking-panel"));
    click_and_settle(cx, handle, "about.title");
    let abandoned = about_status_request(&requests);
    assert!(has(cx, "today-ranking-panel"));
    assert!(!has(cx, "about-update-card"));
    click_and_settle(cx, handle, "dashboard.title");
    client.test_answer(abandoned, Reply::Update(Snapshot::idle("1.0.0")));
    cx.run_until_parked();
    assert!(has(cx, "today-ranking-panel"));
    let mut status = available_update();
    status.phase = Phase::Ready;
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let about = win.find("about.title").bounds().center();
        win.pointer_move(about, None, cx);
        win.pointer_down(about, MouseButton::Left, cx);
        client.test_answer(
            about_status_request(&requests),
            Reply::Update(status.clone()),
        );
        assert!(win.try_find("about-update-card").is_none());
        win.pointer_up(about, MouseButton::Left, cx);
        win.render_frame(cx);
        let card = win.find("about-update-card").bounds();
        let check = win.find("check-updates").bounds();
        assert!(win.try_find("install-update").is_none());
        win.find(patina_i18n::text(
            client.locale.get(),
            "update.dialogDownloaded",
        ));
        let automatic = win.find("automatic-updates").bounds();
        assert!((card.size.height - px(102.4)).abs() <= px(1.));
        assert!((check.center().y - card.top() - px(25.6)).abs() <= px(1.));
        assert!((card.bottom() - automatic.center().y - px(25.6)).abs() <= px(1.));
        assert!(!requests.try_iter().any(|message| matches!(
            message, FromWindow::Request(_, query) if matches!(*query, WindowRequest::Update(_))
        )));
    })
    .unwrap();
    assert!(has(cx, "check-updates"));
    click_and_settle(cx, handle, "dashboard.title");
    click_and_settle(cx, handle, "about.title");
    assert!(has(cx, "check-updates"));
    client.test_reject(about_status_request(&requests), RequestError::Busy);
    cx.run_until_parked();
    assert!(has(cx, "check-updates"));
    click_and_settle(cx, handle, "dashboard.title");
    click_and_settle(cx, handle, "about.title");
    status.phase = Phase::Downloading;
    client.test_answer(about_status_request(&requests), Reply::Update(status));
    cx.run_until_parked();
    assert!(has(cx, "update-progress"));
    click_and_settle(cx, handle, "dashboard.title");
    click_and_settle(cx, handle, "about.title");
    assert!(has(cx, "today-ranking-panel"));
    client.test_reject(about_status_request(&requests), RequestError::Disconnected);
    cx.run_until_parked();
    assert!(has(cx, "downloads"));
    assert!(!has(cx, "update-progress"));
    click_and_settle(cx, handle, "downloads");
    assert!(requests.try_iter().any(|message| matches!(message, FromWindow::Request(_, request)
        if matches!(*request, WindowRequest::OpenExternal(ref url) if url == "https://github.com/Ceceliaee/patina/releases/latest"))));
    assert!(!has(cx, "later-update"));
}

#[gpui_kit::test]
fn a_recovered_update_offers_manual_download_even_with_automatic_updates(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, main) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let mut status = available_update();
    status.automatic = true;
    status.background_install_supported = true;
    for hold in [false, true] {
        status.confirmation_required = hold;
        cx.update_window(handle, |_, win, cx| {
            main.update(cx, |m, cx| m.update_changed(status.clone(), win, cx))
                .unwrap();
            win.render_frame(cx);
            assert_eq!(win.try_find("titlebar-update").is_some(), hold);
        })
        .unwrap();
    }
    click_and_settle(cx, handle, "titlebar-update");
    client.test_answer(about_status_request(&requests), Reply::Update(status));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.within("update-dialog-body").find(patina_i18n::text(
            client.locale.get(),
            "update.dialogAvailableDetail",
        ));
        win.find("download-detail");
        assert!(win.try_find("install-detail").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn manual_update_opens_existing_progress_and_later_stays_dismissed(cx: &mut TestAppContext) {
    use patina_updater::{BackgroundWindows, Phase};
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, main) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    let windows = crate::windows::AppWindows::with_test_main((handle, main.clone()));
    answer_empty_today(cx, &client, &requests);
    let mut status = available_update();
    status.automatic = true;
    status.background_install_supported = true;
    status.phase = Phase::Downloading;
    status.release.as_mut().unwrap().notes = "Release summary".into();
    cx.update_window(handle, |_, win, cx| {
        main.update(cx, |m, cx| m.update_changed(status.clone(), win, cx))
            .unwrap();
        win.render_frame(cx);
        assert!(win.try_find("titlebar-update").is_none());
    })
    .unwrap();
    click_and_settle(cx, handle, "about.title");
    client.test_answer(
        about_status_request(&requests),
        Reply::Update(status.clone()),
    );
    cx.run_until_parked();
    click_and_settle(cx, handle, "check-updates");
    client.test_answer(about_check_request(&requests), Reply::Update(status));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.within("update-release-notes").find("Release summary");
        win.within("update-dialog-body").find(patina_i18n::text(
            client.locale.get(),
            "update.backgroundDownloadingDetail",
        ));
        assert!(win.try_find("retry-update").is_none());
        assert!(win.try_find("download-detail").is_none());
    })
    .unwrap();
    click_and_settle(cx, handle, "later-update");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    let mut ready = available_update();
    ready.phase = Phase::Ready;
    ready.automatic = true;
    client.test_answer(about_status_request(&requests), Reply::Update(ready));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("later-update").is_none());
        assert!(win.try_find("install-update").is_none());
        win.simulate_next_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    gpui_kit::VisualTestContext::from_window(handle, cx).deactivate_window();
    assert_eq!(
        cx.update(|cx| windows.background_update_state(cx)),
        Some(BackgroundWindows::Main {
            mini_expanded: None
        })
    );
    cx.update_window(handle, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| windows.background_update_state(cx)), None);
}

#[gpui_kit::test]
fn update_check_and_current_status_stay_in_the_card(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.update_window(handle, |_, win, cx| win.click("about.title", cx))
        .unwrap();
    let mut status = Snapshot::idle("1.10.0");
    status.phase = patina_updater::Phase::Checking;
    status.automatic = true;
    client.test_answer(
        about_status_request(&requests),
        Reply::Update(status.clone()),
    );
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.click("check-updates", cx);
        win.render_frame(cx);
        assert_eq!(win.find("check-updates").disabled(), Some(true));
        assert!(win.try_find("later-update").is_none());
        assert!(win.try_find("release-link").is_none());
        assert!(win.try_find("update-progress").is_none());
    })
    .unwrap();
    cx.run_until_parked();
    client.test_reject(
        about_check_request(&requests),
        patina_desktop_protocol::RequestError::Disconnected,
    );
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.click("retry-update", cx);
        win.render_frame(cx);
        assert_eq!(win.find("check-updates").disabled(), Some(true));
        assert!(win.try_find("later-update").is_none());
        assert!(win.try_find("update-progress").is_none());
    })
    .unwrap();
    cx.run_until_parked();
    status.phase = patina_updater::Phase::Current;
    client.test_answer(about_check_request(&requests), Reply::Update(status));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_ne!(win.find("check-updates").disabled(), Some(true));
        win.find("releases");
        assert!(win.try_find("release-link").is_none());
        assert!(win.try_find("later-update").is_none());
        assert!(win.try_find("update-progress").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn update_dialog_selects_notes_for_current_locale(cx: &mut TestAppContext) {
    use patina_i18n::Locale;
    use patina_updater::Phase;

    const BILINGUAL: &str =
        "zh-CN: 更新：第一行\r\n\r\n第二段\r\nen-US: Update: first line\n\nSecond paragraph";
    const CHINESE: &str = "更新：第一行\r\n\r\n第二段";
    const ENGLISH: &str = "Update: first line\n\nSecond paragraph";
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    let click = |cx: &mut TestAppContext, id| {
        cx.update_window(handle, |_, win, cx| win.click(id, cx))
            .unwrap();
        cx.run_until_parked();
    };
    click(cx, "about.title");
    client.test_answer(
        about_status_request(&requests),
        Reply::Update(Snapshot::idle("1.0.0")),
    );
    cx.run_until_parked();
    for (locale, raw, expected) in [
        (Locale::ZhCn, BILINGUAL, Some(CHINESE)),
        (Locale::EnUs, BILINGUAL, Some(ENGLISH)),
        (Locale::RuRu, BILINGUAL, Some(ENGLISH)),
        (Locale::Es, BILINGUAL, Some(ENGLISH)),
        (Locale::Es, "zh-CN: 旧说明\nen-US: ", Some("旧说明")),
        (Locale::ZhCn, "en-US: English only", Some("English only")),
        (
            Locale::EnUs,
            "  Old: text\n\nwith en-US: inside  ",
            Some("  Old: text\n\nwith en-US: inside  "),
        ),
        (Locale::ZhCn, " \r\n ", None),
        (Locale::EnUs, "", None),
    ] {
        client.locale.set(locale);
        click(cx, "check-updates");
        let mut status = available_update();
        status.release.as_mut().unwrap().notes = raw.into();
        client.test_answer(
            about_check_request(&requests),
            Reply::Update(status.clone()),
        );
        cx.run_until_parked();
        for phase in [Phase::Available, Phase::Ready] {
            if phase == Phase::Ready {
                click(cx, "download-detail");
                let id = requests
                    .try_iter()
                    .find_map(|msg| match msg {
                        FromWindow::Request(id, r)
                            if matches!(*r, WindowRequest::Update(UpdateRequest::Download)) =>
                        {
                            Some(id)
                        }
                        _ => None,
                    })
                    .unwrap();
                status.phase = Phase::Ready;
                client.test_answer(id, Reply::Update(status.clone()));
                cx.run_until_parked();
            }
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(
                    win.try_find("update-release-notes").is_some(),
                    expected.is_some()
                );
                if let Some(content) = expected {
                    win.within("update-release-notes").find(content);
                }
                if raw == BILINGUAL {
                    assert!(
                        win.try_find(if expected == Some(CHINESE) {
                            ENGLISH
                        } else {
                            CHINESE
                        })
                        .is_none()
                    );
                    assert!(win.try_find(BILINGUAL).is_none());
                }
                win.find(if phase == Phase::Available {
                    "download-detail"
                } else {
                    "install-detail"
                });
            })
            .unwrap();
        }
        click(cx, "later-update");
    }
}

#[gpui_kit::test]
fn update_install_submits_once_from_detail_or_later(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, test::TestEventExt};
    use patina_activity_model::StorageRequest;
    use patina_desktop_protocol::RequestError;
    use patina_updater::Phase;

    cx.update(gpui_kit::init);
    for later in [false, true] {
        let (client, requests) = crate::client::Client::test_connection();
        let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        let pending = || {
            requests
                .try_iter()
                .filter_map(|message| match message {
                    FromWindow::Request(id, r) => Some((id, *r)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        click_and_settle(cx, handle, "about.title");
        client.test_answer(
            about_status_request(&requests),
            Reply::Update(Snapshot::idle("1.0.0")),
        );
        cx.run_until_parked();
        click_and_settle(cx, handle, "check-updates");
        client.test_answer(
            about_check_request(&requests),
            Reply::Update(available_update()),
        );
        cx.run_until_parked();
        click_and_settle(cx, handle, "download-detail");
        let download = pending();
        let [(id, WindowRequest::Update(UpdateRequest::Download))] = download.as_slice() else {
            panic!("expected one download");
        };
        let mut ready = available_update();
        ready.phase = Phase::Ready;
        client.test_answer(*id, Reply::Update(ready.clone()));
        cx.run_until_parked();
        if later {
            click_and_settle(cx, handle, "later-update");
            click_and_settle(cx, handle, "check-updates");
            client.test_answer(about_check_request(&requests), Reply::Update(ready.clone()));
            cx.run_until_parked();
            cx.update_window(handle, |_, win, cx| {
                win.press("escape", cx);
                win.render_frame(cx);
                assert!(win.try_find("install-detail").is_none());
                win.press("enter", cx);
            })
            .unwrap();
            cx.run_until_parked();
            client.test_answer(about_check_request(&requests), Reply::Update(ready));
            cx.run_until_parked();
            assert!(pending().is_empty());
        }
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let button = win.find("install-detail").bounds().center();
            for _ in 0..2 {
                win.pointer_down(button, MouseButton::Left, cx);
                win.pointer_up(button, MouseButton::Left, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("confirm-install").is_none());
            assert_eq!(win.find("check-updates").disabled(), Some(true));
        })
        .unwrap();
        let resume = pending();
        let [(id, WindowRequest::Storage(StorageRequest::ResumeAfterUpdate(Some(page))))] =
            resume.as_slice()
        else {
            panic!("expected one installation handoff");
        };
        assert_eq!(page, "About");
        client.test_answer(*id, Reply::Done);
        cx.run_until_parked();
        let installs = pending();
        let [(id, WindowRequest::InstallUpdate)] = installs.as_slice() else {
            panic!("expected exactly one install request");
        };
        client.test_reject(*id, RequestError::Rejected("fixture launch failure".into()));
        cx.run_until_parked();
        let clear = pending();
        let [(id, WindowRequest::Storage(StorageRequest::ResumeAfterUpdate(Some(page))))] =
            clear.as_slice()
        else {
            panic!("expected to clear the resume page after launch failure");
        };
        assert!(page.is_empty());
        client.test_answer(*id, Reply::Done);
        cx.run_until_parked();
        click_and_settle(cx, handle, "check-updates");
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.find("install-detail");
            win.within("update-dialog-body")
                .find("fixture launch failure");
        })
        .unwrap();
        click_and_settle(cx, handle, "later-update");
        assert!(pending().is_empty());
    }
}

#[gpui_kit::test]
fn only_release_notes_scroll_in_the_update_dialog(cx: &mut TestAppContext) {
    use gpui_kit::{ScrollDelta, point, px, size};

    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.simulate_window_resize(handle, size(px(800.), px(520.)));
    cx.update_window(handle, |_, win, cx| win.click("about.title", cx))
        .unwrap();
    client.test_answer(
        about_status_request(&requests),
        Reply::Update(Snapshot::idle("1.0.0")),
    );
    cx.run_until_parked();
    let open_notes = |cx: &mut TestAppContext, notes: String| {
        cx.update_window(handle, |_, win, cx| win.click("check-updates", cx))
            .unwrap();
        cx.run_until_parked();
        let mut status = available_update();
        status.release.as_mut().unwrap().notes = notes;
        client.test_answer(about_check_request(&requests), Reply::Update(status));
        cx.run_until_parked();
    };
    open_notes(cx, "Release notes".into());
    let short = cx
        .update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let body = win.find("update-dialog-body").bounds();
            let notes = win.find("update-release-notes").bounds();
            assert!((body.bottom() - notes.bottom()).abs() <= px(1.));
            win.click("later-update", cx);
            body
        })
        .unwrap();
    let long_notes = "Release notes\n".repeat(100);
    open_notes(cx, long_notes.clone());
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let body = win.find("update-dialog-body").bounds();
        let footer = win.find("download-detail").bounds();
        let notes = win.find("update-release-notes").bounds();
        let expected_width = px(500. - 2. * quietpro::DIALOG_FRAME_INSET);
        assert!((body.size.width - expected_width).abs() <= px(1.));
        assert_eq!(body.size.width, short.size.width);
        assert!(body.size.height > short.size.height);
        let version = win.find("v1.0.0 → v1.1.0").bounds();
        let text = win
            .within("update-release-notes")
            .find(long_notes.clone())
            .bounds();
        let gutter = win.find("update-notes-scrollbar").bounds();
        assert!(text.bottom() > notes.bottom());
        assert_eq!(
            (gutter.top(), gutter.bottom()),
            (notes.top(), notes.bottom())
        );
        assert!(gutter.left() >= notes.right());
        assert!(body.bottom() <= footer.top() && footer.bottom() < win.viewport_size().height);
        win.scroll(
            "update-release-notes",
            ScrollDelta::Pixels(point(px(0.), px(-10000.))),
            cx,
        );
        let end = win
            .within("update-release-notes")
            .find(long_notes.clone())
            .bounds();
        assert!((notes.bottom() - end.bottom()).abs() <= px(1.));
        assert_eq!(win.find("v1.0.0 → v1.1.0").bounds(), version);
        assert_eq!(win.find("update-release-notes").bounds(), notes);
        assert_eq!(win.find("download-detail").bounds(), footer);
    })
    .unwrap();
}

#[gpui_kit::test]
fn update_progress_moves_to_the_card_after_later(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    let dismiss_and_check_progress = |win: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        for in_card in [false, true] {
            if in_card {
                win.click("later-update", cx);
            }
            win.render_frame(cx);
            assert!(win.try_find("installer-link").is_none());
            assert_eq!(win.find_all("update-progress").len(), 1);
            assert_eq!(win.find("update-progress").value(), None);
            let card = win.within("about-update-card");
            assert_eq!(card.try_find("update-progress").is_some(), in_card);
        }
    };
    cx.update_window(handle, |_, win, cx| win.click("about.title", cx))
        .unwrap();
    client.test_answer(
        about_status_request(&requests),
        Reply::Update(Snapshot::idle("1.0.0")),
    );
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.click("check-updates", cx);
        win.render_frame(cx);
        assert!(win.try_find("later-update").is_none());
    })
    .unwrap();
    cx.run_until_parked();
    client.test_answer(
        about_check_request(&requests),
        Reply::Update(available_update()),
    );
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let later = win.find("later-update").bounds();
        let notes = win.find("release-link").bounds();
        let download = win.find("download-detail").bounds();
        assert!(later.right() <= notes.left() && notes.right() <= download.left());
        win.click("download-detail", cx);
        dismiss_and_check_progress(win, cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn update_progress_reports_only_observed_bytes(cx: &mut TestAppContext) {
    use gpui_kit::px;
    cx.update(gpui_kit::init);
    for (size, received, expected) in [
        (0, 0, None),
        (0, 256, None),
        (1024, 0, None),
        (1024, 256, Some("25%")),
        (1024, 512, Some("50%")),
        (1024, 1024, Some("100%")),
        (1024, 1200, Some("100%")),
    ] {
        let (client, requests) = crate::client::Client::test_connection();
        let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        cx.update_window(handle, |_, win, cx| win.click("about.title", cx))
            .unwrap();
        let mut snapshot = available_update();
        snapshot.phase = patina_updater::Phase::Downloading;
        snapshot.release.as_mut().unwrap().size = size;
        snapshot.received_bytes = received;
        client.test_answer(about_status_request(&requests), Reply::Update(snapshot));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("update-progress").value(), expected);
            assert_eq!(win.find_all("update-progress").len(), 1);
            let caption = match expected {
                Some(value) => format!("{value} ･ 0.0 / 0.0 MiB"),
                None => patina_i18n::messages::update_progress_pending(client.locale.get()),
            };
            let label = win.find(caption).bounds();
            let bar = win.find("update-progress").bounds();
            let status = win
                .find(patina_i18n::text(client.locale.get(), "update.downloading"))
                .bounds();
            let check = win.find("check-updates").bounds();
            assert!(status.right() < label.left() && bar.right() < check.left());
            assert_eq!(label.left(), bar.left());
            assert!(label.bottom() < bar.top() && bar.size.width > px(0.));
            let progress_center = (label.top() + bar.bottom()) / 2.;
            assert!((progress_center - status.center().y).abs() <= px(1.));
            assert!((progress_center - check.center().y).abs() <= px(1.));
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn failed_update_offers_the_same_manual_destination_before_and_after_later(
    cx: &mut TestAppContext,
) {
    const NETWORK_DIAGNOSTIC: &str = "request failed at https://example.invalid/fixture-manifest";
    cx.update(gpui_kit::init);
    for with_release in [false, true] {
        let (client, requests) = crate::client::Client::test_connection();
        let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        let click = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                win.click(id, cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        click(cx, "about.title");
        client.test_answer(
            about_status_request(&requests),
            Reply::Update(Snapshot::idle("1.0")),
        );
        cx.run_until_parked();
        click(cx, "check-updates");
        let mut failed = if with_release {
            available_update()
        } else {
            Snapshot::idle("1.0")
        };
        failed.phase = patina_updater::Phase::Failed;
        failed.error = Some(NETWORK_DIAGNOSTIC.into());
        client.test_answer(about_check_request(&requests), Reply::Update(failed));
        cx.run_until_parked();
        let expected = if with_release {
            "https://example.invalid/update"
        } else {
            "https://github.com/Ceceliaee/patina/releases/latest"
        };
        for id in ["manual-dialog-download", "downloads"] {
            if id == "downloads" {
                click(cx, "later-update");
            }
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                let (container, key) = match (id == "downloads", with_release) {
                    (false, false) => ("update-dialog-body", "update.checkErrorDetail"),
                    (false, true) => ("update-dialog-body", "update.downloadErrorDetail"),
                    (true, false) => ("about-update-card", "update.checkFailed"),
                    (true, true) => ("about-update-card", "update.downloadFailed"),
                };
                let copy = patina_i18n::text(client.locale.get(), key);
                win.within(container)
                    .find(gpui_kit::SharedString::from(copy));
                assert!(win.within(container).try_find(NETWORK_DIAGNOSTIC).is_none());
            })
            .unwrap();
            click(cx, id);
            client.test_answer(external_request(&requests, expected), Reply::Done);
            cx.run_until_parked();
        }
    }
}

#[gpui_kit::test]
fn feedback_link_failure_shows_toast_and_allows_retry(cx: &mut TestAppContext) {
    use patina_desktop_protocol::RequestError;

    cx.update(gpui_kit::init);
    let (client, requests) = crate::client::Client::test_connection();
    let (handle, main) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    let issues_request = || {
        external_request(
            &requests,
            "https://github.com/Ceceliaee/patina/issues/new/choose",
        )
    };

    click_and_settle(cx, handle, "about.title");
    client.test_answer(
        about_status_request(&requests),
        Reply::Update(Snapshot::idle("1.0.0")),
    );
    cx.run_until_parked();
    click_and_settle(cx, handle, "feedback");
    click_and_settle(cx, handle, "external");
    let first = issues_request();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let link = win.find("external");
        assert_eq!(link.label(), Some("GitHub Issues"));
        assert_eq!(link.disabled(), Some(true));
    })
    .unwrap();
    client.test_reject(first, RequestError::Rejected("no URL handler".into()));
    cx.run_until_parked();
    cx.update(|cx| assert!(main.upgrade().unwrap().read(cx).save_toast.is_some()));
    click_and_settle(cx, handle, "external");
    client.test_answer(issues_request(), Reply::Done);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("close-about").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn visible_save_toast_tracks_fullscreen_and_restore(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    cx.update(gpui_kit::init);
    let (client, _requests) = crate::client::Client::test_connection();
    let (window, weak) = cx.update(|cx| MainWindow::open(cx, client).unwrap());
    cx.simulate_window_resize(window, size(px(2048.), px(1104.)));
    cx.update_window(window, |_, win, cx| {
        weak.update(cx, |main, cx| main.show_save_toast(cx))
            .unwrap();
        for (toggle, top, inset, height) in [
            (false, 44., 8., 32.),
            (true, 55., 10., 40.),
            (true, 44., 8., 32.),
        ] {
            if toggle {
                win.toggle_fullscreen();
            }
            win.render_frame(cx);
            let toast = win.find("save-toast").bounds();
            assert_eq!(toast.top(), px(top));
            assert_eq!(win.viewport_size().width - toast.right(), px(inset));
            assert_eq!(toast.size.height, px(height));
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn repeated_save_feedback_restarts_expiry(cx: &mut TestAppContext) {
    use std::time::Duration;
    cx.update(gpui_kit::init);
    let (client, _requests) = crate::client::Client::test_connection();
    let (window, weak) = cx.update(|cx| MainWindow::open(cx, client).unwrap());
    let show = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            weak.update(cx, |main, cx| main.show_save_toast(cx))
                .unwrap()
        });
        cx.run_until_parked();
    };
    show(cx);
    let bounds = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find("save-toast").bounds()
        })
        .unwrap()
    };
    let first = bounds(cx);
    assert!(first.size.width > gpui_kit::px(0.));
    for delta in [16, 64, 80] {
        cx.executor().advance_clock(Duration::from_millis(delta));
        assert_eq!(bounds(cx), first);
    }
    cx.executor().advance_clock(Duration::from_secs(2));
    show(cx);
    assert_eq!(bounds(cx), first);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    cx.update(|cx| assert!(weak.upgrade().unwrap().read(cx).save_toast.is_some()));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|cx| assert!(weak.upgrade().unwrap().read(cx).save_toast.is_none()));
}

#[gpui_kit::test]
fn transient_feedback_restores_the_unsaved_reminder(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, _requests) = crate::client::Client::test_connection();
    let (_, weak) = cx.update(|cx| MainWindow::open(cx, client).unwrap());
    cx.update(|cx| {
        weak.update(cx, |main, cx| {
            main.update_edit_toast(true, cx);
            main.show_feedback("settings.storage.storageSnapshotRefreshed", cx);
        })
        .unwrap()
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            weak.upgrade()
                .unwrap()
                .read(cx)
                .save_toast
                .as_ref()
                .unwrap()
                .message,
            "settings.unsaved"
        )
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(30));
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            weak.upgrade()
                .unwrap()
                .read(cx)
                .save_toast
                .as_ref()
                .unwrap()
                .message,
            "settings.unsaved"
        )
    });
}

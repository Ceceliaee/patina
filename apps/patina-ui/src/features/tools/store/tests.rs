use super::super::tests::next_tool_request;
use super::{Installed, OfficialStatus, Tools, market_refresh_due, now_ms};
use crate::client::Client;
use gpui_kit::{
    AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, point, px, size,
    test::TestWindowExt,
};
use patina_desktop_protocol::{
    Reply, RequestError,
    tools::{Manifest, PluginAccount, Preview, ToolRequest},
};

fn plugin(id: &str, requires_service: bool) -> Installed {
    Installed {
        manifest: Manifest {
            id: id.into(),
            name: id.into(),
            version: "1.0.0".into(),
            api: 1,
            entry: "panel.wasm".into(),
            capabilities: vec![],
            requires_service,
            presentation: None,
        },
        generation: "local-version".into(),
        disabled: false,
    }
}

#[test]
fn market_refresh_uses_the_last_success_and_ignores_future_timestamps() {
    let now = 1_000_000;
    assert!(market_refresh_due(None, now));
    assert!(market_refresh_due(Some(now + 1), now));
    assert!(!market_refresh_due(Some(now), now));
    assert!(!market_refresh_due(Some(now - 299_999), now));
    assert!(market_refresh_due(Some(now - 300_000), now));
}

#[gpui_kit::test]
fn account_refresh_preserves_market_detail_and_restores_usable_focus(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, page) = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(1080.), px(740.)),
            ))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let signed = PluginAccount {
        configured: true,
        email: Some("test@example.test".into()),
        ..Default::default()
    };
    let list = |cx: &mut TestAppContext| {
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected plugin list")
        };
        client.test_answer(id, Reply::Tools((vec![plugin("paid", true)], false, None)));
        cx.run_until_parked();
    };
    let account = |cx: &mut TestAppContext| {
        let (id, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
            panic!("expected local account")
        };
        client.test_answer(id, Reply::PluginAccount(signed.clone()));
        cx.run_until_parked();
    };
    let settings = |cx: &mut TestAppContext| {
        let (id, ToolRequest::Preferences) = next_tool_request(&requests) else {
            panic!("expected plugin settings")
        };
        client.test_answer(id, Reply::NoticePreferences(Default::default()));
        account(cx);
    };
    list(cx);
    account(cx);
    for market in [false, true] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("tool-settings", cx);
        })
        .unwrap();
        settings(cx);
        let (refresh, ToolRequest::RefreshAccount) = next_tool_request(&requests) else {
            panic!("expected an account refresh")
        };
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press("escape", cx);
            win.render_frame(cx);
            assert_eq!(win.find("plugin-login").disabled(), Some(true));
            if market {
                win.click("tool-manager", cx);
            }
        })
        .unwrap();
        if market {
            list(cx);
            let (id, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
                panic!("expected local market status")
            };
            client.test_answer(
                id,
                Reply::OfficialStatus(OfficialStatus {
                    last_checked_ms: Some(now_ms()),
                    account: signed.clone(),
                    ..Default::default()
                }),
            );
            cx.run_until_parked();
        }
        let trigger = if market {
            "market-manage"
        } else {
            "plugin-login"
        };
        cx.update_window(window, |_, win, cx| {
            if market {
                win.render_frame(cx);
                win.click("plugin-actions-paid", cx);
                win.render_frame(cx);
                win.click("details-paid", cx);
            }
            win.render_frame(cx);
            assert_eq!(win.find(trigger).disabled(), Some(true));
            page.update(cx, |t, cx| t.open_plugin_login(cx));
            assert!(page.read(cx).settings.is_none());
            if market {
                win.render_frame(cx);
                win.find("market-detail-paid");
            }
            assert!(requests.try_recv().is_err());
        })
        .unwrap();
        client.test_answer(refresh, Reply::PluginAccount(signed.clone()));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_ne!(win.find(trigger).disabled(), Some(true));
            win.click(trigger, cx);
        })
        .unwrap();
        settings(cx);
        let (id, ToolRequest::OpenAccount) = next_tool_request(&requests) else {
            panic!("expected account management")
        };
        client.test_answer(id, Reply::PluginAccount(signed.clone()));
        cx.run_until_parked();
        assert!(requests.try_recv().is_err());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press("escape", cx);
            win.render_frame(cx);
            let target = if market { "tool-settings" } else { trigger };
            assert_eq!(win.find(target).focused(), Some(true));
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn empty_market_can_retry_the_catalog_and_fill_the_grid(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, page) = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(1080.), px(740.)),
            ))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let empty_list = |cx: &mut TestAppContext| {
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected the installed plugins")
        };
        client.test_answer(id, Reply::Tools((vec![], false, None)));
        cx.run_until_parked();
    };
    empty_list(cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("empty-market", cx);
    })
    .unwrap();
    empty_list(cx);
    let empty_cache = |cx: &mut TestAppContext| {
        let (id, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
            panic!("expected the cached catalog")
        };
        client.test_answer(id, Reply::OfficialStatus(OfficialStatus::default()));
        cx.run_until_parked();
    };
    empty_cache(cx);
    let (id, ToolRequest::CheckOfficial) = next_tool_request(&requests) else {
        panic!("opening the empty market should check the catalog")
    };
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.find("Checking...");
        assert_eq!(win.find("retry-market").disabled(), Some(true));
        assert!(requests.try_recv().is_err());
        win.click("close-store", cx);
        win.render_frame(cx);
        win.click("empty-market", cx);
    })
    .unwrap();
    empty_list(cx);
    empty_cache(cx);
    assert!(requests.try_recv().is_err(), "rejoin the outstanding check");
    client.test_reject(id, RequestError::Rejected("offline".into()));
    cx.run_until_parked();
    // Even a successful, empty catalog can be retried within five minutes.
    for (message, available) in [
        ("Could not check updates", vec![]),
        (
            "No plugins available",
            vec![
                (&plugin("patina.reminders", false).manifest).into(),
                (&plugin("patina.focus", false).manifest).into(),
            ],
        ),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find(message);
            assert!(requests.try_recv().is_err());
            win.click("retry-market", cx);
            win.render_frame(cx);
            win.find("Checking...");
            assert_eq!(win.find("retry-market").disabled(), Some(true));
        })
        .unwrap();
        let (id, ToolRequest::CheckOfficial) = next_tool_request(&requests) else {
            panic!("retry should only fetch the official catalog")
        };
        client.test_answer(
            id,
            Reply::OfficialStatus(OfficialStatus {
                last_checked_ms: Some(now_ms()),
                available,
                ..Default::default()
            }),
        );
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("retry-market").is_none());
        let grid = win.find("market-grid").bounds();
        let first = win.find("market-card-patina.reminders").bounds();
        let second = win.find("market-card-patina.focus").bounds();
        assert_eq!(first.top(), second.top());
        assert_eq!(first.left(), grid.left());
        assert_eq!(second.right(), grid.right());
        assert_eq!(second.left() - first.right(), px(quietpro::APP_CARD_GAP));
        assert!((first.size.width - second.size.width).abs() <= px(1.));
        win.click("market-card-patina.focus", cx);
        win.render_frame(cx);
        assert_eq!(
            win.find("market-metadata").value(),
            Some("Patina · v1.0.0 · Free")
        );
        win.press("escape", cx);
        win.render_frame(cx);
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(page.read(cx).empty_focus.is_focused(win));
        assert!(requests.try_recv().is_err());
    })
    .unwrap();
}

#[gpui_kit::test]
fn browsing_refreshes_cached_offers_without_blocking_navigation(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(id, cx);
        })
        .unwrap();
    };
    let mut installed = plugin("patina.focus", false);
    installed.disabled = true;
    let list = |cx: &mut TestAppContext| {
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected installed plugins")
        };
        client.test_answer(id, Reply::Tools((vec![installed.clone()], false, None)));
        cx.run_until_parked();
    };
    let check = || {
        let (id, ToolRequest::CheckOfficial) = next_tool_request(&requests) else {
            panic!("expected a catalog check")
        };
        assert!(requests.try_recv().is_err());
        id
    };
    list(cx);
    click(cx, "tool-manager");
    list(cx);
    let (id, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
        panic!("management should only read the cache")
    };
    client.test_answer(
        id,
        Reply::OfficialStatus(OfficialStatus {
            last_checked_ms: Some(now_ms() - 300_000),
            available: vec![(&plugin("patina.old", false).manifest).into()],
            ..Default::default()
        }),
    );
    cx.run_until_parked();
    assert!(requests.try_recv().is_err());
    click(cx, "browse-plugins");
    let first = check();
    click(cx, "market-card-patina.old");
    click(cx, "market-back");
    click(cx, "close-store");
    click(cx, "browse-plugins");
    assert!(requests.try_recv().is_err(), "reuse the pending check");
    client.test_reject(first, RequestError::Rejected("offline".into()));
    cx.run_until_parked();
    click(cx, "market-card-patina.old");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_ne!(win.find("offer-patina.old").disabled(), Some(true));
        assert!(win.try_find("Could not check updates").is_none());
    })
    .unwrap();
    assert!(requests.try_recv().is_err(), "no background retry loop");

    click(cx, "close-store");
    click(cx, "browse-plugins");
    let retry = check();
    click(cx, "market-card-patina.old");
    let mut update = installed.manifest.clone();
    update.version = "2.0.0".into();
    let fresh = OfficialStatus {
        last_checked_ms: Some(now_ms()),
        official_installed: vec![update.id.clone()],
        available: vec![
            (&update).into(),
            (&plugin("patina.new", false).manifest).into(),
        ],
        ..Default::default()
    };
    client.test_answer(retry, Reply::OfficialStatus(fresh.clone()));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.find("market-grid");
        win.find("market-card-patina.new");
        assert!(win.try_find("market-detail-patina.old").is_none());
        assert!(win.try_find("market-card-patina.old").is_none());
    })
    .unwrap();
    click(cx, "close-store");
    click(cx, "browse-plugins");
    click(cx, "close-store");
    assert!(
        requests.try_recv().is_err(),
        "a recent success skips the check"
    );
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.find("offer-patina.focus");
        win.click("check-official", cx);
    })
    .unwrap();
    client.test_answer(check(), Reply::OfficialStatus(fresh));
    cx.run_until_parked();
    assert!(requests.try_recv().is_err());
}

#[gpui_kit::test]
fn first_free_install_returns_to_the_new_panel_without_login(cx: &mut TestAppContext) {
    use gpui_kit::Focusable;
    use patina_desktop_protocol::tools::Control;

    cx.update(gpui_kit::init);
    for exit in ["close-store", "market-open"] {
        let (client, requests) = Client::test_connection();
        let (window, page) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|cx| Tools::new(client.clone(), None, cx))
            })
            .unwrap()
        });
        let click = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.click(id, cx);
            })
            .unwrap();
        };
        let reminder = plugin("patina.reminders", false);
        let focus = plugin("patina.focus", false);
        let list = |cx: &mut TestAppContext, entries| {
            let (id, ToolRequest::List) = next_tool_request(&requests) else {
                panic!("expected installed plugins")
            };
            client.test_answer(id, Reply::Tools((entries, false, None)));
            cx.run_until_parked();
        };
        let catalog = |cx: &mut TestAppContext, available| {
            let (id, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
                panic!("expected cached catalog")
            };
            client.test_answer(
                id,
                Reply::OfficialStatus(OfficialStatus {
                    last_checked_ms: Some(now_ms()),
                    available,
                    account: PluginAccount {
                        configured: true,
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            );
            cx.run_until_parked();
        };
        list(cx, vec![]);
        click(cx, "empty-market");
        list(cx, vec![]);
        catalog(
            cx,
            vec![(&reminder.manifest).into(), (&focus.manifest).into()],
        );
        click(cx, "market-card-patina.reminders");
        click(cx, "offer-patina.reminders");
        let (id, ToolRequest::InspectOfficial(name)) = next_tool_request(&requests) else {
            panic!("a free plugin needs a preview without signing in")
        };
        assert_eq!(name, reminder.manifest.id);
        client.test_answer(
            id,
            Reply::Preview(Preview {
                manifest: reminder.manifest.clone(),
                release_notes: Default::default(),
                digest: "verified".into(),
                replaces: None,
                publisher: "official".into(),
            }),
        );
        cx.run_until_parked();
        assert!(requests.try_recv().is_err());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            // A first install still discloses the publisher and install source.
            assert!(win.try_find("update-release-notes").is_none());
            assert_eq!(win.find("confirm-tool").label(), Some("Install"));
            assert!(
                win.find("tool-consent-body").bounds().size.height
                    > px(quietpro::SETTINGS_ROW_HEIGHT)
            );
            win.click("confirm-tool", cx);
        })
        .unwrap();
        let (id, ToolRequest::InstallOfficial(_)) = next_tool_request(&requests) else {
            panic!("expected the approved install")
        };
        client.test_answer(id, Reply::Installed(reminder.clone()));
        cx.run_until_parked();
        list(cx, vec![reminder.clone()]);
        catalog(cx, vec![(&focus.manifest).into()]);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find("market-detail-patina.reminders");
            win.find("market-open");
            assert_eq!(win.find("close-store").label(), Some("Close"));
            assert!(win.try_find("plugin-select").is_none());
        })
        .unwrap();
        click(cx, exit);
        let (
            request,
            ToolRequest::Panel {
                id, remember: true, ..
            },
        ) = next_tool_request(&requests)
        else {
            panic!("leaving the market should open the newly installed plugin")
        };
        assert_eq!(id, reminder.manifest.id);
        client.test_answer(
            request,
            Reply::Panel(vec![Control::Input {
                id: "name".into(),
                label: "Name".into(),
                value: String::new(),
            }]),
        );
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("plugin-store-dialog").is_none());
            assert!(win.try_find("empty-market").is_none());
            assert!(win.try_find("plugin-select").is_none());
            assert!(
                page.read(cx).inputs["name"]
                    .focus_handle(cx)
                    .is_focused(win)
            );
            assert!(requests.try_recv().is_err());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn installed_actions_restore_focus_and_check_access_before_launch(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, page) = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(480.), px(480.)),
            ))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let local = plugin("local", false);
    let paid = plugin("paid", true);
    let reply_list = || {
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected installed tools")
        };
        client.test_answer(
            id,
            Reply::Tools((vec![local.clone(), paid.clone()], false, None)),
        );
    };
    reply_list();
    cx.run_until_parked();
    let (id, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
        panic!("expected cached plugin access")
    };
    let signed_out = PluginAccount {
        configured: true,
        ..Default::default()
    };
    client.test_answer(id, Reply::PluginAccount(signed_out.clone()));
    cx.run_until_parked();
    let (id, ToolRequest::Panel { .. }) = next_tool_request(&requests) else {
        panic!("expected free local plugin")
    };
    client.test_answer(id, Reply::Panel(vec![]));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("tool-manager", cx);
    })
    .unwrap();
    reply_list();
    cx.run_until_parked();
    let (id, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
        panic!("expected cached offers")
    };
    let mut update = paid.manifest.clone();
    update.version = "2.0.0".into();
    client.test_answer(
        id,
        Reply::OfficialStatus(OfficialStatus {
            last_checked_ms: Some(now_ms()),
            available: vec![(&update).into(), (&plugin("new", true).manifest).into()],
            account: signed_out,
            ..Default::default()
        }),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("remove-local").is_none());
        assert!(win.try_find("offer-local").is_none());
        let update = win.find("offer-paid");
        let more = win.find("plugin-actions-paid");
        let toggle = win.find("enable-paid");
        assert_eq!(update.disabled(), Some(true));
        assert_eq!(toggle.disabled(), Some(true));
        assert!(update.bounds().right() < more.bounds().left());
        assert!(more.bounds().right() < toggle.bounds().left());
        win.click("plugin-actions-local", cx);
        win.render_frame(cx);
        let anchor = win.find("plugin-actions-local").bounds();
        let menu = win.find("plugin-menu").bounds();
        assert_eq!(menu.right(), anchor.right());
        assert!(menu.bottom() <= anchor.top() || menu.top() >= anchor.bottom());
        assert!(menu.top() >= px(8.) && menu.bottom() <= win.viewport_size().height - px(8.));
        for item in ["details-local", "directory-local", "remove-local"] {
            assert_eq!(win.find(item).bounds().size.height, px(28.));
        }
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(win.try_find("plugin-menu").is_none());
        assert_eq!(win.find("plugin-actions-local").focused(), Some(true));
        win.press("enter", cx);
        win.render_frame(cx);
        win.press("home", cx);
        win.press("enter", cx);
        win.render_frame(cx);
        win.find("market-detail-local");
        assert_eq!(
            win.find("market-metadata").value(),
            Some("Local plugin · v1.0.0")
        );
        win.find("market-open");
        assert!(win.try_find("market-grid").is_none());
        win.click("market-back", cx);
        win.render_frame(cx);
        assert_eq!(win.find("plugin-actions-local").focused(), Some(true));
        win.click("plugin-actions-local", cx);
        win.render_frame(cx);
        win.press("home", cx);
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    let (id, ToolRequest::RevealDirectory(plugin_id, generation)) = next_tool_request(&requests)
    else {
        panic!("expected a directory request for the selected installation")
    };
    assert_eq!(plugin_id, "local");
    assert_eq!(generation, "local-version");
    client.test_reject(id, RequestError::Rejected("missing directory".into()));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(page.read(cx).store.failure, Some("tools.revealFailed"));
        assert_eq!(win.find("plugin-actions-local").focused(), Some(true));
        win.click("plugin-actions-paid", cx);
        win.render_frame(cx);
        let anchor = win.find("plugin-actions-paid").bounds();
        let menu = win.find("plugin-menu").bounds();
        assert!(menu.bottom() <= anchor.top() || menu.top() >= anchor.bottom());
        assert!(menu.bottom() <= win.viewport_size().height - px(8.));
        win.click("details-paid", cx);
        win.render_frame(cx);
        win.find("market-detail-paid");
        win.find("market-login");
        win.find("remove-paid");
        assert!(win.try_find("market-open").is_none());
        assert!(win.try_find("market-toggle").is_none());
        assert!(win.try_find("offer-paid").is_none());
        win.press("escape", cx);
        win.render_frame(cx);
        assert_eq!(win.find("plugin-actions-paid").focused(), Some(true));
        win.click("browse-plugins", cx);
        win.render_frame(cx);
        win.click("market-card-new", cx);
        win.render_frame(cx);
        win.find("market-login");
        assert_eq!(win.find("market-metadata").value(), Some("Patina · v1.0.0"));
        assert!(win.try_find("offer-new").is_none());
        page.update(cx, |t, cx| {
            t.apply_account_status(PluginAccount::default(), cx);
            cx.notify();
        });
        win.render_frame(cx);
        assert!(win.try_find("market-login").is_none());
        assert!(win.try_find("offer-new").is_none());
        let mut account = PluginAccount {
            configured: true,
            email: Some("plugin@example.test".into()),
            owned_plugins: vec!["paid".into()],
            ..Default::default()
        };
        page.update(cx, |t, cx| {
            t.apply_account_status(account.clone(), cx);
            cx.notify();
        });
        win.render_frame(cx);
        win.find("market-manage");
        assert!(win.try_find("offer-new").is_none());
        account.owned_plugins.push("new".into());
        page.update(cx, |t, cx| {
            t.apply_account_status(account, cx);
            cx.notify();
        });
        win.render_frame(cx);
        assert!(win.try_find("market-login").is_none());
        assert!(win.try_find("market-manage").is_none());
        win.find("offer-new");
        assert!(requests.try_recv().is_err());
        win.click("offer-new", cx);
    })
    .unwrap();
    let (id, ToolRequest::InspectOfficial(plugin_id)) = next_tool_request(&requests) else {
        panic!("expected a purchase-specific preview")
    };
    assert_eq!(plugin_id, "new");
    client.test_answer(
        id,
        Reply::Preview(Preview {
            manifest: plugin("new", true).manifest,
            release_notes: Default::default(),
            digest: "verified".into(),
            replaces: None,
            publisher: "official".into(),
        }),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_ne!(win.find("confirm-tool").disabled(), Some(true));
        page.update(cx, |t, cx| {
            let mut refunded = t.account.status.clone();
            refunded.owned_plugins.retain(|id| id != "new");
            t.apply_account_status(refunded, cx);
            t.confirm(win, cx);
            assert!(t.pending.is_some());
            assert!(!t.manifest_locked(&paid.manifest));
        });
        win.render_frame(cx);
        assert_eq!(win.find("confirm-tool").disabled(), Some(true));
        assert!(requests.try_recv().is_err());
    })
    .unwrap();
}

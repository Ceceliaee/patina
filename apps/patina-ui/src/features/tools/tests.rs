use super::{Confirm, Tools};
use crate::client::Client;
use gpui_kit::{AppContext, TestAppContext, WindowOptions, test::TestWindowExt};
use patina_desktop_protocol::{
    FromWindow, Reply, WindowRequest,
    tools::{Control, Installed, Manifest, OfficialStatus, Preview, ToolRequest},
};
use std::sync::mpsc::Receiver;

pub(super) fn next_tool_request(requests: &Receiver<FromWindow>) -> (u64, ToolRequest) {
    requests
        .try_iter()
        .find_map(|message| {
            if let FromWindow::Request(id, query) = message
                && let WindowRequest::Tools(request) = *query
            {
                return Some((id, request));
            }
            None
        })
        .expect("expected tool request")
}

#[gpui_kit::test]
fn reminder_and_focus_row_tooltips_use_short_actions(cx: &mut TestAppContext) {
    use patina_desktop_protocol::tools::{
        Capability,
        layout::{Icon, Page, Row, Tab},
    };
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let tools = [
        ("reminders", Capability::Reminders),
        ("focus", Capability::Focus),
    ]
    .map(|(id, capability)| Installed {
        disabled: false,
        manifest: Manifest {
            id: id.into(),
            name: id.into(),
            version: "1".into(),
            api: 3,
            requires_service: false,
            entry: "panel".into(),
            capabilities: vec![capability],
            presentation: None,
        },
        generation: "test".into(),
    });
    let (list, _) = next_tool_request(&requests);
    client.test_answer(list, Reply::Tools((tools.to_vec(), false, None)));
    cx.run_until_parked();
    let tips = crate::test_support::observe_tooltips(cx);
    for (tool, modes) in tools.iter().zip([["timed", "usage"], ["pomodoro", "free"]]) {
        let (id, panel) = next_tool_request(&requests);
        assert!(
            matches!(panel, ToolRequest::Panel { id, remember: true, .. } if id == tool.manifest.id)
        );
        let mut controls = Vec::new();
        let tabs = modes.map(|mode| {
            let actions = [
                ("start", Icon::Play, "Start"),
                ("edit", Icon::Pencil, "Edit task"),
                ("delete", Icon::Trash, "Delete"),
            ];
            let action_id = |action: &str| format!("{mode}-{action}");
            controls.push(Control::ListRow {
                id: mode.into(),
                title: "Example task".into(),
                detail: String::new(),
                clock: None,
                actions: actions
                    .iter()
                    .map(|(id, _, name)| (action_id(id), (*name).into()))
                    .collect(),
            });
            Tab {
                id: mode.into(),
                label: mode.into(),
                empty: String::new(),
                layout: None,
                navigation: vec![],
                form: None,
                rows: vec![Row {
                    id: mode.into(),
                    detail_action: None,
                    icons: actions
                        .into_iter()
                        .map(|(id, icon, _)| (action_id(id), icon))
                        .collect(),
                }],
            }
        });
        controls.push(Control::Page(Box::new(Page {
            title: tool.manifest.name.clone(),
            icon: Icon::ToolCase,
            selected_tab: None,
            tabs: tabs.into(),
            dialog: None,
        })));
        client.test_answer(id, Reply::Panel(controls));
        cx.run_until_parked();
        for (index, mode) in modes.iter().enumerate() {
            cx.update_window(window, |_, win, cx| win.click(("segment", index), cx))
                .unwrap();
            for (action, expected) in [
                ("start", Some("Start")),
                ("edit", Some("Edit")),
                ("delete", None),
            ] {
                cx.update_window(window, |_, win, cx| {
                    win.hover(format!("{mode}-{action}"), cx)
                })
                .unwrap();
                crate::test_support::assert_tooltip(cx, &tips, expected);
            }
        }
        if tool.manifest.id == "reminders" {
            cx.update_window(window, |_, win, cx| {
                win.click("plugin-select", cx);
                win.render_frame(cx);
                win.click(("option", 1usize), cx);
            })
            .unwrap();
        }
    }
}

#[gpui_kit::test]
fn plugin_switcher_skips_disabled_plugins_and_retries_the_current_selection(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{
        Bounds, Context, Entity, Window, WindowBounds, div, point, prelude::*, px, size,
    };

    struct PageFrame(Entity<Tools>);
    impl Render for PageFrame {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().flex().flex_col().child(self.0.clone())
        }
    }

    cx.update(gpui_kit::init);
    for (width, height) in [(1080., 720.), (480., 900.)] {
        let (client, requests) = Client::test_connection();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(width), px(height)),
            ))),
            ..Default::default()
        };
        let (window, frame) = cx.update(|cx| {
            gpui_kit::open_window(options, cx, |_, cx| {
                let page = cx.new(|cx| Tools::new(client.clone(), None, cx));
                cx.new(|_| PageFrame(page))
            })
            .unwrap()
        });
        let page = cx.update(|cx| frame.read(cx).0.clone());
        let mut tools: Vec<_> = (0..3)
            .map(|i| Installed {
                disabled: i == 0,
                manifest: Manifest {
                    id: format!("test.plugin{i}"),
                    name: format!("Plugin {i}"),
                    version: "1".into(),
                    api: 1,
                    requires_service: false,
                    entry: "panel.wasm".into(),
                    capabilities: vec![],
                    presentation: None,
                },
                generation: "first".into(),
            })
            .collect();
        tools[0].manifest.name = "W".repeat(100);
        tools[2].manifest.name = if width == 480. {
            "W".repeat(80)
        } else {
            "Weekly overview".into()
        };
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected the installed plugins")
        };
        client.test_answer(id, Reply::Tools((vec![], false, None)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let area = win.find("tool-panel").bounds();
            let message = win.find("tool-empty").bounds();
            assert!(area.size.height > px(height / 2.));
            assert!(message.size.width < area.size.width);
            assert!((message.center().x - area.center().x).abs() <= px(1.));
            assert!((message.center().y - area.center().y).abs() <= px(1.));
            assert_eq!(
                win.find("empty-market").label(),
                Some("Browse plugin market")
            );
            assert_eq!(
                win.find("empty-plugin-icon").bounds().size,
                size(px(24.), px(24.))
            );
            assert_eq!(
                win.find("No plugins installed").label(),
                Some("No plugins installed")
            );
            assert!(win.try_find("plugin-select").is_none());
        })
        .unwrap();
        cx.update(|cx| page.update(cx, |t, cx| t.tools_changed(cx)));
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected refreshed installations")
        };
        client.test_answer(
            id,
            Reply::Tools((tools.clone(), false, Some("test.plugin0".into()))),
        );
        cx.run_until_parked();
        let (id, panel) = next_tool_request(&requests);
        assert!(
            matches!(panel, ToolRequest::Panel { id, remember: true, .. } if id == "test.plugin1")
        );
        client.test_answer(
            id,
            Reply::Panel(vec![
                Control::Input {
                    id: "draft".into(),
                    label: "Title".into(),
                    value: String::new(),
                },
                Control::Button {
                    id: "previous".into(),
                    label: "Previous action".into(),
                },
            ]),
        );
        cx.run_until_parked();
        let loading =
            gpui_kit::SharedString::from(patina_i18n::text(client.locale.get(), "common.loading"));
        let initial_selector = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let input = page.read(cx).inputs["draft"].clone();
                input.update(cx, |input, cx| input.set_value("unfinished", win, cx));
                assert!(requests.try_recv().is_err());
                let selector = win.find("plugin-select").bounds();
                let manager = win.find("tool-manager").bounds();
                let settings = win.find("tool-settings").bounds();
                assert_eq!(selector.size.height, px(32.));
                let longest = &tools[2].manifest.name;
                let mut run = win.text_style().to_run(longest.len());
                run.font.weight = gpui_kit::FontWeight::MEDIUM;
                let label_width = win
                    .text_system()
                    .shape_line(longest.clone().into(), px(14.), &[run], None)
                    .width;
                let natural_width = label_width + px(2. * 13. + 8. + 16.);
                if width == 480. {
                    assert!(selector.size.width < natural_width);
                    assert!(selector.left() > px(80.));
                } else {
                    assert!((selector.size.width - natural_width).abs() <= px(1.));
                }
                assert!(settings.right() <= px(width));
                assert_eq!(selector.top(), manager.top());
                assert_eq!(manager.top(), settings.top());
                assert_eq!(manager.left() - selector.right(), px(8.));
                assert_eq!(settings.left() - manager.right(), px(8.));
                win.click("plugin-select", cx);
                win.render_frame(cx);
                let menu = win.find("options").bounds();
                assert_eq!(menu.left(), selector.left());
                assert_eq!(menu.right(), selector.right());
                for index in 0..2usize {
                    let option = ("option", index);
                    let row = win.find(option).bounds();
                    let label = win.within(option).find("option-label").bounds();
                    assert_eq!(label.left() - row.left(), px(8.));
                    assert_eq!(
                        win.within(option).try_find("option-check").is_some(),
                        index == 0
                    );
                }
                assert!(win.try_find(("option", 2usize)).is_none());
                win.click(("option", 1usize), cx);
                selector
            })
            .unwrap();
        let (request, panel) = next_tool_request(&requests);
        assert!(
            matches!(panel, ToolRequest::Panel { id, generation, remember: true, .. }
            if id == "test.plugin2" && generation == "first")
        );
        let assert_previous_panel = |win: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
            win.render_frame(cx);
            let current = page.read(cx);
            assert_eq!(
                current.selected.as_ref().unwrap().manifest.id,
                "test.plugin1"
            );
            assert!(current.ready_to_present());
            assert_eq!(
                current.inputs["draft"].read(cx).value().as_str(),
                "unfinished"
            );
            win.find("plugin-action-previous");
            assert!(win.try_find(loading.clone()).is_none());
        };
        cx.update_window(window, |_, win, cx| {
            assert_previous_panel(win, cx);
            win.click("plugin-action-previous", cx);
            win.click("plugin-select", cx);
            assert!(win.try_find("options").is_none());
            assert!(requests.try_recv().is_err());
        })
        .unwrap();
        client.test_reject(request, patina_desktop_protocol::RequestError::Busy);
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            assert_previous_panel(win, cx);
            win.click("retry-tools", cx);
            assert_previous_panel(win, cx);
        })
        .unwrap();
        let (list, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("retry must recheck the current installation");
        };
        client.test_answer(
            list,
            Reply::Tools((tools.clone(), false, Some("test.plugin1".into()))),
        );
        cx.run_until_parked();
        let (request, panel) = next_tool_request(&requests);
        assert!(
            matches!(panel, ToolRequest::Panel { id, remember: true, .. } if id == "test.plugin2")
        );
        cx.update_window(window, |_, win, cx| assert_previous_panel(win, cx))
            .unwrap();
        client.test_answer(
            request,
            Reply::Panel(vec![Control::Button {
                id: "start".into(),
                label: "Start".into(),
            }]),
        );
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(
                page.read(cx).selected.as_ref().unwrap().manifest.id,
                "test.plugin2"
            );
            assert_eq!(win.find("plugin-select").bounds(), initial_selector);
            assert!(!page.read(cx).inputs.contains_key("draft"));
            assert!(win.try_find("plugin-action-previous").is_none());
            assert!(win.try_find(loading.clone()).is_none());
            assert!(win.try_find("plugin-action-start").is_some());
        })
        .unwrap();
        for tool in &mut tools {
            tool.disabled = true;
        }
        cx.update(|cx| page.update(cx, |t, cx| t.tools_changed(cx)));
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected refreshed installations")
        };
        client.test_answer(
            id,
            Reply::Tools((tools.clone(), false, Some("test.plugin2".into()))),
        );
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(requests.try_recv().is_err());
            assert!(page.read(cx).selected.is_none());
            assert!(win.try_find("plugin-select").is_none());
            assert!(win.try_find("plugin-action-start").is_none());
            win.find("No plugins enabled");
            assert_eq!(win.find("empty-market").label(), Some("Plugin management"));
            win.click("empty-market", cx);
        })
        .unwrap();
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected the disabled plugins")
        };
        client.test_answer(id, Reply::Tools((tools, false, None)));
        cx.run_until_parked();
        let (id, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
            panic!("expected cached plugin status")
        };
        client.test_answer(
            id,
            Reply::OfficialStatus(OfficialStatus {
                last_checked_ms: Some(1),
                ..Default::default()
            }),
        );
        cx.run_until_parked();
        // An empty checked catalog tells us only that no updates were found.
        // Exercise both window widths with the complete localized label.
        for (locale, message) in [
            (patina_i18n::Locale::RuRu, "Нет обновлений"),
            (patina_i18n::Locale::Es, "Sin actualizaciones"),
            (patina_i18n::Locale::ZhCn, "暂无更新"),
            (patina_i18n::Locale::EnUs, "No updates"),
        ] {
            client.locale.set(locale);
            cx.update(|cx| page.update(cx, |_, cx| cx.notify()));
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(win.find(message).label(), Some(message));
                let value = win.find(message).bounds();
                let check = win.find("check-official").bounds();
                let run = win.text_style().to_run(message.len());
                let natural = win
                    .text_system()
                    .shape_line(message.into(), px(14.), &[run], None)
                    .width;
                assert!(value.size.width + px(1.) >= natural || value.size.height > px(20.));
                assert!(value.right() <= check.left() || value.bottom() <= check.top());
                assert!(value.bottom() <= win.find("store-updates").bounds().bottom());
            })
            .unwrap();
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find("browse-plugins");
            assert_ne!(win.find("check-official").disabled(), Some(true));
            assert!(win.try_find("market-grid").is_none());
            win.press("escape", cx);
            win.render_frame(cx);
            assert!(page.read(cx).empty_focus.is_focused(win));
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn shortcut_prioritizes_the_requested_installation_without_enabling_it(cx: &mut TestAppContext) {
    use patina_activity_model::ToolTarget;
    use patina_desktop_protocol::tools::Capability;

    cx.update(gpui_kit::init);
    let generation = "ba8feafd-f2c8-4c54-baf1-94ea1a89cd07";
    let target = ToolTarget::Focus.for_installation(generation);
    for (disabled, installed) in [
        (false, generation),
        (true, generation),
        (false, "replacement"),
    ] {
        let (client, requests) = Client::test_connection();
        let (window, page) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|cx| Tools::new(client.clone(), Some(target), cx))
            })
            .unwrap()
        });
        let tools = [
            ("reminder", Capability::Reminders, "one"),
            ("focus", Capability::Focus, installed),
        ]
        .map(|(id, capability, generation)| Installed {
            disabled: id == "focus" && disabled,
            manifest: Manifest {
                id: id.into(),
                name: id.into(),
                version: "1".into(),
                api: 3,
                requires_service: false,
                entry: "panel".into(),
                capabilities: vec![capability],
                presentation: None,
            },
            generation: generation.into(),
        });
        let (list, _) = next_tool_request(&requests);
        client.test_answer(
            list,
            Reply::Tools((tools.into(), false, Some("reminder".into()))),
        );
        cx.run_until_parked();
        let available = !disabled && installed == generation;
        if !available {
            let (status, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
                panic!("a stale or disabled shortcut should open plugin management")
            };
            client.test_answer(status, Reply::OfficialStatus(OfficialStatus::default()));
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(page.read(cx).manager);
                assert!(requests.try_recv().is_err());
                win.press("escape", cx);
            })
            .unwrap();
        }
        let (request, ToolRequest::Panel { id, .. }) = next_tool_request(&requests) else {
            panic!("expected the available plugin panel")
        };
        assert_eq!(id, if available { "focus" } else { "reminder" });
        client.test_answer(request, Reply::Panel(vec![]));
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn store_preserves_tool_draft_and_restores_focus(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, page) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let tool = Installed {
        disabled: false,
        manifest: Manifest {
            presentation: None,
            id: "example".into(),
            name: "Example".into(),
            version: "1.0.0".into(),
            api: 1,
            requires_service: false,
            entry: "panel.wasm".into(),
            capabilities: vec![],
        },
        generation: "one".into(),
    };
    let answer_list = || {
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected tool list")
        };
        client.test_answer(id, Reply::Tools((vec![tool.clone()], false, None)));
    };
    let answer_cache = || {
        let (id, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
            panic!("opening the store should read the local catalog")
        };
        client.test_answer(id, Reply::OfficialStatus(OfficialStatus::default()));
    };
    answer_list();
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("plugin-select").is_none());
    })
    .unwrap();
    let (id, ToolRequest::Panel { .. }) = next_tool_request(&requests) else {
        panic!("expected tool panel")
    };
    cx.update(|cx| {
        page.update(cx, |page, cx| {
            for _ in 0..3 {
                page.background_refresh(cx);
            }
        })
    });
    assert!(requests.try_recv().is_err());
    client.test_answer(id, Reply::Panel(vec![]));
    cx.run_until_parked();
    let (
        refresh,
        ToolRequest::Panel {
            remember: false, ..
        },
    ) = next_tool_request(&requests)
    else {
        panic!("expected a single refresh for the current tool")
    };
    assert!(requests.try_recv().is_err());
    client.test_answer(
        refresh,
        Reply::Panel(vec![Control::Input {
            id: "draft".into(),
            label: "Draft".into(),
            value: String::new(),
        }]),
    );
    client.test_answer(id, Reply::Panel(vec![]));
    cx.run_until_parked();
    let assert_opening = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(page.read(cx).manager);
            assert!(
                win.try_find("plugin-store-dialog").is_none(),
                "do not center a partial dialog"
            );
            win.find("tool-panel");
        })
        .unwrap();
    };
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let input = page.read(cx).inputs["draft"].clone();
        input.update(cx, |input, cx| input.set_value("unfinished", win, cx));
        assert!(!page.read(cx).can_background_install());
        win.click("tool-manager", cx);
    })
    .unwrap();
    assert_opening(cx);
    answer_list();
    cx.run_until_parked();
    assert_opening(cx);
    answer_cache();
    cx.run_until_parked();
    let initial_bounds = cx
        .update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("store-row-patina.focus").is_none());
            assert!(win.try_find("store-row-patina.reminders").is_none());
            assert!(win.try_find("install-tool").is_none());
            let general = win.find("General").bounds();
            let updates = win.find("store-updates").bounds();
            assert!(win.try_find("automatic-plugin-updates").is_none());
            let installed = win.find("Installed").bounds();
            let row = win.find("store-row-example").bounds();
            assert_eq!(general.left(), installed.left());
            assert_eq!(
                updates.top() - general.bottom(),
                gpui_kit::px(quietpro::SUBHEADING_GAP)
            );
            assert_eq!(
                updates.size.height,
                gpui_kit::px(2. * quietpro::SETTINGS_ROW_HEIGHT)
            );
            assert_eq!(
                installed.top() - updates.bottom(),
                gpui_kit::px(quietpro::SECTION_GROUP_GAP)
            );
            assert_eq!(
                row.top() - installed.bottom(),
                gpui_kit::px(quietpro::SUBHEADING_GAP)
            );
            for id in ["browse-plugins", "check-official", "plugin-actions-example"] {
                let control = win.find(id).bounds();
                assert_eq!(control.size.height, quietpro::ControlSize::Medium.height());
            }
            let bounds = win.find("plugin-store-dialog").bounds();
            win.click("plugin-actions-example", cx);
            win.render_frame(cx);
            win.click("remove-example", cx);
            win.render_frame(cx);
            assert_eq!(win.find("plugin-store-dialog").bounds(), bounds);
            bounds
        })
        .unwrap();
    let (id, ToolRequest::Stopping(..)) = next_tool_request(&requests) else {
        panic!("expected uninstall preview before reloading the panel")
    };
    client.test_answer(id, Reply::Stopping(vec![]));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let Some(Confirm::Remove(_, _, opener)) = page.read(cx).pending.clone() else {
            panic!("expected uninstall confirmation")
        };
        assert_eq!(win.find("plugin-store-dialog").bounds(), initial_bounds);
        assert!(page.read(cx).cancel_focus.is_focused(win));
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(page.read(cx).pending.is_none());
        assert!(page.read(cx).manager && opener.is_focused(win));
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(!page.read(cx).manager);
        assert!(page.read(cx).manager_focus.is_focused(win));
        assert_eq!(
            page.read(cx).inputs["draft"].read(cx).value().as_str(),
            "unfinished"
        );
        win.click("tool-manager", cx);
    })
    .unwrap();
    let (id, ToolRequest::List) = next_tool_request(&requests) else {
        panic!("expected current installations when reopening the store")
    };
    assert_opening(cx);
    client.test_answer(id, Reply::Tools((vec![], false, None)));
    cx.run_until_parked();
    assert_opening(cx);
    answer_cache();
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(page.read(cx).manager, "market is open");
        assert!(page.read(cx).tools.is_empty(), "the registry is empty");
        assert!(!page.read(cx).busy, "the market finished loading");
        assert!(win.try_find("install-tool").is_none());
        assert_eq!(
            win.find("No plugins to check").label(),
            Some("No plugins to check")
        );
        assert_eq!(win.find("check-official").disabled(), Some(true));
        assert!(win.try_find("automatic-plugin-updates").is_none());
        win.find("close-store");
        for id in [
            "store-row-example",
            "store-row-patina.focus",
            "store-row-patina.reminders",
        ] {
            assert!(win.try_find(id).is_none());
        }
        win.press("escape", cx);
        win.render_frame(cx);
        for id in ["tool-manager", "tool-settings"] {
            let button = win.find(id).bounds();
            let glyph = win.within(id).find("glyph").bounds();
            assert_eq!(
                button.size,
                gpui_kit::size(gpui_kit::px(32.), gpui_kit::px(32.))
            );
            assert_eq!(
                glyph.size,
                gpui_kit::size(gpui_kit::px(16.), gpui_kit::px(16.))
            );
        }
        assert!(win.try_find("empty-market").is_some());
        win.click("empty-market", cx);
    })
    .unwrap();
    let (id, ToolRequest::List) = next_tool_request(&requests) else {
        panic!("expected the empty page to refresh the registry")
    };
    client.test_answer(id, Reply::Tools((vec![], false, None)));
    cx.run_until_parked();
    let (id, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
        panic!("expected the local offers")
    };
    client.test_answer(
        id,
        Reply::OfficialStatus(OfficialStatus {
            available: vec![(&tool.manifest).into()],
            ..Default::default()
        }),
    );
    cx.run_until_parked();
    let (check, ToolRequest::CheckOfficial) = next_tool_request(&requests) else {
        panic!("the empty page should refresh the market after loading local offers")
    };
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.find("market-grid");
        assert_eq!(win.find("close-store").label(), Some("Close"));
        assert_market_card_layout(win, "market-card-example");
        win.click("market-card-example", cx);
        win.render_frame(cx);
        assert_eq!(win.find("offer-example").disabled(), Some(true));
        assert!(win.try_find("market-toggle").is_none());
        assert!(win.try_find("remove-example").is_none());
        win.press("escape", cx);
        win.render_frame(cx);
        win.find("market-grid");
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(win.try_find("plugin-store-dialog").is_none());
        assert!(page.read(cx).empty_focus.is_focused(win));
        assert!(
            requests.try_recv().is_err(),
            "browsing never downloads a package"
        );
    })
    .unwrap();
    client.test_answer(check, Reply::OfficialStatus(OfficialStatus::default()));
    cx.run_until_parked();
    cx.update(|cx| assert!(!page.read(cx).manager));
    cx.update(|cx| page.update(cx, |t, cx| t.tools_changed(cx)));
    answer_list();
    cx.run_until_parked();
    assert!(matches!(next_tool_request(&requests).1,
        ToolRequest::Panel { id, generation, remember: true, .. }
            if id == "example" && generation == "one"));
}

fn assert_market_card_layout(win: &mut gpui_kit::Window, card_id: &'static str) {
    use gpui_kit::px;
    let card = win.find(card_id).bounds();
    let title = win.within(card_id).find("market-title").bounds();
    let summary = win.within(card_id).find("market-summary").bounds();
    assert_eq!(title.left() - card.left(), px(quietpro::CONTENT_INSET + 1.));
    assert_eq!(title.top() - card.top(), px(quietpro::CONTENT_INSET + 1.));
    assert_eq!(title.size.height, px(20.));
    assert_eq!(summary.top() - title.bottom(), px(quietpro::SUBHEADING_GAP));
}

#[gpui_kit::test]
fn official_offers_require_a_current_preview_and_confirmation(cx: &mut TestAppContext) {
    use gpui_kit::{ScrollDelta, point, px, size};
    use patina_desktop_protocol::tools::Capability;

    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, page) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.click(id, cx);
        })
        .unwrap();
    };
    let manifest = Manifest {
        presentation: None,
        id: "patina.focus".into(),
        name: "Focus".into(),
        version: "0.5.1".into(),
        api: 7,
        requires_service: false,
        entry: "panel".into(),
        capabilities: vec![Capability::Panel, Capability::Timer, Capability::Focus],
    };
    let installed = Installed {
        disabled: false,
        manifest: Manifest {
            version: "0.5.0".into(),
            // Reordering the same permissions should not prompt for new access.
            capabilities: vec![Capability::Panel, Capability::Focus, Capability::Timer],
            ..manifest.clone()
        },
        generation: "first".into(),
    };
    let answer_list = |cx: &mut TestAppContext| {
        let (id, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected installed plugins")
        };
        client.test_answer(id, Reply::Tools((vec![installed.clone()], false, None)));
        cx.run_until_parked();
    };
    let open = |cx: &mut TestAppContext| {
        click(cx, "tool-manager");
        answer_list(cx);
        let (id, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
            panic!("opening must only request the local catalog")
        };
        client.test_answer(id, Reply::OfficialStatus(OfficialStatus::default()));
        cx.run_until_parked();
        assert!(requests.try_recv().is_err());
    };
    answer_list(cx);
    let (panel, ToolRequest::Panel { .. }) = next_tool_request(&requests) else {
        panic!("expected the first enabled plugin to open")
    };
    client.test_answer(panel, Reply::Panel(vec![]));
    cx.run_until_parked();
    open(cx);
    click(cx, "check-official");
    let (old, ToolRequest::CheckOfficial) = next_tool_request(&requests) else {
        panic!("expected manual check")
    };
    click(cx, "close-store");
    open(cx);
    let offers = OfficialStatus {
        last_checked_ms: Some(patina_desktop_protocol::tools::now_ms()),
        official_installed: vec![manifest.id.clone()],
        available: vec![(&manifest).into()],
        ..Default::default()
    };
    client.test_answer(old, Reply::OfficialStatus(offers.clone()));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("offer-patina.focus").is_none());
        assert!(win.try_find("login-account").is_none());
    })
    .unwrap();
    click(cx, "browse-plugins");
    let (cached, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
        panic!("a check from the previous dialog finished after the local read")
    };
    client.test_answer(cached, Reply::OfficialStatus(offers.clone()));
    cx.run_until_parked();
    assert!(
        requests.try_recv().is_err(),
        "the host already refreshed the cache"
    );
    click(cx, "close-store");
    click(cx, "check-official");
    let (check, ToolRequest::CheckOfficial) = next_tool_request(&requests) else {
        panic!("expected another manual check")
    };
    client.test_answer(check, Reply::OfficialStatus(offers.clone()));
    cx.run_until_parked();
    click(cx, "browse-plugins");
    assert!(requests.try_recv().is_err(), "the manual check is recent");
    let bounds = cx
        .update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let grid = win.find("market-grid").bounds();
            let close = win.find("close-store").bounds();
            assert_eq!(
                win.find("close-store").label(),
                Some("Back to plugin management")
            );
            assert_eq!(
                grid.top() - close.bottom(),
                gpui_kit::px(quietpro::CARD_TITLE_GAP)
            );
            assert_market_card_layout(win, "market-card-patina.focus");
            assert!(win.try_find("offer-patina.focus").is_none());
            win.find("plugin-store-dialog").bounds()
        })
        .unwrap();
    click(cx, "market-card-patina.focus");
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("plugin-store-dialog").bounds(), bounds);
        win.find("market-detail-patina.focus");
        assert_eq!(
            win.find("market-metadata").value(),
            Some("Patina · v0.5.0 · Free → v0.5.1")
        );
        for action in [
            "market-back",
            "market-open",
            "offer-patina.focus",
            "market-toggle",
            "remove-patina.focus",
        ] {
            assert_eq!(
                win.find(action).bounds().size.height,
                quietpro::ControlSize::Medium.height()
            );
        }
    })
    .unwrap();
    click(cx, "remove-patina.focus");
    let (stopping, ToolRequest::Stopping(..)) = next_tool_request(&requests) else {
        panic!("expected a removal preview")
    };
    client.test_answer(stopping, Reply::Stopping(vec![]));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.find("tool-consent");
        win.find("market-detail-patina.focus");
        assert_eq!(win.find("plugin-store-dialog").bounds(), bounds);
        win.click("cancel-tool", cx);
        win.render_frame(cx);
        assert!(win.try_find("tool-consent").is_none());
        win.find("market-detail-patina.focus");
    })
    .unwrap();
    for enabled in [false, true] {
        click(cx, "market-toggle");
        let (
            request,
            ToolRequest::SetEnabled {
                id,
                generation,
                enabled: value,
            },
        ) = next_tool_request(&requests)
        else {
            panic!("expected the host to toggle this installation")
        };
        assert_eq!(id, manifest.id);
        assert_eq!(generation, "first");
        assert_eq!(enabled, value);
        client.test_answer(request, Reply::Done);
        cx.run_until_parked();
        let (list, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected updated installation state")
        };
        let plugin = Installed {
            disabled: !enabled,
            ..installed.clone()
        };
        client.test_answer(list, Reply::Tools((vec![plugin], false, None)));
        cx.run_until_parked();
        let (status, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
            panic!("expected local catalog after toggle")
        };
        client.test_answer(status, Reply::OfficialStatus(offers.clone()));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.try_find("market-open").is_some(), enabled);
            assert_eq!(win.find("plugin-store-dialog").bounds(), bounds);
        })
        .unwrap();
    }
    click(cx, "market-back");
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.find("market-grid");
        assert_eq!(win.find("plugin-store-dialog").bounds(), bounds);
    })
    .unwrap();
    click(cx, "close-store");
    click(cx, "offer-patina.focus");
    let (inspect, ToolRequest::InspectOfficial(_)) = next_tool_request(&requests) else {
        panic!("expected an online preview")
    };
    client.test_reject(
        inspect,
        patina_desktop_protocol::RequestError::Conflict("withdrawn".into()),
    );
    cx.run_until_parked();
    let (refresh, ToolRequest::OfficialStatus) = next_tool_request(&requests) else {
        panic!("withdrawal should reload the local catalog")
    };
    client.test_answer(refresh, Reply::OfficialStatus(OfficialStatus::default()));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("offer-patina.focus").is_none());
        assert!(page.read(cx).pending.is_none());
    })
    .unwrap();
    assert!(requests.try_recv().is_err());
    click(cx, "check-official");
    let (check, ToolRequest::CheckOfficial) = next_tool_request(&requests) else {
        panic!("expected manual retry")
    };
    client.test_answer(check, Reply::OfficialStatus(offers));
    cx.run_until_parked();
    assert!(requests.try_recv().is_err());
    let preview = Preview {
        manifest: manifest.clone(),
        release_notes: Default::default(),
        digest: "verified".into(),
        replaces: Some(installed.generation.clone()),
        publisher: "official".into(),
    };
    let inspect = |cx: &mut TestAppContext, candidate: Preview| {
        click(cx, "offer-patina.focus");
        let (read, ToolRequest::InspectOfficial(id)) = next_tool_request(&requests) else {
            panic!("expected preview before install")
        };
        assert_eq!(id, manifest.id);
        client.test_answer(read, Reply::Preview(candidate));
        cx.run_until_parked();
        assert!(requests.try_recv().is_err());
    };
    inspect(
        cx,
        Preview {
            replaces: Some("stale".into()),
            ..preview.clone()
        },
    );
    cx.update(|cx| assert!(page.read(cx).pending.is_none()));

    // The number of permissions can stay the same while the requested access changes.
    let mut changed = preview.clone();
    changed.digest = "different".into();
    let notes = "Release note from the package.\n".repeat(120);
    changed.release_notes.insert("en-US".into(), notes.clone());
    changed.manifest.capabilities =
        vec![Capability::Panel, Capability::Timer, Capability::Reminders];
    inspect(cx, changed);
    cx.simulate_window_resize(handle, size(px(800.), px(520.)));
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find("tool-access-added").label(),
            Some("New permissions")
        );
        assert_eq!(
            win.find("tool-access-removed").label(),
            Some("Permissions no longer needed")
        );
        assert!(win.try_find("tool-service-change").is_none());
        let viewport = win.find("update-release-notes").bounds();
        let version = win.find("tool-update-version").bounds();
        let footer = win.find("confirm-tool").bounds();
        let text = win
            .within("update-release-notes")
            .find(notes.trim().to_string())
            .bounds();
        assert!(text.bottom() > viewport.bottom());
        assert!(viewport.top() >= win.find("tool-access-removed").bounds().bottom());
        assert!(viewport.bottom() <= footer.top() && footer.bottom() <= win.viewport_size().height);
        win.scroll(
            "update-release-notes",
            ScrollDelta::Pixels(point(px(0.), px(-10000.))),
            cx,
        );
        let end = win
            .within("update-release-notes")
            .find(notes.trim().to_string())
            .bounds();
        assert!((end.bottom() - viewport.bottom()).abs() <= px(1.));
        assert_eq!(win.find("tool-update-version").bounds(), version);
        assert_eq!(win.find("confirm-tool").bounds(), footer);
        win.click("cancel-tool", cx);
    })
    .unwrap();

    inspect(cx, preview.clone());
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find("tool-consent").bounds().size.width,
            gpui_kit::px(500.)
        );
        assert_eq!(
            win.find("tool-update-title").label(),
            Some("New version available")
        );
        assert_eq!(win.find("tool-update-name").value(), Some("Focus"));
        assert_eq!(
            win.find("tool-update-version").value(),
            Some("v0.5.0 → v0.5.1")
        );
        win.within("update-release-notes").find(patina_i18n::text(
            client.locale.get(),
            "tools.focusReleaseNotes051",
        ));
        assert_eq!(win.find("cancel-tool").label(), Some("Later"));
        assert_eq!(win.find("confirm-tool").label(), Some("Update now"));
        assert!(win.try_find("release-link").is_none());
        assert!(win.try_find("close-consent").is_none());
        assert!(win.try_find("tool-access-added").is_none());
        assert!(win.try_find("tool-access-removed").is_none());
        assert!(win.try_find("tool-service-change").is_none());
        win.click("cancel-tool", cx);
    })
    .unwrap();
    assert!(requests.try_recv().is_err());
    // An update can drop a purchase requirement without changing any capabilities.
    cx.update(|cx| page.update(cx, |t, _| t.tools[0].manifest.requires_service = true));
    inspect(cx, preview.clone());
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find("tool-service-change").value(),
            Some("After the update, this plugin will no longer require a purchase.")
        );
        win.click("confirm-tool", cx);
    })
    .unwrap();
    let (_, ToolRequest::InstallOfficial(proof)) = next_tool_request(&requests) else {
        panic!("expected official install with the approved preview")
    };
    assert_eq!(proof.manifest, preview.manifest);
    assert_eq!(proof.release_notes, preview.release_notes);
    assert_eq!(proof.publisher, preview.publisher);
    assert_eq!(proof.digest, preview.digest);
    assert_eq!(proof.replaces, preview.replaces);
}

#[gpui_kit::test]
fn settings_registers_in_browser_then_manages_and_signs_out_locally(cx: &mut TestAppContext) {
    use patina_desktop_protocol::tools::PluginAccount;
    use std::time::Duration;
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, _) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.click(id, cx);
        })
        .unwrap();
    };
    let advance = |cx: &mut TestAppContext, seconds| {
        cx.update_window(handle, |_, win, cx| win.render_frame(cx))
            .unwrap();
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(seconds));
        cx.run_until_parked();
    };
    let answer_list = |cx: &mut TestAppContext| {
        let (list, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected installed plugins")
        };
        client.test_answer(list, Reply::Tools((vec![], false, None)));
        cx.run_until_parked();
    };
    let open = |cx: &mut TestAppContext, account| {
        click(cx, "tool-settings");
        let (read, ToolRequest::Preferences) = next_tool_request(&requests) else {
            panic!("expected notification settings")
        };
        let (local, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
            panic!("opening settings must only read cached account details")
        };
        client.test_answer(local, Reply::PluginAccount(account));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("tool-settings-dialog").is_none());
        })
        .unwrap();
        client.test_answer(read, Reply::NoticePreferences(Default::default()));
        cx.run_until_parked();
    };
    let signed_out = PluginAccount {
        configured: true,
        ..Default::default()
    };
    answer_list(cx);
    open(cx, PluginAccount::default());
    let disabled_bounds = cx
        .update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let buttons = ["login-account", "register-account"];
            for key in ["shift-tab", "tab"] {
                win.press(key, cx);
                for id in buttons {
                    assert_ne!(win.find(id).focused(), Some(true));
                }
            }
            for id in buttons {
                assert_eq!(win.find(id).disabled(), Some(true));
                win.click(id, cx);
                win.render_frame(cx);
                assert!(win.try_find("account-dialog").is_none());
            }
            win.find("plugin-account").bounds()
        })
        .unwrap();
    cx.run_until_parked();
    assert!(requests.try_recv().is_err());
    click(cx, "close-tool-settings");
    open(cx, signed_out.clone());
    let bounds = cx
        .update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let account = win.find("plugin-account").bounds();
            assert_eq!(account, disabled_bounds);
            for id in ["login-account", "register-account"] {
                assert_ne!(win.find(id).disabled(), Some(true));
            }
            assert_eq!(
                account.size.height,
                gpui_kit::px(quietpro::SETTINGS_ROW_HEIGHT)
            );
            assert!(account.bottom() < win.find("notification-sound").bounds().top());
            win.find("tool-settings-dialog").bounds()
        })
        .unwrap();
    advance(cx, 30);
    assert!(requests.try_recv().is_err());
    click(cx, "login-account");
    click(cx, "cancel-login");
    assert!(requests.try_recv().is_err());
    click(cx, "register-account");
    let (register, ToolRequest::RegisterAccount) = next_tool_request(&requests) else {
        panic!("expected browser registration")
    };
    let pending = PluginAccount {
        pending: true,
        ..signed_out.clone()
    };
    client.test_answer(register, Reply::PluginAccount(pending.clone()));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.find("account-pending");
        assert!(win.try_find("account-dialog").is_none());
        assert!(win.try_find("plugin-account-code").is_none());
    })
    .unwrap();
    click(cx, "close-tool-settings");
    advance(cx, 30);
    assert!(requests.try_recv().is_err(), "pause outside the dialog");
    open(cx, pending.clone());
    advance(cx, 1);
    let (poll, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
        panic!("expected a local registration status check")
    };
    advance(cx, 30);
    assert!(requests.try_recv().is_err(), "one poll at a time");
    client.test_answer(
        poll,
        Reply::PluginAccount(PluginAccount {
            registration_failed: true,
            ..signed_out.clone()
        }),
    );
    cx.run_until_parked();
    advance(cx, 30);
    assert!(
        requests.try_recv().is_err(),
        "do not poll an expired registration"
    );
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.find("account-error");
        assert!(win.try_find("plugin-account-code").is_none());
    })
    .unwrap();
    click(cx, "register-account");
    let (again, ToolRequest::RegisterAccount) = next_tool_request(&requests) else {
        panic!("a new attempt must launch a fresh registration")
    };
    client.test_answer(again, Reply::PluginAccount(pending.clone()));
    cx.run_until_parked();
    click(cx, "cancel-registration");
    let (cancel, ToolRequest::CancelRegistration) = next_tool_request(&requests) else {
        panic!("cancelling registration must not log out a linked account")
    };
    client.test_answer(cancel, Reply::PluginAccount(signed_out.clone()));
    cx.run_until_parked();
    advance(cx, 10);
    assert!(requests.try_recv().is_err());
    click(cx, "login-account");
    click(cx, "register-from-login");
    let (register, ToolRequest::RegisterAccount) = next_tool_request(&requests) else {
        panic!("registration must also work from the login form")
    };
    client.test_answer(register, Reply::PluginAccount(pending));
    cx.run_until_parked();
    advance(cx, 1);
    let (refresh, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
        panic!("expected automatic status check")
    };
    client.test_reject(refresh, patina_desktop_protocol::RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.find("account-error");
    })
    .unwrap();
    advance(cx, 4);
    assert!(requests.try_recv().is_err(), "back off after failure");
    advance(cx, 1);
    let (retry, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
        panic!("expected automatic retry")
    };
    let active = PluginAccount {
        email: Some("test@example.com".into()),
        owned_plugins: vec!["paid".into()],
        ..signed_out.clone()
    };
    client.test_answer(retry, Reply::PluginAccount(active.clone()));
    cx.run_until_parked();
    advance(cx, 30);
    assert!(requests.try_recv().is_err(), "stop after authorization");
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("tool-settings-dialog").bounds(), bounds);
        win.find("account-status");
        assert!(win.try_find("account-service").is_none());
        assert!(win.try_find("account-dialog").is_none());
    })
    .unwrap();
    click(cx, "manage-account");
    let (manage, ToolRequest::OpenAccount) = next_tool_request(&requests) else {
        panic!("expected browser account management")
    };
    client.test_answer(manage, Reply::PluginAccount(active.clone()));
    cx.run_until_parked();
    click(cx, "close-tool-settings");
    open(cx, active.clone());
    let (refresh, ToolRequest::RefreshAccount) = next_tool_request(&requests) else {
        panic!("refresh linked session without blocking settings")
    };
    client.test_answer(refresh, Reply::PluginAccount(active));
    cx.run_until_parked();
    click(cx, "logout-account");
    let (logout, ToolRequest::LogoutAccount) = next_tool_request(&requests) else {
        panic!("expected unlink")
    };
    client.test_answer(logout, Reply::PluginAccount(signed_out));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("tool-settings-dialog").bounds(), bounds);
        win.find("login-account");
        assert!(win.try_find("manage-account").is_none());
        assert!(win.try_find("account-error").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn signing_out_locks_the_current_panel_and_signing_in_restores_it(cx: &mut TestAppContext) {
    use patina_desktop_protocol::tools::PluginAccount;
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, page) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let installed = |id: &str, requires_service| Installed {
        manifest: Manifest {
            id: id.into(),
            name: id.into(),
            version: "1".into(),
            api: 1,
            entry: "panel".into(),
            capabilities: vec![],
            requires_service,
            presentation: None,
        },
        generation: "first".into(),
        disabled: false,
    };
    let signed_out = PluginAccount {
        configured: true,
        ..Default::default()
    };
    let active = PluginAccount {
        email: Some("test@example.org".into()),
        owned_plugins: vec!["paid".into()],
        ..signed_out.clone()
    };
    let reply_list = |cx: &mut TestAppContext, status| {
        let (query, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected list")
        };
        client.test_answer(
            query,
            Reply::Tools((
                vec![
                    installed("free", false),
                    installed("paid", true),
                    installed("another", true),
                ],
                false,
                Some("paid".into()),
            )),
        );
        cx.run_until_parked();
        let (query, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
            panic!("expected cached status")
        };
        client.test_answer(query, Reply::PluginAccount(status));
        cx.run_until_parked();
    };
    let reply_panel = |cx: &mut TestAppContext, expected| {
        let (query, ToolRequest::Panel { id, .. }) = next_tool_request(&requests) else {
            panic!("expected panel")
        };
        assert_eq!(id, expected);
        client.test_answer(query, Reply::Panel(vec![Control::Text("content".into())]));
        cx.run_until_parked();
    };
    reply_list(cx, active.clone());
    reply_panel(cx, "paid");
    cx.update(|cx| {
        page.update(cx, |t, cx| {
            assert!(t.controls.is_some());
            assert!(!t.manifest_locked(&t.tools[0].manifest));
            assert!(t.manifest_locked(&t.tools[2].manifest));
            t.apply_account_status(signed_out.clone(), cx);
            t.account_changed(cx);
            assert!(t.controls.is_none());
        })
    });
    reply_list(cx, signed_out.clone());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.find("plugin-locked");
        win.find("plugin-login");
        win.find("plugin-select");
        assert_eq!(page.read(cx).selected.as_ref().unwrap().manifest.id, "paid");
        assert!(!page.read(cx).tools[1].disabled);
        assert!(requests.try_recv().is_err());
        page.update(cx, |t, cx| t.open_plugin(t.tools[0].clone(), cx));
    })
    .unwrap();
    reply_panel(cx, "free");
    cx.update(|cx| {
        page.update(cx, |t, cx| {
            t.open_plugin(t.tools[1].clone(), cx);
            assert!(t.locked_selection() && t.controls.is_none());
            assert!(requests.try_recv().is_err());
            t.apply_account_status(active.clone(), cx);
            t.account_changed(cx);
        })
    });
    reply_list(cx, active.clone());
    reply_panel(cx, "paid");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("plugin-locked").is_none());
        assert!(page.read(cx).controls.is_some());
        let refunded = PluginAccount {
            owned_plugins: vec!["another".into()],
            ..active.clone()
        };
        page.update(cx, |t, cx| {
            t.apply_account_status(refunded, cx);
            assert!(t.locked_selection() && t.controls.is_none());
            t.refresh_panel(false, cx);
            assert!(requests.try_recv().is_err());
            assert!(!t.manifest_locked(&t.tools[0].manifest));
            t.open_plugin(t.tools[2].clone(), cx);
        });
    })
    .unwrap();
    reply_panel(cx, "another");
}

#[gpui_kit::test]
fn opening_the_plugin_page_only_reads_local_installations(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let page = cx.update(|cx| cx.new(|cx| Tools::new(client.clone(), None, cx)));
    let FromWindow::Request(id, query) = requests.try_recv().unwrap() else {
        panic!("expected a local list request")
    };
    assert!(matches!(*query, WindowRequest::Tools(ToolRequest::List)));
    client.test_answer(id, Reply::Tools((vec![], false, None)));
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(60));
    cx.run_until_parked();
    assert!(requests.try_recv().is_err());
    cx.update(|_| drop(page));
    cx.run_until_parked();
    assert!(requests.try_recv().is_err());
}

#[gpui_kit::test]
fn background_plugin_replacement_refreshes_the_selected_generation(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (_, page) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    for generation in ["one", "two"] {
        if generation == "two" {
            cx.update(|cx| page.update(cx, |t, cx| t.tools_changed(cx)));
        }
        let (list, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected a new registry snapshot")
        };
        let tool = Installed {
            disabled: false,
            manifest: Manifest {
                id: "p".into(),
                name: "P".into(),
                version: "1".into(),
                api: 1,
                requires_service: false,
                entry: "panel".into(),
                capabilities: vec![],
                presentation: None,
            },
            generation: generation.into(),
        };
        client.test_answer(list, Reply::Tools((vec![tool], false, Some("p".into()))));
        cx.run_until_parked();
        let (
            read,
            ToolRequest::Panel {
                generation: active,
                remember: false,
                ..
            },
        ) = next_tool_request(&requests)
        else {
            panic!("expected a panel refresh with the current installation")
        };
        assert_eq!(active, generation);
        client.test_answer(read, Reply::Panel(vec![]));
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn custom_page_submits_only_its_declared_fields(cx: &mut TestAppContext) {
    use patina_desktop_protocol::tools::layout::{
        Container, Editor, Field, Flow, Form, Icon, Justify, Node, Page, Tab,
    };
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| Tools::new(client.clone(), None, cx))
        })
        .unwrap()
    });
    let tool = Installed {
        disabled: false,
        manifest: Manifest {
            id: "example.notes".into(),
            name: "Notebook".into(),
            version: "1".into(),
            api: 3,
            requires_service: false,
            entry: "panel".into(),
            capabilities: vec![],
            presentation: None,
        },
        generation: "test-installation".into(),
    };
    let (id, ToolRequest::List) = next_tool_request(&requests) else {
        panic!("expected list")
    };
    client.test_answer(id, Reply::Tools((vec![tool], false, None)));
    cx.run_until_parked();
    let (id, ToolRequest::Panel { .. }) = next_tool_request(&requests) else {
        panic!("expected panel")
    };
    let tab = |key: &str| Tab {
        layout: (key == "drafts").then(|| {
            Container::new(
                Flow::Column,
                13,
                [
                    Node::Tabs,
                    Container::new(
                        Flow::Row,
                        19,
                        [Node::Action("first".into()), Node::Action("second".into())],
                    )
                    .justified(Justify::End)
                    .into(),
                    Node::Submit,
                    Node::Field(format!("{key}-text")),
                ],
            )
        }),
        id: key.into(),
        label: key.into(),
        empty: "No entries".into(),
        rows: vec![],
        navigation: vec![],
        form: Some(Form {
            heading: "Add an entry".into(),
            fields: vec![
                Field::new(format!("{key}-text"), Editor::text("Write here", "")).flexible(),
            ],
            submit: format!("save-{key}"),
            cancel: None,
        }),
    };
    let mut controls: Vec<_> = ["first", "second"]
        .map(|key| Control::Button {
            id: key.into(),
            label: key.into(),
        })
        .into();
    for key in ["notes", "drafts"] {
        controls.push(Control::Input {
            id: format!("{key}-text"),
            label: "Entry".into(),
            value: "Original".into(),
        });
        controls.push(Control::Submit {
            id: format!("save-{key}"),
            label: "Save".into(),
        });
    }
    controls.push(Control::Page(Box::new(Page {
        selected_tab: None,
        title: "Notebook".into(),
        icon: Icon::ToolCase,
        tabs: vec![tab("notes"), tab("drafts")],
        dialog: None,
    })));
    client.test_answer(id, Reply::Panel(controls.clone()));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let note = view.read(cx).inputs["notes-text"].clone();
        note.update(cx, |state, cx| state.set_value("Keep this draft", win, cx));
        win.click(("segment", 1usize), cx);
        win.render_frame(cx);
        let first = win.find("action-first").bounds();
        let second = win.find("action-second").bounds();
        let submit = win.find("page-submit").bounds();
        assert_eq!(second.left() - first.right(), gpui_kit::px(19.));
        assert_eq!(second.right(), submit.right());
        assert_eq!(submit.top() - second.bottom(), gpui_kit::px(13.));
        let draft = view.read(cx).inputs["drafts-text"].clone();
        draft.update(cx, |state, cx| state.set_value("Publish this", win, cx));
        win.click("page-submit", cx);
    })
    .unwrap();
    let (
        submission,
        ToolRequest::Submit {
            id, button, fields, ..
        },
    ) = next_tool_request(&requests)
    else {
        panic!("expected submit")
    };
    assert_eq!(id, "example.notes");
    assert_eq!(button, "save-drafts");
    assert_eq!(
        fields,
        [("drafts-text".into(), "Publish this".into())]
            .into_iter()
            .collect()
    );
    for control in &mut controls {
        if let Control::Input { id, value, .. } = control
            && id == "drafts-text"
        {
            *value = "Saved entry".into();
        }
    }
    client.test_answer(submission, Reply::Panel(controls));
    cx.run_until_parked();
    cx.update(|cx| view.update(cx, |page, cx| page.background_refresh(cx)));
    let (read, ToolRequest::Panel { action: None, .. }) = next_tool_request(&requests) else {
        panic!("expected refresh after save")
    };
    client.test_reject(read, patina_desktop_protocol::RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let fields = &view.read(cx).inputs;
        assert_eq!(
            fields["drafts-text"].read(cx).value().as_str(),
            "Saved entry"
        );
        assert_eq!(
            fields["notes-text"].read(cx).value().as_str(),
            "Keep this draft"
        );
        win.click("retry-tools", cx);
    })
    .unwrap();
    assert!(matches!(next_tool_request(&requests).1, ToolRequest::List));
    assert!(requests.try_recv().is_err());
}

use super::{Client, Rc, Request, StorageCard, StorageInfo, StorageReply, View};
use gpui_kit::{AppContext, TestAppContext, WindowOptions};
use patina_desktop_protocol::{FromWindow, Reply, RequestError, WindowRequest};

#[gpui_kit::test]
fn export_range_stops_at_scroll_limits(cx: &mut TestAppContext) {
    use crate::test_support::assert_popover_scroll_limits;
    use gpui_kit::{px, size, test::TestWindowExt};

    cx.update(gpui_kit::init);
    let (client, _requests) = Client::test_connection();
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| StorageCard::new(client.clone(), win, cx))
        })
        .unwrap()
    });
    cx.simulate_window_resize(window, size(px(800.), px(240.)));
    cx.update_window(window, |_, win, cx| {
        view.update(cx, |s, cx| {
            s.busy = false;
            s.set_view(View::Export, win, cx);
        });
        win.render_frame(cx);
        view.update(cx, |s, cx| s.open_view(View::Range, win, cx));
        win.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_popover_scroll_limits(
            win,
            cx,
            "export-range-panel",
            "export-range-scroll",
            "previous-export-month",
            "common.cancel",
        );
        assert!(view.read(cx).view != View::Range);
    })
    .unwrap();
}

#[gpui_kit::test]
fn webdav_editor_keeps_failed_draft_and_clears_password_on_return(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt;
    use patina_activity_model::views::dav::ConfigSnapshot;
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| StorageCard::new(client.clone(), win, cx))
        })
        .unwrap()
    });
    let next = || {
        requests
            .try_iter()
            .find_map(|msg| match msg {
                FromWindow::Request(id, request) => match *request {
                    WindowRequest::Storage(r) => Some((id, r)),
                    _ => None,
                },
                _ => None,
            })
            .expect("storage request")
    };
    let no_account = || {
        Reply::Storage(StorageReply::DavConfig(ConfigSnapshot {
            config: None,
            has_secret: false,
            operation_id: None,
            cleanup_pending: false,
            runtime_refresh_pending: false,
        }))
    };
    cx.run_until_parked();
    client.test_answer(next().0, Reply::Storage(StorageReply::Done));
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |s, cx| {
            s.open_view(View::Upload, w, cx);
            s.set(
                &s.schedule.directory,
                "settings.storage.dataDirectoryLabel",
                "schedule-draft",
                w,
                cx,
            );
        })
    })
    .unwrap();
    cx.run_until_parked();
    let (id, request) = next();
    assert!(matches!(request, Request::DavInfo));
    client.test_answer(id, no_account());
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| w.click("settings.webDavConfigTitle", cx))
        .unwrap();
    cx.run_until_parked();
    let (id, request) = next();
    assert!(matches!(request, Request::DavInfo));
    client.test_answer(id, no_account());
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |s, cx| {
            s.set(&s.dav.server, "settings.webDavServerUrl", "invalid", w, cx);
            s.set(
                &s.dav.password,
                "settings.webDavPassword",
                "fixture-secret",
                w,
                cx,
            );
        });
        w.click("reveal-password", cx);
        assert!(
            !view
                .read(cx)
                .dav
                .password
                .read(cx)
                .presentation()
                .is_masked()
        );
        w.click("settings.webDavTestConnection", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let (id, request) = next();
    assert!(
        matches!(request, Request::DavTest {url,password,..} if url=="invalid" && password.as_deref()==Some("fixture-secret"))
    );
    client.test_reject(id, RequestError::Rejected("invalid server".into()));
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |s, cx| {
            assert!(s.view == View::Dav);
            assert_eq!(s.val(&s.dav.password, cx), "fixture-secret");
            s.set(
                &s.dav.server,
                "settings.webDavServerUrl",
                "https://fixture.example",
                w,
                cx,
            );
        });
        w.click("settings.webDavTestConnection", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let (id, request) = next();
    assert!(
        matches!(request, Request::DavTest {url,password,..} if url=="https://fixture.example" && password.as_deref()==Some("fixture-secret"))
    );
    client.test_answer(id, Reply::Storage(StorageReply::Done));
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.click("common.cancel", cx);
        let s = view.read(cx);
        assert!(s.view == View::Upload);
        assert!(s.dav_config_focus.is_focused(w));
        assert!(s.val(&s.dav.password, cx).is_empty());
        assert!(s.dav.password.read(cx).presentation().is_masked());
        assert_eq!(s.val(&s.schedule.directory, cx), "schedule-draft");
    })
    .unwrap();
}

#[gpui_kit::test]
fn storage_icon_tooltips_follow_the_action(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt;
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| StorageCard::new(client.clone(), win, cx))
        })
        .unwrap()
    });
    cx.run_until_parked();
    let before = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            ["install", "data"].map(|id| {
                let button = win.find(id);
                assert_eq!(button.disabled(), Some(true));
                button.bounds().size
            })
        })
        .unwrap();
    let id = requests
        .try_iter()
        .find_map(|msg| match msg {
            FromWindow::Request(id, r) if matches!(*r, WindowRequest::Storage(Request::Info)) => {
                Some(id)
            }
            _ => None,
        })
        .unwrap();
    client.test_answer(
        id,
        Reply::Storage(StorageReply::Info(StorageInfo {
            install: "fixture/install".into(),
            install_bytes: 0,
            data: Some("fixture/data".into()),
            default: "fixture/data".into(),
            bytes: 0,
            pending: None,
            move_error: None,
            dav: None,
        })),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for (id, size) in ["install", "data"].into_iter().zip(before) {
            let button = win.find(id);
            assert_ne!(button.disabled(), Some(true));
            assert_eq!(button.bounds().size, size);
        }
    })
    .unwrap();
    for path in [None, Some("fixture/moved-data")] {
        cx.update_window(window, |_, win, cx| win.click("refresh-storage", cx))
            .unwrap();
        cx.run_until_parked();
        let id = requests
            .try_iter()
            .find_map(|request| match request {
                FromWindow::Request(id, r)
                    if matches!(*r, WindowRequest::Storage(Request::Info)) =>
                {
                    Some(id)
                }
                _ => None,
            })
            .unwrap();
        client.test_answer(
            id,
            Reply::Storage(StorageReply::Info(StorageInfo {
                install: "fixture/new-install".into(),
                install_bytes: 1024,
                data: path.map(std::path::PathBuf::from),
                default: "fixture/default".into(),
                bytes: 2048,
                pending: None,
                move_error: None,
                dav: None,
            })),
        );
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let snapshot = view.read(cx).paths.as_ref().unwrap();
            assert_eq!(snapshot.data.as_deref(), path.map(std::path::Path::new));
            assert_eq!(
                (snapshot.install.as_path(), snapshot.bytes),
                (std::path::Path::new("fixture/new-install"), 2048)
            );
            assert_eq!(win.find("data").disabled() == Some(true), path.is_none());
            assert_ne!(win.find("install").disabled(), Some(true));
        })
        .unwrap();
    }
    let tips = crate::test_support::observe_tooltips(cx);
    for (page, button, key) in [
        (
            View::Home,
            "install",
            Some("settings.storage.openDirectoryAction"),
        ),
        (
            View::Home,
            "data",
            Some("settings.storage.openDirectoryAction"),
        ),
        (View::Home, "data-cleanup", None),
        (
            View::Export,
            "storage-header-action",
            Some("export.scheduledTitle"),
        ),
        (View::Import, "storage-header-action", None),
        (
            View::Backup,
            "storage-header-action",
            Some("settings.storageScheduledBackup"),
        ),
        (View::Dav, "reveal-password", Some("common.showPassword")),
        (View::Dav, "reveal-password", Some("common.hidePassword")),
    ] {
        cx.update_window(window, |_, win, cx| {
            view.update(cx, |card, cx| {
                card.set_view(page, win, cx);
                cx.notify();
            });
            if key == Some("common.hidePassword") {
                win.click(button, cx);
                win.hover("common.cancel", cx);
            }
            win.hover(button, cx);
        })
        .unwrap();
        crate::test_support::assert_tooltip(
            cx,
            &tips,
            key.map(|key| patina_i18n::text(client.locale.get(), key))
                .as_deref(),
        );
    }
}
#[gpui_kit::test]
fn storage_actions_report_each_result_in_one_toast(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt;
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| StorageCard::new(client.clone(), win, cx))
        })
        .unwrap()
    });
    let messages = Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = messages.clone();
    cx.update(|cx| {
        cx.subscribe(
            &view,
            move |_, event: &crate::windows::main::Feedback, _| {
                sink.borrow_mut().push(event.0.clone())
            },
        )
        .detach()
    });
    let request_id = || {
        requests
            .try_iter()
            .find_map(|message| match message {
                FromWindow::Request(id, request)
                    if matches!(*request, WindowRequest::Storage(_)) =>
                {
                    Some(id)
                }
                _ => None,
            })
            .expect("storage request")
    };
    cx.run_until_parked();
    client.test_answer(
        request_id(),
        Reply::Storage(StorageReply::Info(StorageInfo {
            install: "fixture/install".into(),
            install_bytes: 0,
            data: None,
            default: "fixture/data".into(),
            bytes: 0,
            pending: None,
            move_error: None,
            dav: None,
        })),
    );
    cx.run_until_parked();
    assert!(messages.borrow().is_empty(), "initial load stays silent");
    for (request, view_after) in [
        (
            Request::PreviewCsv("fixture/old.csv".into()),
            View::PreviewCsv,
        ),
        (Request::Convert("fixture/old.csv".into()), View::Import),
        (Request::Batches, View::Batches),
        (
            Request::Import {
                path: "fixture/old.csv".into(),
                fingerprint: "preview".into(),
            },
            View::Home,
        ),
    ] {
        let previous = messages.borrow().len();
        cx.update_window(handle, |_, win, cx| {
            view.update(cx, |s, cx| {
                s.set_view(View::Import, win, cx);
                s.fetch(request.clone(), view_after, win, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        let reason = if matches!(request, Request::PreviewCsv(_)) {
            "missing Patina export column: start_time"
        } else {
            "file unavailable"
        };
        client.test_reject(request_id(), RequestError::Rejected(reason.into()));
        cx.run_until_parked();
        cx.update(|cx| {
            let card = view.read(cx);
            assert!(card.view == View::Import);
            let expected = if matches!(request, Request::PreviewCsv(_)) {
                card.tr("settings.dataImport.csvColumns")
            } else {
                card.failed(&request, reason)
            };
            assert_eq!(&messages.borrow()[previous..], &[expected]);
        });
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("storage-status").is_none());
        })
        .unwrap();
    }
    for error in [
        None,
        Some("disk unavailable"),
        Some("snapshot_size_limit:1073741825"),
    ] {
        let previous_count = messages.borrow().len();
        cx.update_window(handle, |_, win, cx| {
            view.update(cx, |card, cx| {
                card.fetch(
                    Request::Backup("fixture/backup.zip".into()),
                    View::Backup,
                    win,
                    cx,
                )
            })
        })
        .unwrap();
        cx.run_until_parked();
        let id = request_id();
        if let Some(error) = error {
            client.test_reject(id, RequestError::Rejected(error.into()));
        } else {
            client.test_answer(id, Reply::Storage(StorageReply::Done));
        }
        cx.run_until_parked();
        cx.update(|cx| {
            let card = view.read(cx);
            let expected = if let Some(error) = error {
                card.failed(&Request::Backup("fixture/backup.zip".into()), error)
            } else {
                card.completed(
                    &Request::Backup("fixture/backup.zip".into()),
                    &StorageReply::Done,
                )
            };
            assert_eq!(messages.borrow().len(), previous_count + 1);
            assert_eq!(messages.borrow().last(), Some(&expected));
            if error.is_some_and(|e| e.starts_with("snapshot_size_limit:")) {
                assert!(expected.contains("1073741825") && expected.contains("1073741824"));
                assert_eq!(expected, card.task_error(error.unwrap(), true));
            }
        });
    }
}

#[gpui_kit::test]
fn export_keeps_the_picker_path_and_replaces_only_after_confirmation(cx: &mut TestAppContext) {
    use crate::test_support::click_and_settle;
    use gpui_kit::test::TestWindowExt;
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| StorageCard::new(client.clone(), win, cx))
        })
        .unwrap()
    });
    let next = || {
        requests.try_iter().find_map(|event| match event {
            FromWindow::Request(id, request) => match *request {
                WindowRequest::Storage(request) => Some((id, request)),
                _ => None,
            },
            _ => None,
        })
    };
    cx.run_until_parked();
    let Some((info, Request::Info)) = next() else {
        panic!("expected storage info")
    };
    client.test_answer(info, Reply::Storage(StorageReply::Done));
    cx.run_until_parked();
    click_and_settle(cx, window, "settings.dataExportAction");
    let Some((prefs, Request::ExportPreferences(None))) = next() else {
        panic!("expected export preferences")
    };
    client.test_answer(prefs, Reply::Storage(StorageReply::ExportPreferences(None)));
    cx.run_until_parked();
    let pick = |cx: &mut TestAppContext, path: Option<&str>| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            view.update(cx, |s, cx| {
                assert!(s.view == View::Export && !s.busy);
                s.choose(super::Pick::Export, win, cx);
            });
        })
        .unwrap();
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| path.map(std::path::PathBuf::from));
        cx.run_until_parked();
    };
    pick(cx, None);
    assert!(next().is_none());
    for (path, action) in [
        (r"C:\fixture\report.v2", "escape"),
        (r"C:\fixture\report", "cancel-storage-confirm"),
        (r"C:\fixture\report.v2", "accept-storage-confirm"),
    ] {
        pick(cx, Some(path));
        let Some((id, Request::Export(original))) = next() else {
            panic!("initial save must not authorize replacement")
        };
        assert_eq!(original.format, "csv");
        assert_eq!(original.output_path, path);
        client.test_answer(id, Reply::Storage(StorageReply::ExportExists));
        cx.run_until_parked();
        assert!(next().is_none());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let card = view.read(cx);
            assert_eq!(card.confirmation.as_ref().unwrap().detail, path);
            assert!(card.cancel_confirmation.is_focused(win));
            if action == "escape" {
                win.press(action, cx);
            } else {
                win.click(action, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.update(|cx| view.read(cx).confirmation.is_none()));
        if action == "accept-storage-confirm" {
            let Some((replace, Request::ReplaceExport(confirmed))) = next() else {
                panic!("expected explicit replacement")
            };
            assert_eq!(confirmed.output_path, path);
            assert_eq!(confirmed.format, original.format);
            assert_eq!(confirmed.selected_fields, original.selected_fields);
            assert_eq!(confirmed.start_time, original.start_time);
            assert_eq!(confirmed.end_time, original.end_time);
            assert!(next().is_none());
            client.test_answer(replace, Reply::Storage(StorageReply::ExportCount(1)));
            cx.run_until_parked();
            let Some((info, Request::Info)) = next() else {
                panic!("expected storage refresh after replacement")
            };
            client.test_answer(info, Reply::Storage(StorageReply::Done));
            cx.run_until_parked();
            assert!(cx.update(|cx| view.read(cx).view == View::Home));
        }
        assert!(next().is_none());
    }
}

#[gpui_kit::test]
fn cleanup_only_submits_the_confirmed_range(cx: &mut TestAppContext) {
    use crate::test_support::{click_and_settle, fixtures::next_request};
    use gpui_kit::test::TestWindowExt;
    cx.update(gpui_kit::init);
    for (days, step, count) in [(7, 0usize, 4), (180, 2usize, 1)] {
        let (client, requests) = Client::test_connection();
        let (window, view) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
                cx.new(|cx| StorageCard::new(client.clone(), win, cx))
            })
            .unwrap()
        });
        cx.run_until_parked();
        let id = next_request(&requests, |r| {
            matches!(r, WindowRequest::Storage(Request::Info))
        });
        client.test_answer(id, Reply::Storage(StorageReply::Done));
        cx.run_until_parked();
        let submitted = || {
            requests
                .try_iter()
                .filter_map(|msg| match msg {
                    FromWindow::Request(_, request) => match *request {
                        WindowRequest::Storage(Request::Cleanup(days)) => Some(days),
                        _ => None,
                    },
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        click_and_settle(cx, window, "data-cleanup");
        for _ in 0..count {
            click_and_settle(cx, window, ("retention-step", step));
        }
        for action in ["escape", "cancel-storage-confirm", "accept-storage-confirm"] {
            click_and_settle(cx, window, "settings.cleanupNow");
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let card = view.read(cx);
                let detail = &card.confirmation.as_ref().unwrap().detail;
                assert!(detail.contains(&format!("{days} days ago")));
                assert!(detail.contains("cannot be undone"));
                assert!(card.cancel_confirmation.is_focused(win));
                if action == "escape" {
                    win.press(action, cx);
                } else {
                    win.click(action, cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
            assert!(cx.update(|cx| view.read(cx).confirmation.is_none()));
            if action == "accept-storage-confirm" {
                assert_eq!(submitted(), [days]);
            } else {
                assert!(submitted().is_empty());
            }
        }
    }
}

#[gpui_kit::test]
fn stopping_a_schedule_preserves_the_saved_target_and_plan(cx: &mut TestAppContext) {
    use crate::test_support::{click_and_settle, fixtures::next_request};
    use patina_activity_model::{backup_schedule::*, export_schedule::*};
    cx.update(gpui_kit::init);
    for mode in ["export", "local", "webdav"] {
        let backup = mode != "export";
        let remote = mode == "webdav";
        let (client, requests) = Client::test_connection();
        let (window, view) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
                cx.new(|cx| StorageCard::new(client.clone(), win, cx))
            })
            .unwrap()
        });
        cx.run_until_parked();
        let id = next_request(&requests, |r| {
            matches!(r, WindowRequest::Storage(Request::Info))
        });
        client.test_answer(id, Reply::Storage(StorageReply::Done));
        cx.run_until_parked();
        click_and_settle(
            cx,
            window,
            if backup {
                "settings.backupExportAction"
            } else {
                "settings.dataExportAction"
            },
        );
        if !backup {
            let id = next_request(&requests, |r| {
                matches!(r, WindowRequest::Storage(Request::ExportPreferences(None)))
            });
            client.test_answer(id, Reply::Storage(StorageReply::ExportPreferences(None)));
            cx.run_until_parked();
        }
        click_and_settle(cx, window, "storage-header-action");
        let id = next_request(&requests, |r| {
            matches!(r, WindowRequest::Storage(Request::Schedule { .. }))
        });
        let snapshot = |enabled| {
            if backup {
                StorageReply::BackupSchedule(Box::new(ScheduledBackupSnapshot {
                    config: ScheduledBackupConfig {
                        enabled,
                        cadence: ScheduledBackupCadence::Weekly,
                        weekday: Some(5),
                        local_time_minutes: 602,
                        schedule_anchor_at_ms: 1,
                        updated_at_ms: 1,
                        target_generation: "first".into(),
                        target: if remote {
                            ScheduledBackupTarget::WebDav {
                                target_identity: "server".into(),
                            }
                        } else {
                            ScheduledBackupTarget::Local {
                                target_dir: "old-path".into(),
                            }
                        },
                    },
                    default_local_target_dir: "fallback".into(),
                    next_execution_at_ms: None,
                    recent_success: None,
                    recent_failure: None,
                    active_run: None,
                }))
            } else {
                StorageReply::ExportSchedule(Box::new(ScheduledExportSnapshot {
                    config: ScheduledExportConfig {
                        enabled,
                        cadence: ScheduledExportCadence::Weekly,
                        weekday: Some(5),
                        local_time_minutes: 602,
                        schedule_anchor_at_ms: 1,
                        updated_at_ms: 1,
                        target_dir: "old-path".into(),
                        plan_generation: "first".into(),
                        format: ScheduledExportFormat::Markdown,
                        selected_fields: vec!["start_time".into()],
                    },
                    next_execution_at_ms: None,
                    recent_success: None,
                    recent_failure: None,
                    active_run: None,
                }))
            }
        };
        client.test_answer(id, Reply::Storage(snapshot(true)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            view.update(cx, |card, cx| {
                card.set(
                    &card.schedule.directory,
                    "settings.storage.dataDirectoryLabel",
                    "new-path",
                    win,
                    cx,
                );
                card.schedule.weekly = false;
                card.schedule.remote = !remote;
                cx.notify();
            });
        })
        .unwrap();
        click_and_settle(cx, window, "schedule-enabled");
        click_and_settle(cx, window, "common.save");
        let id = requests
            .try_iter()
            .find_map(|msg| {
                let FromWindow::Request(id, request) = msg else {
                    return None;
                };
                if let WindowRequest::Storage(
                    save @ (Request::SaveBackupSchedule(_) | Request::SaveExportSchedule(_)),
                ) = &*request
                {
                    cx.update(|cx| {
                        let card = view.read(cx);
                        assert_eq!(card.failed(save, "stale"), card.tr("settings.saveFailed"));
                    });
                }
                match *request {
                    WindowRequest::Storage(Request::SaveBackupSchedule(input)) => {
                        assert!(backup);
                        assert!(!input.enabled);
                        assert_eq!(input.local_time_minutes, 602);
                        assert_eq!(input.weekday, Some(5));
                        assert_eq!(
                            input.target,
                            if remote {
                                ScheduledBackupTargetInput::WebDav
                            } else {
                                ScheduledBackupTargetInput::Local {
                                    target_dir: "old-path".into(),
                                }
                            }
                        );
                        Some(id)
                    }
                    WindowRequest::Storage(Request::SaveExportSchedule(input)) => {
                        assert!(!backup);
                        assert!(!input.enabled);
                        assert_eq!(input.local_time_minutes, 602);
                        assert_eq!(input.weekday, Some(5));
                        assert_eq!(input.format, ScheduledExportFormat::Markdown);
                        assert_eq!(input.target_dir, "old-path");
                        assert_eq!(input.selected_fields, ["start_time"]);
                        Some(id)
                    }
                    _ => None,
                }
            })
            .expect("stop saved schedule");
        client.test_answer(id, Reply::Storage(snapshot(false)));
        cx.run_until_parked();
        cx.update(|cx| {
            let card = view.read(cx);
            assert!(!card.schedule.enabled);
            assert_eq!(card.schedule.remote, remote);
        });
        click_and_settle(cx, window, "common.save");
        assert!(!requests.try_iter().any(|message| {
            let FromWindow::Request(_, request) = message else {
                return false;
            };
            matches!(
                *request,
                WindowRequest::Storage(
                    Request::SaveBackupSchedule(_) | Request::SaveExportSchedule(_)
                )
            )
        }));
    }
}

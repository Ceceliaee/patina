use super::*;
use crate::test_support::click_and_settle;
use crate::test_support::fixtures::answer_empty_today;
use crate::windows::main::MainWindow;
use gpui_kit::{
    AppContext, ScrollDelta, SharedString, TestAppContext, WindowOptions, point, px, size,
    test::TestWindowExt,
};
use patina_activity_model::{AppRule, WebsiteRuleDraft};
use patina_desktop_protocol::{FromWindow, Reply, RequestError, WindowRequest};
use std::{sync::mpsc::Receiver, time::Duration};

mod app_sort;
mod category_names;
#[cfg(feature = "native-tests")]
mod transient_frames;

const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCeoBAAGgAQNhYOe6AAAAAElFTkSuQmCC";

struct Catalog(gpui_kit::Entity<Classification>);

impl gpui_kit::Render for Catalog {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        use gpui_kit::prelude::*;
        gpui_kit::div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.0.clone())
    }
}

fn open_catalog(
    cx: &mut TestAppContext,
    client: &Rc<Client>,
) -> (gpui_kit::AnyWindowHandle, Entity<Classification>) {
    cx.update(|cx| {
        let (window, catalog) = gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            let page =
                cx.new(|cx| Classification::new(client.clone(), Default::default(), win, cx));
            cx.new(|_| Catalog(page))
        })
        .unwrap();
        (window, catalog.read(cx).0.clone())
    })
}

fn rules(web: bool) -> Reply {
    let mut websites = WebsiteRuleDraft::default();
    websites
        .domains
        .extend(["fast.example".into(), "slow.example".into()]);
    websites.favicons.insert(
        "fast.example".into(),
        format!("data:image/png;base64,{PNG}"),
    );
    websites.favicons.insert(
        "slow.example".into(),
        "https://slow.example/icon.png".into(),
    );
    Reply::Rules(ClassificationRules {
        web_enabled: true,
        web_mode: web,
        websites,
        titles_enabled: true,
        category_default_colors: Default::default(),
        category_color_overrides: Default::default(),
        apps: vec![AppRule {
            exe: "Editor.EXE".into(),
            name: "Editor".into(),
            original_name: Some("Editor".into()),
            category: "other".into(),
            color: String::new(),
            track: true,
            titles: true,
            original: None,
        }],
        app_links: Default::default(),
        categories: vec![("other".into(), "Other".into())],
        category_colors: Default::default(),
    })
}

#[gpui_kit::test]
fn website_deletion_retries_without_duplicate_writes_and_restores_keyboard_focus(
    cx: &mut TestAppContext,
) {
    use gpui_kit::Focusable;
    use patina_activity_model::views::deletion::{Impact, Target};
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, view) = open_catalog(cx, &client);
    let website_rules = || {
        let Reply::Rules(mut data) = rules(true) else {
            unreachable!()
        };
        data.apps.clear();
        data.websites.favicons.clear();
        data.websites.domains = ["example.com".into(), "other.org".into()].into();
        data.titles_enabled = false;
        data
    };
    let data = website_rules();
    let first = data
        .websites
        .cards()
        .into_iter()
        .find(|r| r.name == "example.com")
        .unwrap();
    let results = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|cx| {
        let capture = results.clone();
        cx.subscribe(
            &view,
            move |_, feedback: &crate::windows::main::Feedback, _| {
                capture.borrow_mut().push(feedback.0.clone());
            },
        )
        .detach();
    });
    let key = format!("web:{}", first.identity);
    let deletion = |confirmed: bool| {
        let ids: Vec<_> = requests
            .try_iter()
            .filter_map(|message| match message {
                FromWindow::Request(id, r)
                    if matches!(*r,WindowRequest::DeleteWebsite(ref name,ref confirmation)
                if name==&first.identity && confirmation.is_some()==confirmed) =>
                {
                    Some(id)
                }
                _ => None,
            })
            .collect();
        assert_eq!(ids.len(), 1);
        ids[0]
    };
    cx.run_until_parked();
    let read = request(&requests, |r| matches!(r, WindowRequest::Rules));
    client.test_answer(read, Reply::Rules(data));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let card = SharedString::from(key.clone());
        assert_eq!(
            win.within(card.clone()).find("title-policy").disabled(),
            Some(true)
        );
        win.within(card).click("delete-records", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let impact = Impact {
        target: Target::Group("example.com".into()),
        members: ["example.com".to_owned()].into(),
        links: Default::default(),
        reminders: Vec::new(),
    };
    client.test_answer(deletion(false), Reply::Deletion(impact.clone()));
    cx.run_until_parked();
    click_and_settle(cx, window, "confirm-delete");
    click_and_settle(cx, window, "confirm-delete");
    client.test_reject(
        deletion(true),
        RequestError::Rejected("fixture write failure".into()),
    );
    cx.run_until_parked();
    assert!(results.borrow().is_empty());
    click_and_settle(cx, window, "retry-delete-preview");
    client.test_answer(deletion(false), Reply::Deletion(impact.clone()));
    cx.run_until_parked();
    click_and_settle(cx, window, "confirm-delete");
    client.test_answer(deletion(true), Reply::Deletion(impact));
    cx.run_until_parked();
    assert_eq!(
        *results.borrow(),
        [patina_i18n::text(
            client.locale.get(),
            "toast.cleanupSuccess"
        )]
    );
    cx.update_window(window, |_, win, cx| {
        assert!(
            view.read(cx)
                .search
                .read(cx)
                .focus_handle(cx)
                .is_focused(win)
        );
    })
    .unwrap();
    let refreshed = request(&requests, |r| matches!(r, WindowRequest::Rules));
    client.test_reject(refreshed, RequestError::Busy);
    cx.run_until_parked();
    click_and_settle(cx, window, "retry");
    let mut data = website_rules();
    data.websites.domains.retain(|d| d != "example.com");
    let refreshed = request(&requests, |r| matches!(r, WindowRequest::Rules));
    client.test_answer(refreshed, Reply::Rules(data));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(SharedString::from(key)).is_none());
    })
    .unwrap();
}

fn request(rx: &Receiver<FromWindow>, matches: impl Fn(&WindowRequest) -> bool) -> u64 {
    rx.try_iter()
        .find_map(|message| match message {
            FromWindow::Request(id, query) if matches(&query) => Some(id),
            _ => None,
        })
        .expect("expected classification request")
}

fn icons() -> Reply {
    Reply::Icons(vec![("editor.exe".into(), PNG.into())])
}

#[gpui_kit::test]
fn saved_name_icon_and_category_stay_visible_until_the_complete_catalog_arrives(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, page) = open_catalog(cx, &client);
    let catalog = |name: &str, reversed: bool| {
        let Reply::Rules(mut data) = rules(false) else {
            unreachable!()
        };
        data.categories.push(("work".into(), "Work".into()));
        data.category_colors.insert("work".into(), "#123456".into());
        let app = &mut data.apps[0];
        app.name = name.into();
        app.category = "work".into();
        let mut peer = app.clone();
        peer.exe = "other.exe".into();
        peer.name = "Alpha".into();
        data.apps.push(peer);
        if reversed {
            data.apps.reverse();
        }
        Reply::Rules(data)
    };
    let read = || request(&requests, |r| matches!(r, WindowRequest::Rules));
    let read_icons = || request(&requests, |r| matches!(r, WindowRequest::Icons(_)));
    let state = |cx: &mut TestAppContext, name: &str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let view = page.read(cx);
            let app = view.name_rule("app:Editor.EXE").unwrap();
            assert_eq!(app.name, name);
            assert_eq!(view.category_color(&app.category), "#123456");
            assert!(view.card_icon(&app).unwrap().prepared().is_some());
            let a = win.find("app:other.exe").bounds();
            let b = win.find("app:Editor.EXE").bounds();
            assert_eq!(a.top(), b.top());
            assert!(a.right() <= b.left());
            (a, b)
        })
        .unwrap()
    };
    cx.run_until_parked();
    client.test_answer(read(), catalog("Beta", false));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            win.try_find("app:Editor.EXE").is_none() && win.try_find("app:other.exe").is_none()
        );
    })
    .unwrap();
    client.test_answer(read_icons(), icons());
    cx.run_until_parked();
    let original = state(cx, "Beta");
    cx.update_window(window, |_, win, cx| {
        win.within("app:Editor.EXE").click("rename", cx);
        win.input("Bravo", cx);
        win.press("enter", cx);
        win.click("save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(state(cx, "Bravo"), original);
    let save = request(&requests, |r| {
        matches!(r, WindowRequest::SaveRules(apps, ..)
        if apps.len() == 1 && apps[0].name == "Bravo" && apps[0].category == "work")
    });
    client.test_answer(save, Reply::Done);
    cx.run_until_parked();
    assert_eq!(state(cx, "Bravo"), original);
    client.test_reject(read(), RequestError::Busy);
    cx.run_until_parked();
    assert_eq!(state(cx, "Bravo"), original);
    cx.update_window(window, |_, win, _| {
        assert_eq!(win.find("save").disabled(), Some(true));
    })
    .unwrap();
    click_and_settle(cx, window, "retry");
    client.test_answer(read(), catalog("Bravo", true));
    assert!(requests.try_recv().is_err());
    cx.run_until_parked();
    assert_eq!(state(cx, "Bravo"), original);
    client.test_answer(read_icons(), icons());
    cx.run_until_parked();
    assert_eq!(state(cx, "Bravo"), original);
    cx.update(|cx| assert!(!page.read(cx).dirty(cx)));
}

#[gpui_kit::test]
fn a_classification_press_requires_a_current_click_inside_the_button(cx: &mut TestAppContext) {
    use gpui_kit::{InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};

    #[derive(Clone, Copy, Debug)]
    enum Release {
        Inside,
        Outside,
        AfterEdit,
        AfterFocusLoss,
    }
    cx.update(gpui_kit::init);
    for release in [
        Release::Inside,
        Release::Outside,
        Release::AfterEdit,
        Release::AfterFocusLoss,
    ] {
        let (client, requests) = Client::test_connection();
        let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        answer_empty_today(cx, &client, &requests);
        cx.update_window(window, |_, win, cx| win.simulate_next_frame(cx))
            .unwrap();
        cx.run_until_parked();
        let position = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.hover("mapping.title", cx);
                let position = win.find("mapping.title").bounds().center();
                win.dispatch_event(
                    MouseDownEvent {
                        position,
                        button: MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    }
                    .to_platform_input(),
                    cx,
                );
                position
            })
            .unwrap();
        cx.run_until_parked();
        client.test_answer(
            request(&requests, |r| matches!(r, WindowRequest::Rules)),
            rules(false),
        );
        cx.run_until_parked();
        client.test_answer(
            request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
            icons(),
        );
        cx.run_until_parked();
        if matches!(release, Release::AfterFocusLoss) {
            gpui_kit::VisualTestContext::from_window(window, cx).deactivate_window();
            cx.run_until_parked();
            cx.update_window(window, |_, win, _| win.activate_window())
                .unwrap();
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(
                win.find("dashboard.title").selected(),
                Some(true),
                "held {release:?}"
            );
            assert!(win.try_find("manage-categories").is_none());
            let position = if matches!(release, Release::Outside) {
                win.find("dashboard.title").bounds().center()
            } else {
                position + point(px(1.), px(0.))
            };
            win.dispatch_event(
                MouseMoveEvent {
                    position,
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            if matches!(release, Release::AfterEdit) {
                client
                    .activity_revision
                    .set(client.activity_revision.get() + 1);
            }
            win.dispatch_event(
                MouseUpEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        if matches!(release, Release::Outside | Release::AfterFocusLoss) {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(
                    win.find("dashboard.title").selected(),
                    Some(true),
                    "released {release:?}"
                );
                for _ in 0..12 {
                    if win.find("mapping.title").focused() == Some(true) {
                        break;
                    }
                    win.press("tab", cx);
                    win.render_frame(cx);
                }
                assert_eq!(win.find("mapping.title").focused(), Some(true));
                win.press("enter", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        if !matches!(release, Release::Inside) {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.try_find("manage-categories").is_none());
            })
            .unwrap();
            client.test_answer(
                request(&requests, |r| matches!(r, WindowRequest::Rules)),
                rules(false),
            );
            cx.run_until_parked();
            client.test_answer(
                request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
                icons(),
            );
            cx.run_until_parked();
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(
                win.find("mapping.title").selected(),
                Some(true),
                "committed {release:?}"
            );
            win.find("manage-categories");
        })
        .unwrap();
        assert!(!requests.try_iter().any(|message| matches!(message,
            FromWindow::Request(_, req) if matches!(*req, WindowRequest::Rules | WindowRequest::Icons(_)))));
    }
}

#[gpui_kit::test]
fn pressing_near_the_end_of_a_prepared_read_does_not_extend_its_lifetime(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    cx.update_window(window, |_, win, cx| {
        for age in [Duration::from_secs(29), Duration::from_secs(31)] {
            let mut cache = ClassificationCache::default();
            cache.prepare_first_visit(&client);
            let start = Instant::now() - age;
            cache.first_read.as_mut().unwrap().0 = start;
            let mut press = cache.prepare_on_press(client.clone(), win, cx).unwrap();
            if age < FIRST_READ_AGE {
                assert_eq!(press.started, start);
                press.started -= Duration::from_secs(2);
                assert!(press.into_page(&client, win, cx).is_none());
            } else {
                assert!(press.started > start + age - Duration::from_secs(1));
                assert!(press.into_page(&client, win, cx).is_some());
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn first_visit_reuses_only_fresh_rules_and_still_waits_for_icons(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    #[derive(Clone, Copy)]
    enum Preparation {
        Fresh,
        Rejected,
        Expired,
        PreviousRevision,
    }
    for case in [
        Preparation::Fresh,
        Preparation::Rejected,
        Preparation::Expired,
        Preparation::PreviousRevision,
    ] {
        let (client, requests) = Client::test_connection();
        let mut cache = ClassificationCache::default();
        cache.prepare_first_visit(&client);
        cache.prepare_first_visit(&client);
        let first = request(&requests, |r| matches!(r, WindowRequest::Rules));
        assert!(requests.try_recv().is_err());
        if matches!(case, Preparation::Rejected) {
            client.test_reject(first, RequestError::Busy);
        } else {
            client.test_answer(first, rules(false));
        }
        match case {
            Preparation::Expired => cache.first_read.as_mut().unwrap().0 -= Duration::from_secs(31),
            Preparation::PreviousRevision => client.activity_revision.set(1),
            _ => {}
        }
        let (_, view) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
                cx.new(|cx| Classification::new(client.clone(), cache, win, cx))
            })
            .unwrap()
        });
        cx.run_until_parked();
        if !matches!(case, Preparation::Fresh) {
            let retry = request(&requests, |r| matches!(r, WindowRequest::Rules));
            assert!(requests.try_recv().is_err());
            cx.update(|cx| assert!(!view.read(cx).ready_to_present()));
            client.test_answer(retry, rules(false));
            cx.run_until_parked();
        }
        cx.update(|cx| assert!(!view.read(cx).ready_to_present()));
        let Some(FromWindow::Request(id, query)) = requests.try_iter().next() else {
            panic!("rules must lead to the first visible icons");
        };
        assert!(matches!(*query, WindowRequest::Icons(_)));
        assert!(requests.try_recv().is_err());
        client.test_answer(id, icons());
        cx.run_until_parked();
        cx.update(|cx| assert!(view.read(cx).ready_to_present()));
    }
}

#[gpui_kit::test]
fn cli_changes_refresh_clean_cards_and_wait_for_discard(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, page) = open_catalog(cx, &client);
    let install = |cx: &mut TestAppContext, name: &str| {
        cx.run_until_parked();
        let Reply::Rules(mut data) = rules(false) else {
            unreachable!()
        };
        data.apps[0].name = name.to_owned();
        data.apps[0].original_name = Some(name.to_owned());
        client.test_answer(
            request(&requests, |r| matches!(r, WindowRequest::Rules)),
            Reply::Rules(data),
        );
        cx.run_until_parked();
        client.test_answer(
            request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
            icons(),
        );
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(
                page.read(cx).name_rule("app:Editor.EXE").unwrap().name,
                name
            )
        });
    };
    install(cx, "First");
    page.update(cx, |v, cx| v.external_change(cx));
    install(cx, "Second");
    click_and_settle(cx, window, "title-policy");
    page.update(cx, |v, cx| {
        assert!(v.has_unsaved_changes(cx));
        v.external_change(cx);
        assert!(v.has_unsaved_changes(cx));
    });
    cx.run_until_parked();
    assert!(!requests.try_iter().any(|msg| matches!(msg,FromWindow::Request(_,r) if matches!(*r,WindowRequest::Rules | WindowRequest::SaveRules(..)))));
    page.update(cx, |v, cx| v.discard(cx));
    install(cx, "After discard");
}

#[gpui_kit::test]
fn failed_save_keeps_the_list_and_retries_the_same_draft(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    click_and_settle(cx, window, "mapping.title");
    let read = || request(&requests, |r| matches!(r, WindowRequest::Rules));
    client.test_answer(read(), rules(false));
    cx.run_until_parked();
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
        icons(),
    );
    cx.run_until_parked();
    click_and_settle(cx, window, "title-policy");

    let layout = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            ["save", "cancel", "manage-categories", "app:Editor.EXE"]
                .map(|id| win.find(id).bounds())
        })
        .unwrap()
    };
    let original_layout = layout(cx);
    for (error, message) in [
        (RequestError::Busy, "mapping.quickSaveFailed"),
        (
            RequestError::Conflict("changed".into()),
            "settings.saveConflict",
        ),
    ] {
        click_and_settle(cx, window, "save");
        let write = request(&requests, |r| {
            matches!(r, WindowRequest::SaveRules(apps, ..)
            if apps.len() == 1 && apps[0].exe == "Editor.EXE" && !apps[0].titles)
        });
        click_and_settle(cx, window, "save");
        assert!(requests.try_recv().is_err());
        client.test_reject(write, error);
        cx.run_until_parked();
        assert_eq!(layout(cx), original_layout);
        cx.update_window(window, |_, win, _| {
            assert!(win.try_find("retry").is_none());
            assert_ne!(win.find("save").disabled(), Some(true));
            let status = win.find("save-status");
            assert!(status.bounds().right() <= win.find("cancel").bounds().left());
            assert_eq!(
                status.label(),
                Some(patina_i18n::text(client.locale.get(), message).as_str())
            );
        })
        .unwrap();
        assert!(requests.try_recv().is_err());
    }
    click_and_settle(cx, window, "cancel");
    client.test_answer(read(), rules(false));
    cx.run_until_parked();
    assert_eq!(layout(cx), original_layout);
    cx.update_window(window, |_, win, _| {
        assert!(win.try_find("save-status").is_none());
        assert_eq!(win.find("save").disabled(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
fn editing_during_navigation_preserves_the_card_until_save_succeeds(cx: &mut TestAppContext) {
    use patina_updater::{Request as UpdateRequest, Snapshot};
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, main) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    let status = || {
        request(&requests, |r| {
            matches!(r, WindowRequest::Update(UpdateRequest::Status))
        })
    };
    let saved = || {
        request(&requests, |r| {
            matches!(r, WindowRequest::SaveRules(apps, ..)
        if apps.len() == 1 && apps[0].exe == "Editor.EXE" && !apps[0].titles)
        })
    };

    click_and_settle(cx, window, "mapping.title");
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Rules)),
        rules(false),
    );
    cx.run_until_parked();
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
        icons(),
    );
    cx.run_until_parked();
    click_and_settle(cx, window, "about.title");
    let abandoned = status();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.within("app:Editor.EXE").click("title-policy", cx);
    })
    .unwrap();
    let windows = crate::windows::AppWindows::with_test_main((window, main));
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    for _ in 0..3 {
        cx.update(|cx| {
            windows.recording_changed(cx);
            windows.pause_changed(cx);
        });
        cx.run_until_parked();
    }
    assert!(requests.try_iter().all(|m| !matches!(m, FromWindow::Request(_, r) if matches!(*r, WindowRequest::Rules | WindowRequest::SaveRules(..)))));
    client.test_answer(abandoned, Reply::Update(Snapshot::idle("1.0.0")));
    cx.run_until_parked();
    let focus = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("mapping.title").selected(), Some(true));
            win.focused(cx).expect("source card action owns the focus")
        })
        .unwrap();
    click_and_settle(cx, window, "about.title");
    click_and_settle(cx, window, "keep-editing");
    cx.update_window(window, |_, win, _| assert!(focus.is_focused(win)))
        .unwrap();
    click_and_settle(cx, window, "about.title");
    click_and_settle(cx, window, "save-before-switch");
    client.test_reject(saved(), RequestError::Busy);
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("mapping.title").selected(), Some(true));
        assert!(focus.is_focused(win));
    })
    .unwrap();
    click_and_settle(cx, window, "about.title");
    click_and_settle(cx, window, "save-before-switch");
    client.test_answer(saved(), Reply::Done);
    cx.run_until_parked();
    client.test_answer(status(), Reply::Update(Snapshot::idle("1.0.0")));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("about.title").selected(), Some(true));
        win.click("check-updates", cx);
    })
    .unwrap();
    cx.run_until_parked();
    request(&requests, |r| {
        matches!(r, WindowRequest::Update(UpdateRequest::Check))
    });
}

#[gpui_kit::test]
fn edit_controls_show_their_action_on_hover(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.locale.set(patina_activity_model::Locale::ZhCn);
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.update_window(window, |_, win, cx| win.click("mapping.title", cx))
        .unwrap();
    cx.run_until_parked();
    let Reply::Rules(mut data) = rules(false) else {
        unreachable!()
    };
    data.categories.push(("office".into(), "Office".into()));
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Rules)),
        Reply::Rules(data),
    );
    cx.run_until_parked();
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
        icons(),
    );
    cx.run_until_parked();

    let first = cx
        .update_window(window, |_, win, cx| {
            win.within("app:Editor.EXE").click("color", cx);
            win.find("color-editor").bounds()
        })
        .unwrap();
    assert!(first.size.width > px(0.) && first.size.height > px(0.));
    for delta in [16, 64, 80] {
        cx.executor().advance_clock(Duration::from_millis(delta));
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("color-editor").bounds(), first);
        })
        .unwrap();
    }
    cx.update_window(window, |_, win, cx| win.press("escape", cx))
        .unwrap();
    let tips = crate::test_support::observe_tooltips(cx);
    for (scope, button, key) in [
        ("app:Editor.EXE", "rename", "mapping.editAppName"),
        (
            "category-manager-heading",
            "new-category",
            "mapping.createCategoryAction",
        ),
        ("office", "rename", "mapping.renameCategoryTitle"),
    ] {
        cx.update_window(window, |_, win, cx| {
            if button == "new-category" {
                win.click("manage-categories", cx);
            }
            win.within(scope).hover(button, cx);
        })
        .unwrap();
        crate::test_support::assert_tooltip(
            cx,
            &tips,
            Some(&patina_i18n::text(client.locale.get(), key)),
        );
    }
}

#[gpui_kit::test]
fn app_and_website_cards_fill_two_aligned_columns(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("mapping.title", cx);
    })
    .unwrap();
    cx.run_until_parked();

    let Reply::Rules(mut data) = rules(false) else {
        unreachable!()
    };
    let names = ["a", "b-with-a-long-display-name", "c", "dd", "e"];
    let example = data.apps.pop().unwrap();
    data.apps = names
        .map(|name| AppRule {
            exe: format!("{name}.exe"),
            name: name.into(),
            original_name: Some(name.into()),
            ..example.clone()
        })
        .into();
    data.websites = WebsiteRuleDraft {
        domains: names.map(|name| format!("{name}.com")).into(),
        ..Default::default()
    };
    let app_keys: Vec<_> = data
        .apps
        .iter()
        .map(|app| format!("app:{}", app.exe))
        .collect();
    let mut sites = data.websites.cards();
    sites.sort_by(|a, b| a.name.cmp(&b.name));
    let web_keys: Vec<_> = sites
        .iter()
        .map(|site| format!("web:{}", site.identity))
        .collect();
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Rules)),
        Reply::Rules(data),
    );
    cx.run_until_parked();
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
        Reply::Icons(vec![]),
    );
    cx.run_until_parked();

    for (mode, keys) in [app_keys, web_keys].iter().enumerate() {
        if mode == 1 {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.within("classification-object-mode")
                    .click(("segment", 1usize), cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        for width in [1080., 900.] {
            cx.simulate_window_resize(window, size(px(width), px(720.)));
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let list = win.find("rule-grid").bounds();
                let gutter = win.find("classification-scrollbar").bounds();
                assert_eq!((gutter.top(), gutter.bottom()), (list.top(), list.bottom()));
                assert_eq!(gutter.left(), list.right());
                assert!(win.try_find("scrollbar-thumb").is_none());
                let half = (list.size.width - px(quietpro::APP_CARD_GAP)) / 2.;
                for (i, key) in keys.iter().enumerate() {
                    let card = win.find(SharedString::from(key.clone())).bounds();
                    let left = if i % 2 == 0 {
                        list.left()
                    } else {
                        list.right() - half
                    };
                    assert!((card.left() - left).abs() <= px(1.), "{key}: left edge");
                    assert!(
                        (card.size.width - half).abs() <= px(1.),
                        "{key}: column width"
                    );
                }
            })
            .unwrap();
            cx.simulate_window_resize(window, size(px(width), px(450.)));
            cx.update_window(window, |_, win, cx| {
                win.scroll(
                    "rule-grid",
                    ScrollDelta::Pixels(point(px(0.), px(-1000.))),
                    cx,
                );
                let list = win.find("rule-grid").bounds();
                let last = win.find(SharedString::from(keys[4].clone())).bounds();
                let previous = win.find(SharedString::from(keys[2].clone())).bounds();
                assert_eq!(last.top() - previous.bottom(), px(quietpro::APP_CARD_GAP));
                assert_eq!(
                    list.bottom() - last.bottom(),
                    px(0.),
                    "gap after {}",
                    keys[4]
                );
            })
            .unwrap();
        }
    }
}

#[gpui_kit::test]
fn large_catalog_only_builds_visible_cards_and_keeps_a_rename(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, view) = open_catalog(cx, &client);
    cx.run_until_parked();
    let Reply::Rules(mut data) = rules(false) else {
        unreachable!()
    };
    let sample = data.apps.pop().unwrap();
    for n in 0..256 {
        let mut app = sample.clone();
        app.exe = format!("editor-{n:03}.exe");
        app.name = format!("Editor {n:03}");
        data.apps.push(app);
    }
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Rules)),
        Reply::Rules(data),
    );
    cx.run_until_parked();
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
        Reply::Icons(vec![
            ("editor-000.exe".into(), PNG.into()),
            (
                "editor-200.exe".into(),
                base64::Engine::encode(
                    &base64::engine::general_purpose::STANDARD,
                    patina_activity_model::icon_png_from_bgra(&[192, 96, 32, 255], 1, 1).unwrap(),
                ),
            ),
        ]),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let count = view.read(cx).rename_focus.len();
        assert!((2..32).contains(&count), "built {count} of 256 cards");
        assert!(
            view.read(cx).icons["editor-000.exe"]
                .as_ref()
                .unwrap()
                .prepared()
                .is_some()
        );
        assert!(
            view.read(cx).icons["editor-200.exe"]
                .as_ref()
                .unwrap()
                .prepared()
                .is_none()
        );
        let edge = format!("app:editor-{:03}.exe", count.saturating_sub(3));
        win.focus(&view.read(cx).delete_focus[&edge].clone(), cx);
        for _ in 0..18 {
            win.press("tab", cx);
            win.render_frame(cx);
            if view.read(cx).rename_focus.len() > count {
                break;
            }
        }
        assert!(
            view.read(cx).rename_focus.len() > count,
            "Tab reached the next screen"
        );
        let top = ((-f32::from(view.read(cx).list_scroll.offset().y))
            / (92. + quietpro::APP_CARD_GAP))
            .ceil() as usize
            * 2;
        let key = format!("app:editor-{top:03}.exe");
        win.focus(&view.read(cx).rename_focus[&key].clone(), cx);
        for _ in 0..18 {
            win.press("shift-tab", cx);
            win.render_frame(cx);
            if f32::from(view.read(cx).list_scroll.offset().y) == 0. {
                break;
            }
        }
        assert_eq!(
            f32::from(view.read(cx).list_scroll.offset().y),
            0.,
            "Shift+Tab returned to the first screen"
        );
        win.within("app:editor-000.exe").click("rename", cx);
        view.update(cx, |p, cx| {
            p.name
                .update(cx, |input, cx| input.set_value("Uncommitted", win, cx));
            p.virtual_scroll
                .scroll_to_item(100, gpui_kit::ScrollStrategy::Top);
            cx.notify();
        });
        win.render_frame(cx);
        assert!(
            view.read(cx)
                .rename_focus
                .contains_key("app:editor-200.exe")
        );
        assert_eq!(
            view.read(cx).icons["editor-200.exe"]
                .as_ref()
                .unwrap()
                .prepared()
                .unwrap()
                .color,
            Some(0x2060c0)
        );
        view.update(cx, |p, cx| {
            p.virtual_scroll
                .scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
            cx.notify();
        });
        win.render_frame(cx);
        assert_eq!(
            view.read(cx).editing_name.as_deref(),
            Some("app:editor-000.exe")
        );
        assert_eq!(view.read(cx).name.read(cx).value().as_ref(), "Uncommitted");
        let toolbar = win.find("manage-categories").bounds();
        let list = win.find("rule-grid").bounds();
        win.click("classification-scrollbar", cx);
        assert_eq!(view.read(cx).list_scroll.offset().y, -list.size.height);
        assert_eq!(win.find("manage-categories").bounds(), toolbar);
    })
    .unwrap();
}

#[gpui_kit::test]
fn cold_entry_waits_for_icons_and_cached_cards_survive_refresh_and_retry(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    let has = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.try_find(id).is_some()
        })
        .unwrap()
    };
    let rules_read = || request(&requests, |r| matches!(r, WindowRequest::Rules));
    let icon_read = || request(&requests, |r| matches!(r, WindowRequest::Icons(_)));
    click_and_settle(cx, window, "mapping.title");
    client.test_answer(rules_read(), rules(false));
    cx.run_until_parked();
    let canceled = icon_read();
    assert!(has(cx, "today-ranking-panel"));
    click_and_settle(cx, window, "dashboard.title");
    client.test_answer(canceled, icons());
    cx.run_until_parked();
    assert!(!has(cx, "manage-categories"));
    click_and_settle(cx, window, "mapping.title");
    client.test_answer(rules_read(), rules(false));
    cx.run_until_parked();
    assert!(has(cx, "today-ranking-panel"));
    client.test_answer(icon_read(), icons());
    cx.run_until_parked();
    assert!(has(cx, "manage-categories"));
    click_and_settle(cx, window, "dashboard.title");
    click_and_settle(cx, window, "mapping.title");
    assert!(has(cx, "manage-categories"));
    let tool_position = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, _| win.find("manage-categories").bounds())
            .unwrap()
    };
    let before_refresh = tool_position(cx);
    client.test_reject(rules_read(), RequestError::Busy);
    cx.run_until_parked();
    assert!(has(cx, "manage-categories") && has(cx, "retry"));
    assert_eq!(tool_position(cx), before_refresh);
    click_and_settle(cx, window, "retry");
    client.test_answer(rules_read(), rules(false));
    cx.run_until_parked();
    client.test_answer(icon_read(), icons());
    cx.run_until_parked();
    assert!(has(cx, "manage-categories") && !has(cx, "retry"));

    click_and_settle(cx, window, "title-policy");
    click_and_settle(cx, window, "close");
    assert!(has(cx, "discard-edits"));
    click_and_settle(cx, window, "save-before-switch");
    client.test_reject(
        request(&requests, |r| matches!(r, WindowRequest::SaveRules(..))),
        RequestError::Busy,
    );
    cx.run_until_parked();
    assert!(!has(cx, "discard-edits"));
    click_and_settle(cx, window, "data.title");
    assert!(has(cx, "save-before-switch"));
    click_and_settle(cx, window, "save-before-switch");
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::SaveRules(..))),
        Reply::Done,
    );
    cx.run_until_parked();
    for _ in 0..2 {
        let id = request(&requests, |r| matches!(r, WindowRequest::Trends(..)));
        client.test_answer(
            id,
            Reply::Trends(patina_activity_model::Trends {
                days: vec![],
                series: vec![],
                earliest: None,
            }),
        );
    }
    cx.run_until_parked();
    assert!(has(cx, "open-range"));
}

#[gpui_kit::test]
fn classification_favicon_replacements_appear_on_refresh_without_switching(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, view) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            cx.new(|cx| Classification::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    let switch = |cx: &mut TestAppContext, index: usize| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.within("classification-object-mode")
                .click(("segment", index), cx);
        })
        .unwrap();
        cx.run_until_parked();
        client.test_answer(
            request(&requests, |r| {
                matches!(r, WindowRequest::ClassificationMode(_))
            }),
            Reply::Done,
        );
    };
    cx.run_until_parked();
    let slow = "data:image/png;base64,delayed";
    let catalog = |web| {
        let Reply::Rules(mut rules) = rules(web) else {
            unreachable!()
        };
        rules.websites.domains.insert("retry.example".into());
        rules
            .websites
            .favicons
            .insert("retry.example".into(), slow.into());
        if web {
            rules.websites.favicons.insert(
                "slow.example".into(),
                format!("data:image/png;base64,{PNG}"),
            );
        }
        Reply::Rules(rules)
    };
    let retry = |cx: &mut TestAppContext| {
        cx.update(|cx| view.update(cx, |p, _| p.cache.sites.pending(slow)))
    };
    let first = retry(cx);
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Rules)),
        catalog(false),
    );
    cx.run_until_parked();
    cx.update(|cx| assert!(!view.read(cx).ready_to_present()));
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
        icons(),
    );
    cx.run_until_parked();
    let app = cx.update(|cx| view.read(cx).icons["Editor.EXE"].clone().unwrap());
    assert!(app.prepared().unwrap().pixels.as_bytes(0).is_some());
    switch(cx, 1);
    cx.update(|cx| assert!(!view.read(cx).web));
    switch(cx, 0);
    cx.run_until_parked();
    cx.update(|cx| assert!(!view.read(cx).web));
    switch(cx, 1);
    first.send(None).ok().unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let page = view.read(cx);
        assert!(page.web && page.icons[slow].is_none());
        assert!(page.icons["https://slow.example/icon.png"].is_none());
        assert!(
            page.icons.values().flatten().any(|i| i
                .prepared()
                .unwrap()
                .pixels
                .as_bytes(0)
                .is_some())
        );
    });
    assert!(retry(cx).send(Some(app.clone())).is_ok());
    cx.update(|cx| assert!(view.read(cx).icons[slow].is_none()));
    cx.update(|cx| view.update(cx, |p, cx| p.reload(cx)));
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Rules)),
        catalog(true),
    );
    cx.run_until_parked();
    cx.update(|cx| {
        let page = view.read(cx);
        assert!(page.icons[slow].is_some());
        assert!(!page.icons.contains_key("https://slow.example/icon.png"));
        let source = &page.rules.as_ref().unwrap().websites.favicons["slow.example"];
        assert!(page.icons[source].is_some());
    });
    switch(cx, 0);
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
        icons(),
    );
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(Arc::ptr_eq(
            &view.read(cx).icons["Editor.EXE"]
                .as_ref()
                .unwrap()
                .prepared()
                .unwrap()
                .pixels,
            &app.prepared().unwrap().pixels
        ))
    });
    switch(cx, 1);
    cx.update(|cx| {
        assert!(Arc::ptr_eq(
            &view.read(cx).icons[slow]
                .as_ref()
                .unwrap()
                .prepared()
                .unwrap()
                .pixels,
            &app.prepared().unwrap().pixels
        ))
    });
}

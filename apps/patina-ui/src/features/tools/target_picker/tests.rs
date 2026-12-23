use super::{ClassificationRules, Client, PickerEvent, TargetPicker};
use gpui_kit::{
    Context, Entity, TestAppContext, Window, WindowOptions, div, prelude::*, px, size,
    test::TestWindowExt,
};
use patina_activity_model::AppRule;
use patina_desktop_protocol::{FromWindow, Reply, WindowRequest};
use std::{cell::RefCell, rc::Rc};

struct Form(Entity<TargetPicker>);

impl Render for Form {
    fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let viewport = win.viewport_size();
        let y = if viewport.width < px(700.) {
            viewport.height - px(54.)
        } else {
            px(48.)
        };
        div().size_full().relative().child(
            div()
                .absolute()
                .top(y)
                .left(viewport.width * 0.25)
                .w(px(240.))
                .child(self.0.clone()),
        )
    }
}

#[gpui_kit::test]
fn filtered_reminder_targets_require_a_catalog_entry_and_stay_anchored(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let picked = Rc::new(RefCell::new(Vec::new()));
    let (window, picker) = cx.update(|cx| {
        let (window, form) = gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
            let picker =
                cx.new(|cx| TargetPicker::new(client.clone(), "Target".into(), None, win, cx));
            cx.new(|_| Form(picker))
        })
        .unwrap();
        let picker = form.read(cx).0.clone();
        let changes = picked.clone();
        cx.subscribe(&picker, move |_, event: &PickerEvent, _| {
            if let PickerEvent::Choose(target) = event {
                changes.borrow_mut().push(target.value.clone());
            }
        })
        .detach();
        (window, picker)
    });
    cx.run_until_parked();
    let request = requests
        .try_iter()
        .find_map(|event| match event {
            FromWindow::Request(id, req) if matches!(*req, WindowRequest::Rules) => Some(id),
            _ => None,
        })
        .expect("catalog request");
    let make_app = |name: &str, track| AppRule {
        exe: format!("{name}.exe"),
        name: name.into(),
        original_name: Some(name.into()),
        category: "other".into(),
        color: String::new(),
        track,
        titles: false,
        original: None,
    };
    let mut rules = ClassificationRules {
        apps: vec![
            make_app("Editor", true),
            make_app("EditorTwo", true),
            make_app("Excluded", false),
        ],
        categories: vec![],
        app_links: Default::default(),
        category_colors: Default::default(),
        category_default_colors: Default::default(),
        category_color_overrides: Default::default(),
        websites: Default::default(),
        titles_enabled: false,
        web_enabled: true,
        web_mode: false,
    };
    let domain = "old.example";
    rules.websites.domains.insert(domain.into());
    rules.websites.totals.insert(domain.into(), 60000);
    rules
        .websites
        .favicons
        .insert(domain.into(), "https://old.example/icon".into());
    let member = "docs.example.org";
    let png = crate::test_support::fixtures::RANKING_ICON_PNG;
    for (domain, total, icon) in [
        (member, 90_000, "https://docs.example.org/icon".into()),
        (
            "www.example.org",
            1_000,
            format!("data:image/png;base64,{png}"),
        ),
    ] {
        rules.websites.domains.insert(domain.into());
        rules.websites.totals.insert(domain.into(), total);
        rules.websites.favicons.insert(domain.into(), icon);
    }
    client.test_answer(request, Reply::Rules(rules));
    cx.run_until_parked();
    let search = |query: &str, cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.press("ctrl-a", cx);
            win.input(query, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    for query in ["no-often-seen-app", "excluded", " "] {
        search(query, cx);
        cx.update_window(window, |_, win, cx| win.press("enter", cx))
            .unwrap();
        cx.run_until_parked();
        assert!(picked.borrow().is_empty(), "{query:?}");
    }
    search(domain, cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.find(("target-option", 0usize));
        assert!(picker.read(cx).site_read.is_none());
        assert!(win.try_find("target-icon").is_none());
    })
    .unwrap();
    search(member, cx);
    cx.update_window(window, |_, win, cx| win.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.within(("target-option", 0usize)).find("target-icon");
        let picker = picker.read(cx);
        assert_eq!(picker.options[picker.filtered[0]].target.value, member);
    })
    .unwrap();
    search("EdItOr", cx);
    for (width, height) in [(900., 700.), (540., 380.), (1100., 800.)] {
        cx.simulate_window_resize(window, size(px(width), px(height)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| win.render_frame(cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let menu = win.find("activity-targets").bounds();
            let field = win.find("activity-target-editor").bounds();
            assert_eq!(menu.left(), field.left());
            assert_eq!(menu.right(), field.right());
            assert!(menu.top() >= px(0.) && menu.bottom() <= px(height));
            let distance = if width < 700. {
                field.top() - menu.bottom()
            } else {
                menu.top() - field.bottom()
            };
            assert!(
                (distance - px(4.)).abs() <= px(1.),
                "{width}×{height}: field={field:?} menu={menu:?}"
            );
        })
        .unwrap();
    }
    cx.update_window(window, |_, win, cx| {
        win.click(("target-option", 1usize), cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(*picked.borrow(), ["EditorTwo.exe"]);
}

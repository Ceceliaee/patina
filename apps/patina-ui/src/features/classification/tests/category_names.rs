use super::*;

#[gpui_kit::test]
fn fullscreen_limits_long_category_labels_without_changing_the_selection(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = open_catalog(cx, &client);
    cx.simulate_window_resize(window, size(px(1920.), px(1080.)));
    cx.update_window(window, |_, win, _| win.toggle_fullscreen())
        .unwrap();
    cx.run_until_parked();
    let Reply::Rules(mut data) = rules(false) else {
        unreachable!()
    };
    let name = "Engineering ".repeat(6);
    data.categories[0].1 = name.clone();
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
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let trigger = win.find("classify").bounds();
        assert_eq!(trigger.size.width, px(204.));
        assert_eq!(win.find("classify").value(), Some(name.as_str()));
        win.click("classify", cx);
        let menu = win.find("options").bounds();
        assert_eq!(menu.size.width, px(408.));
        assert_eq!(menu.top() - trigger.bottom(), px(5.));
        win.press("escape", cx);
        win.toggle_fullscreen();
        win.render_frame(cx);
        assert!(win.find("classify").bounds().size.width > trigger.size.width);
        assert_eq!(win.find("classify").value(), Some(name.as_str()));
    })
    .unwrap();
}

#[gpui_kit::test]
fn renaming_a_category_submits_the_full_label_under_the_existing_id(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    cx.update_window(window, |_, win, cx| win.click("mapping.title", cx))
        .unwrap();
    cx.run_until_parked();
    let Reply::Rules(mut data) = rules(false) else {
        unreachable!()
    };
    data.apps.clear();
    data.categories.push(("office".into(), "Office".into()));
    client.test_answer(
        request(&requests, |r| matches!(r, WindowRequest::Rules)),
        Reply::Rules(data),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("manage-categories", cx);
        for (name, valid) in [
            ("🧭".repeat(40) + "文", false),
            ("🧭".repeat(40), true),
            ("工程研究工作".into(), true),
        ] {
            win.render_frame(cx);
            win.within("office").click("rename", cx);
            win.press("ctrl-a", cx);
            win.input(&name, cx);
            win.render_frame(cx);
            assert_eq!(win.find("accept-category").disabled() == Some(true), !valid);
            if valid {
                win.click("accept-category", cx);
                win.render_frame(cx);
                assert!(
                    win.within("office")
                        .find("rename")
                        .label()
                        .unwrap()
                        .contains(&name)
                );
            } else {
                win.click("cancel-category-name", cx);
            }
        }
        win.click("close-categories", cx);
        win.click("save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    request(&requests, |r| {
        matches!(r, WindowRequest::SaveRules(apps, _, links, changes)
        if apps.is_empty() && links.is_empty() && changes.len() == 1
        && changes[0].id == "office" && changes[0].previous.as_deref() == Some("Office")
        && changes[0].label == "工程研究工作" && changes[0].replacement.is_none())
    });
}

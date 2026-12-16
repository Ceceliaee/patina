use super::*;
use crate::features::data::DataPage;
use crate::test_support::assert_popover_scroll_limits;
use gpui_kit::{ScrollDelta, point, size};
use patina_activity_model::ClassificationRules;

#[gpui_kit::test]
fn data_popovers_stop_at_scroll_limits(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, window) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            let page = cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx));
            cx.new(|_| PageWindow(page))
        })
        .unwrap()
    });
    let page = cx.update(|cx| window.read(cx).0.clone());
    cx.run_until_parked();
    for id in reads(&client, &requests) {
        client.test_answer(id, trends("Editor"));
    }
    cx.run_until_parked();
    click_and_settle(cx, handle, "open-range");
    cx.simulate_window_resize(handle, size(px(800.), px(240.)));
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_popover_scroll_limits(
            win,
            cx,
            "data-range-picker",
            "data-range-scroll",
            "range-prev-month",
            "cancel-range",
        );
        assert!(page.read(cx).range_picker.is_none());

        let background = |win: &gpui_kit::Window| win.find("data-overview").bounds();
        win.scroll(
            "data-overview-scroll",
            ScrollDelta::Pixels(point(px(0.), px(2000.))),
            cx,
        );
        let initial = background(win);
        win.scroll(
            "data-overview-scroll",
            ScrollDelta::Pixels(point(px(0.), px(-36.))),
            cx,
        );
        let scrolled = background(win);
        assert!(
            scrolled.top() < initial.top(),
            "{initial:?} -> {scrolled:?}; {:?}",
            win.find("data-overview-scroll").bounds()
        );
        page.update(cx, |data, cx| {
            data.open_quick_edit(
                "editor".into(),
                "Editor".into(),
                false,
                point(px(320.), px(88.)),
                win,
                cx,
            );
        });
        win.render_frame(cx);
        let short_menu = win.find("quick-category").bounds();
        for delta in [300., -300.] {
            win.scroll(
                "quick-edit-scroll",
                ScrollDelta::Pixels(point(px(0.), px(delta))),
                cx,
            );
            assert_eq!(background(win), scrolled);
            assert_eq!(win.find("quick-category").bounds(), short_menu);
        }
    })
    .unwrap();
    cx.run_until_parked();
    let request = requests
        .try_iter()
        .find_map(|message| match message {
            FromWindow::Request(id, request) if matches!(*request, WindowRequest::Rules) => {
                Some(id)
            }
            _ => None,
        })
        .unwrap();
    client.test_answer(
        request,
        Reply::Rules(ClassificationRules {
            websites: Default::default(),
            categories: (0..24)
                .map(|i| (i.to_string(), format!("Category {i}")))
                .collect(),
            web_enabled: true,
            web_mode: false,
            titles_enabled: true,
            apps: vec![],
            app_links: Default::default(),
            category_default_colors: Default::default(),
            category_colors: Default::default(),
            category_color_overrides: Default::default(),
        }),
    );
    cx.run_until_parked();
    click_and_settle(cx, handle, "quick-category");
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        assert_popover_scroll_limits(
            win,
            cx,
            "quick-edit",
            "quick-edit-scroll",
            "quick-category-0",
            "close-quick-edit",
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(page.read(cx).quick_edit.is_none()));
}

#[gpui_kit::test]
fn trend_row_context_menu_restores_its_keyboard_trigger(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
    answer_empty_today(cx, &client, &requests);
    click_and_settle(cx, handle, "data.title");
    for id in reads(&client, &requests) {
        client.test_answer(id, trends("Editor"));
    }
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        win.within("data-view").click(("segment", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    let focus = cx
        .update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.click("series-Editor", cx);
            win.focused(cx).unwrap()
        })
        .unwrap();
    for key in ["menu", "shift-f10"] {
        cx.update_window(handle, |_, win, cx| win.press(key, cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.find("quick-edit");
            win.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("quick-edit").is_none());
            assert!(focus.is_focused(win));
        })
        .unwrap();
    }
    cx.update_window(handle, |_, win, cx| {
        win.right_click("series-Editor", cx);
        win.render_frame(cx);
        win.find("quick-edit");
    })
    .unwrap();
}

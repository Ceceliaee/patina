use super::*;
use gpui_kit::{ScrollDelta, point, size};

#[gpui_kit::test]
fn wheel_moves_only_overflowing_categories_and_keeps_the_menu_frame_in_place(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    for (count, window_height) in [(10usize, 720.), (24, 720.), (24, 350.)] {
        let (client, requests) = Client::test_connection();
        let (handle, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        cx.simulate_window_resize(handle, size(px(1080.), px(window_height)));
        cx.run_until_parked();
        let mut data = today_summary();
        for i in 1..16 {
            data.apps.push(AppUsage {
                key: format!("editor-{i}.exe"),
                ..today_summary().apps.pop().unwrap()
            });
        }
        data.category_choices = (0..count)
            .map(|i| (format!("category-{i}"), format!("Category {i}")))
            .collect();
        let read = next_request(&requests, |r| matches!(r, WindowRequest::Today));
        client.test_answer(read, Reply::Today(data));
        cx.run_until_parked();
        let icons = next_request(&requests, |r| matches!(r, WindowRequest::Icons(_)));
        client.test_answer(icons, Reply::Icons(vec![]));
        cx.run_until_parked();

        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let app_bounds = win.find("app-editor.exe").bounds();
            win.right_click("app-editor.exe", cx);
            win.hover("category-menu", cx);
            win.render_frame(cx);
            let frame = win.find("app-category-menu").bounds();
            assert!(frame.top() >= px(8.) && frame.bottom() <= px(window_height - 8.));
            let first = win.find(("category", 0usize)).bounds();
            assert_eq!(
                win.within("app-category-menu").find("menu-frame").bounds(),
                frame
            );
            let delta = |dy| ScrollDelta::Pixels(point(px(0.), px(dy)));
            for dy in [1000., -1000., -1000., 1000.] {
                win.scroll("app-category-menu", delta(dy), cx);
                assert_eq!(win.find("app-category-menu").bounds(), frame);
                assert_eq!(win.find("app-editor.exe").bounds(), app_bounds);
                if count == 10 || dy > 0. {
                    assert_eq!(win.find(("category", 0usize)).bounds(), first);
                } else {
                    let last = win.find(("category", count - 1)).bounds();
                    assert_eq!(
                        last.bottom(),
                        frame.bottom() - px(quietpro::MENU_FRAME_INSET)
                    );
                }
                assert_eq!(
                    win.within("app-category-menu").find("menu-frame").bounds(),
                    frame
                );
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn retry_after_refresh_only_writes_the_original_unchanged_category(cx: &mut TestAppContext) {
    use patina_activity_model::AppEdit;
    cx.update(gpui_kit::init);
    for current in ["other", "changed", "work"] {
        let (client, requests) = Client::test_connection();
        let (window, _) = cx.update(|cx| MainWindow::open(cx, client.clone()).unwrap());
        let summary = |category: &str| {
            let mut data = today_summary();
            data.apps[0].category = category.into();
            data.category_choices = vec![("work".into(), "Work".into())];
            Reply::Today(data)
        };
        let answer_today = |cx: &mut TestAppContext, category: &str| {
            cx.run_until_parked();
            let id = next_request(&requests, |r| matches!(r, WindowRequest::Today));
            client.test_answer(id, summary(category));
            cx.run_until_parked();
            let id = next_request(&requests, |r| matches!(r, WindowRequest::Icons(_)));
            client.test_answer(id, Reply::Icons(vec![]));
            cx.run_until_parked();
        };
        let writes = || {
            requests
                .try_iter()
                .filter_map(|m| match m {
                    FromWindow::Request(id, r) => match *r {
                        WindowRequest::Edit(app, AppEdit::Category(category)) => {
                            assert_eq!(app, "editor.exe");
                            assert_eq!(category, "work");
                            Some(id)
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        answer_today(cx, "other");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.right_click("app-editor.exe", cx);
            win.hover("category-menu", cx);
            win.render_frame(cx);
            win.click(("category", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        let submitted = writes();
        assert_eq!(submitted.len(), 1);
        client.test_reject(submitted[0], RequestError::Busy);
        answer_today(cx, "other");
        click_and_settle(cx, window, "retry");
        let pending = next_request(&requests, |r| matches!(r, WindowRequest::Today));
        assert!(writes().is_empty());
        client.test_answer(pending, summary(current));
        cx.run_until_parked();
        if current == "other" {
            let retried = writes();
            assert_eq!(retried.len(), 1);
            client.test_answer(retried[0], Reply::Done);
            answer_today(cx, "work");
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("retry").is_none());
            assert_eq!(
                win.try_find("cancel-category-retry").is_some(),
                current == "changed"
            );
        })
        .unwrap();
        assert!(writes().is_empty());
    }
}

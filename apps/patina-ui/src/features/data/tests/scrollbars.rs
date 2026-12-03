use super::{
    super::{DataPage, DataView, MainNavigation},
    *,
};
use gpui_kit::{Role, ScrollDelta, point};

#[gpui_kit::test]
fn data_scrollbars_drive_virtual_rows_inside_each_panel(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for view in [DataView::Titles, DataView::Detail] {
        let titles = view == DataView::Titles;
        let (client, requests) = Client::test_connection();
        client.navigation.set(MainNavigation {
            data_view: view,
            ..Default::default()
        });
        let (handle, _) = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |win, cx| {
                let page = cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx));
                cx.new(|_| PageWindow(page))
            })
            .unwrap()
        });
        cx.simulate_window_resize(handle, gpui_kit::size(px(960.), px(560.)));
        cx.run_until_parked();
        if titles {
            client.test_answer(
                title_usage::next_title_read(&requests),
                title_usage::title_report(80),
            );
        }
        for _ in 0..3 {
            cx.run_until_parked();
            for id in reads(&client, &requests) {
                let Reply::Trends(mut data) = trends("App") else {
                    unreachable!()
                };
                data.series = (0..80)
                    .map(|i| Series {
                        key: format!("app{i:02}"),
                        name: format!("App {i:02}"),
                        daily: [(0, 60_000)].into(),
                        color: 0x4285aa,
                        custom_color: None,
                        favicon: None,
                    })
                    .collect();
                client.test_answer(id, Reply::Trends(data));
            }
        }
        let (bar, search, fixed, query) = if titles {
            (
                "title-rows-scrollbar",
                "title-search",
                "usage-title-headings",
                "Document 0039",
            )
        } else {
            (
                "trend-rows-scrollbar",
                "trend-search",
                "destination-heading",
                "App 79",
            )
        };
        let row = |i: usize| -> gpui_kit::ElementId {
            if titles {
                ("usage-title", i).into()
            } else {
                SharedString::from(format!("series-app{i:02}")).into()
            }
        };
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            win.hover(bar, cx);
            let gutter = win.find(bar).bounds();
            let fixed_bounds = win.find(fixed).bounds();
            let search_bounds = win.find(search).bounds();
            let first = win.find(row(0)).bounds();
            assert_eq!(win.find(bar).role(), Some(Role::ScrollBar));
            assert_eq!(gutter.size.width, px(16.));
            assert!((gutter.left() - first.right()).abs() <= px(1.));
            assert!(gutter.top() >= search_bounds.bottom());
            if titles {
                assert_eq!(gutter.top(), fixed_bounds.bottom());
                assert_eq!(first.right(), fixed_bounds.right());
            } else {
                assert_eq!(gutter.left(), search_bounds.right());
                assert_eq!(gutter.bottom(), win.find("trend-objects").bounds().bottom());
                assert!(
                    win.find("data-destination").bounds().bottom()
                        > win.find("data-detail-scroll").bounds().bottom()
                );
                win.scroll(row(0), ScrollDelta::Pixels(point(px(0.), px(-44.))), cx);
                assert_eq!(win.find(row(1)).bounds().top(), first.top());
                assert_eq!(win.find(fixed).bounds(), fixed_bounds);
            }
            win.scroll(bar, ScrollDelta::Pixels(point(px(0.), px(-8000.))), cx);
            assert!(win.try_find(row(0)).is_none());
            let last = win.find(row(79)).bounds();
            assert_eq!(last.right(), first.right());
            if titles {
                assert_eq!(last.bottom() + px(1.), gutter.bottom());
            } else {
                assert_eq!(last.bottom(), gutter.bottom());
            }
            assert_eq!(win.find(bar).bounds(), gutter);
            assert_eq!(win.find(fixed).bounds(), fixed_bounds);
            assert_eq!(win.find(search).bounds(), search_bounds);

            win.within(search).click("input-state", cx);
            win.input(query, cx);
            win.render_frame(cx);
            win.render_frame(cx);
            assert!(win.try_find(row(79)).is_some());
            assert_ne!(win.find(bar).role(), Some(Role::ScrollBar));
            assert_eq!(win.find(row(79)).bounds().right(), first.right());
            win.remove_window();
        })
        .unwrap();
    }
}

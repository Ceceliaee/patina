use super::*;

const PICKER: &str = "history-web-browser";
const DATE: i64 = 86_400_000;

fn website_day() -> patina_activity_model::HistoryDay {
    let mut day = history_day(DATE);
    day.apps = vec![
        ("docs.test".into(), "Documentation".into(), 240_000),
        ("news.test".into(), "News".into(), 90_000),
        ("mail.test".into(), "Mail".into(), 30_000),
    ];
    day.browser_sites.insert(
        "chrome.exe".into(),
        vec![("docs.test".into(), 210_000), ("mail.test".into(), 30_000)],
    );
    day.browser_sites.insert(
        "msedge.exe".into(),
        vec![("news.test".into(), 90_000), ("docs.test".into(), 30_000)],
    );
    day
}

#[gpui_kit::test]
fn browser_picker_only_filters_web_distribution_and_resets_on_day_change(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    let (window, history) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| {
                let mut page = History::unstarted(client, DATE, None, false, cx);
                let mut day = history_day(DATE);
                day.apps = vec![("msedge.exe".into(), "Edge".into(), 120_000)];
                page.data = Some(day.into());
                page.web_data = Some(website_day().into());
                page.modes_ready = true;
                page.apply_modes([2, 2], true);
                page
            })
        })
        .unwrap()
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let first = win
            .within("distribution-mode")
            .find(("segment", 0usize))
            .bounds();
        assert!(win.find(PICKER).bounds().right() <= first.left());
        assert!(win.try_find("open-history-mail.test").is_some());
    })
    .unwrap();
    click_and_settle(cx, window, PICKER);
    click_and_settle(cx, window, ("option", 2usize));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find(PICKER).value(), Some("Edge"));
        assert!(win.try_find("open-history-mail.test").is_none());
        let news = win.find("open-history-news.test").bounds();
        assert!(news.bottom() <= win.find("open-history-docs.test").bounds().top());
        assert_eq!(
            win.within("dist-news.test").find("value").value(),
            Some("1m ･ 75%")
        );
        let page = history.read(cx);
        assert_eq!(page.filtered_websites().unwrap()[1].1, "Documentation");
        assert_eq!(page.timeline_data().unwrap().apps.len(), 3);
        assert_eq!(page.data.as_ref().unwrap().apps.len(), 1);
    })
    .unwrap();
    assert!(
        !requests
            .try_iter()
            .any(|msg| matches!(msg, FromWindow::Request(..)))
    );
    click_and_settle(cx, window, PICKER);
    click_and_settle(cx, window, ("option", 0usize));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("open-history-mail.test").is_some());
        assert_eq!(
            win.within("dist-docs.test").find("value").value(),
            Some("4m ･ 67%")
        );
        win.within("distribution-mode")
            .click(("segment", 0usize), cx);
        win.render_frame(cx);
        assert!(win.try_find(PICKER).is_none());
        win.within("distribution-mode")
            .click(("segment", 2usize), cx);
    })
    .unwrap();
    click_and_settle(cx, window, PICKER);
    click_and_settle(cx, window, ("option", 1usize));
    click_and_settle(cx, window, "prev-date");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(history.read(cx).web_browser.is_none());
        assert!(win.try_find(PICKER).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn browser_picker_disappears_when_the_day_loses_a_browser(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, _requests) = Client::test_connection();
    let (window, history) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| {
                let mut page = History::unstarted(client, DATE, None, false, cx);
                page.data = Some(history_day(DATE).into());
                page.modes_ready = true;
                page.apply_modes([2, 0], true);
                page.web_data = Some(website_day().into());
                page
            })
        })
        .unwrap()
    });
    click_and_settle(cx, window, PICKER);
    click_and_settle(cx, window, ("option", 1usize));
    cx.update_window(window, |_, win, cx| {
        history.update(cx, |page, cx| {
            assert_eq!(page.web_browser.as_deref(), Some("chrome.exe"));
            let mut day = website_day();
            day.browser_sites.remove("chrome.exe");
            page.reconcile_browser(&day);
            page.web_data = Some(day.into());
            cx.notify();
        });
        win.render_frame(cx);
        assert!(win.try_find(PICKER).is_none());
        assert!(history.read(cx).web_browser.is_none());
    })
    .unwrap();
}

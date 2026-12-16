use super::super::DetailLoad;
use super::*;
use crate::test_support::{
    fixtures::{RANKING_ICON_PNG, next_request},
    second_click,
};
use gpui_kit::{MouseButton, test::TestEventExt};
use std::time::Duration;

const DAY: i64 = 8 * 86_400_000;
const ICON: &str = "open-history-editor.exe";

fn editor_day() -> Reply {
    let mut day = history_day(DAY);
    day.apps
        .push(("editor.exe".into(), "Editor".into(), 60_000));
    day.records.push(HistoryRecord {
        key: "editor.exe".into(),
        name: "Editor".into(),
        category: "work".into(),
        start: DAY + 60_000,
        end: DAY + 120_000,
        group_id: 7,
        group_duration: 60_000,
        current: false,
        titles: vec![],
    });
    Reply::History(day)
}

fn open_distribution(
    cx: &mut TestAppContext,
) -> (
    gpui_kit::AnyWindowHandle,
    gpui_kit::Entity<History>,
    std::rc::Rc<Client>,
    Receiver<FromWindow>,
) {
    let (client, requests) = Client::test_connection();
    let (window, history) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| History::new(client.clone(), DAY, None, win, cx))
        })
        .unwrap()
    });
    client.test_answer(wait_for_day(cx, &client, &requests, DAY), editor_day());
    cx.run_until_parked();
    client.test_answer(
        next_request(&requests, |r| matches!(r, WindowRequest::Icons(_))),
        Reply::Icons(vec![("editor.exe".into(), RANKING_ICON_PNG.into())]),
    );
    cx.run_until_parked();
    (window, history, client, requests)
}

#[gpui_kit::test]
fn single_click_expires_without_opening_and_enter_opens_immediately(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, history, _client, _requests) = open_distribution(cx);
    click_and_settle(cx, window, ICON);
    assert!(cx.update(|cx| matches!(history.read(cx).detail_load, DetailLoad::Pressed { .. })));
    cx.executor()
        .advance_clock(crate::windows::double_click_interval());
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        assert!(matches!(history.read(cx).detail_load, DetailLoad::Idle));
        win.render_frame(cx);
        assert!(win.try_find("app-detail-popup").is_none());
        win.press("enter", cx);
        win.render_frame(cx);
        win.find("app-detail-popup");
    })
    .unwrap();
}

#[gpui_kit::test]
fn distribution_press_reuses_the_past_day_detail_only_while_on_that_day(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for change_day in [false, true] {
        let (window, history, client, requests) = open_distribution(cx);
        let next = |matches| next_request(&requests, matches);
        let position = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.hover(ICON, cx);
                let position = win.find(ICON).bounds().center();
                win.pointer_down(position, MouseButton::Left, cx);
                position
            })
            .unwrap();

        // All three requests must already be in flight before the first release.
        let modes = next(|r| matches!(r, WindowRequest::HistoryModes(None)));
        let zoom = next(|r| matches!(r, WindowRequest::DetailZoom(None)));
        let read = next(|r| {
            matches!(
                r,
                WindowRequest::History { day: DAY, app: Some(key), titles: true, web: false }
                    if key == "editor.exe"
            )
        });
        client.test_answer(modes, Reply::HistoryModes(([0; 2], false)));
        client.test_answer(zoom, Reply::Zoom(24.));
        if !change_day {
            client.test_answer(read, editor_day());
        }
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.pointer_up(position, MouseButton::Left, cx);
            win.render_frame(cx);
            assert!(win.try_find("app-detail-popup").is_none());
            second_click(win, position, cx);
            if change_day {
                assert!(win.try_find("app-detail-popup").is_none());
            } else {
                assert_eq!(win.find_all("app-detail-popup").len(), 1);
                win.find(("timeline-record", 7usize));
                assert_eq!(win.find("detail-app-usage").label(), Some("1 use ･ 1 min"));
            }
        })
        .unwrap();
        cx.run_until_parked();
        assert!(
            !requests
                .try_iter()
                .any(|m| matches!(m, FromWindow::Request(..))),
            "confirmation must not re-read the day or icon"
        );
        if change_day {
            cx.executor().advance_clock(Duration::from_millis(75));
            cx.run_until_parked();
            assert!(cx.update(|cx| history.read(cx).detail.is_none()));
            click_and_settle(cx, window, "prev-date");
            assert!(cx.update(|cx| history.read(cx).date < DAY));
            client.test_answer(read, editor_day());
        } else {
            click_and_settle(cx, window, "close-detail");
        }
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("app-detail-popup").is_none());
            win.remove_window();
        })
        .unwrap();
    }
}

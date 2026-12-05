use super::*;
use crate::features::data::{DataPage, DataView, MainNavigation};
use crate::features::page_controls::title_details::time_range;
use gpui_kit::{ScrollDelta, point};
use patina_activity_model::window_titles::TitleInterval;

fn intervals(minutes: &[i64]) -> Vec<TitleInterval> {
    minutes
        .iter()
        .map(|m| TitleInterval {
            start: m * 60_000,
            end: m * 60_000 + 10_000,
            duration: 10_000,
            source: "app0.exe".into(),
        })
        .collect()
}

fn report(minutes: &[i64], sample: i64, swap: bool) -> Reply {
    let Reply::TitleUsage(mut report) = title_report(2) else {
        unreachable!()
    };
    report.last_sample = Some(sample);
    let row = &mut report.rows[0];
    row.interval_count = 0;
    row.duration = 0;
    for span in intervals(minutes) {
        row.record_interval(&span.source, span.start, span.end, span.duration);
    }
    if swap {
        report.rows.swap(0, 1);
    }
    Reply::TitleUsage(report)
}

fn detail_read(requests: &Receiver<FromWindow>) -> u64 {
    let FromWindow::Request(id, request) = requests.try_recv().expect("expected detail read")
    else {
        panic!("expected request")
    };
    assert!(
        matches!(*request, WindowRequest::TitleIntervals { app, title, .. } if app == "app0.exe" && title == LONG_TITLE)
    );
    assert!(requests.try_recv().is_err());
    id
}

#[gpui_kit::test]
fn live_refresh_keeps_the_visible_interval_and_reads_only_changed_details(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (client, requests) = Client::test_connection();
    client.navigation.set(MainNavigation {
        data_view: DataView::Titles,
        ..Default::default()
    });
    let (window, page) = cx.update(|cx| {
        gpui_kit::open_window(Default::default(), cx, |win, cx| {
            cx.new(|cx| DataPage::new(client.clone(), Default::default(), win, cx))
        })
        .unwrap()
    });
    let mut minutes: Vec<_> = (1..=25).rev().collect();
    cx.run_until_parked();
    client.test_answer(next_title_read(&requests), report(&minutes, 1, false));
    cx.run_until_parked();
    assert!(reads(&client, &requests).is_empty());
    cx.run_until_parked();
    click_and_settle(cx, window, ("usage-title-toggle", 0usize));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("usage-title-details").is_none());
        assert_eq!(
            win.find(("usage-title-toggle", 0usize)).expanded(),
            Some(true)
        );
    })
    .unwrap();
    client.test_answer(
        detail_read(&requests),
        Reply::TitleIntervals(intervals(&minutes)),
    );
    cx.run_until_parked();

    let refresh = |cx: &mut TestAppContext, reply| {
        cx.update(|cx| page.update(cx, |p, cx| p.refresh(cx)));
        cx.run_until_parked();
        client.test_answer(next_title_read(&requests), reply);
        cx.run_until_parked();
    };
    let anchor_label = SharedString::from(time_range(
        minutes[8] * 60_000,
        minutes[8] * 60_000 + 10_000,
    ));
    let anchor_y = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let popup = win.find("usage-title-details").bounds();
            win.within("usage-title-details")
                .find(anchor_label.clone())
                .bounds()
                .top()
                - popup.top()
        })
        .unwrap()
    };
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.scroll(
            SharedString::from(time_range(
                minutes[2] * 60_000,
                minutes[2] * 60_000 + 10_000,
            )),
            ScrollDelta::Pixels(point(px(0.), px(-355.))),
            cx,
        );
    })
    .unwrap();
    let y = anchor_y(cx);

    refresh(cx, report(&minutes, 2, true));
    assert!(
        requests.try_recv().is_err(),
        "other rows and a new sample do not invalidate this detail"
    );
    assert_eq!(anchor_y(cx), y);

    minutes.insert(0, 26);
    refresh(cx, report(&minutes, 3, true));
    let pending = detail_read(&requests);
    assert_eq!(anchor_y(cx), y);
    refresh(cx, report(&minutes, 4, false));
    assert!(requests.try_recv().is_err(), "a read is already in flight");
    client.test_reject(pending, RequestError::Busy);
    cx.run_until_parked();
    assert_eq!(anchor_y(cx), y);
    refresh(cx, report(&minutes, 5, false));
    client.test_answer(
        detail_read(&requests),
        Reply::TitleIntervals(intervals(&minutes)),
    );
    cx.run_until_parked();
    assert_eq!(
        anchor_y(cx),
        y,
        "prepending a visit moved the reading position"
    );

    // Same total and count, different boundaries. A newer report arrives during this read.
    minutes[0] = 27;
    refresh(cx, report(&minutes, 6, false));
    let pending = detail_read(&requests);
    let older = intervals(&minutes);
    minutes[0] = 28;
    refresh(cx, report(&minutes, 7, true));
    assert!(requests.try_recv().is_err());
    client.test_answer(pending, Reply::TitleIntervals(older));
    cx.run_until_parked();
    assert_eq!(anchor_y(cx), y);
    client.test_answer(
        detail_read(&requests),
        Reply::TitleIntervals(intervals(&minutes)),
    );
    cx.run_until_parked();
    assert_eq!(anchor_y(cx), y);
    refresh(cx, report(&minutes, 8, true));
    assert!(requests.try_recv().is_err());
}

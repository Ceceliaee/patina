use crate::client::Client;
use gpui_kit::TestAppContext;
use patina_activity_model::{AppUsage, DaySummary, HistoryDay};
use patina_desktop_protocol::{FromWindow, Reply, WindowRequest};
use std::sync::mpsc::Receiver;

// A 24 px ranking icon with solid blue and pink halves.
pub(crate) const RANKING_ICON_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAABgAAAAYCAIAAABvFaqvAAAAJElEQVR42mNQCeohiG4ZthBEDKMGjRo0atCoQaMGjRo08AYBAJBi4z865p/OAAAAAElFTkSuQmCC";

pub(crate) fn next_request(
    requests: &Receiver<FromWindow>,
    matches: fn(&WindowRequest) -> bool,
) -> u64 {
    requests
        .try_iter()
        .find_map(|msg| match msg {
            FromWindow::Request(id, req) if matches(&req) => Some(id),
            _ => None,
        })
        .expect("expected page request")
}

pub(crate) fn today_summary() -> DaySummary {
    let tomorrow = chrono::Local::now().date_naive().succ_opt().unwrap();
    let end = tomorrow
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_local_timezone(chrono::Local)
        .earliest()
        .unwrap()
        .timestamp_millis();
    let mut hourly_duration_ms = [0; 24];
    hourly_duration_ms[12] = 60_000;
    DaySummary {
        day_end_ms: end,
        apps: vec![AppUsage {
            key: "editor.exe".into(),
            name: "Editor".into(),
            category: "other".into(),
            color: 0x4285aa,
            custom_color: None,
            anonymous: false,
            hourly_duration_ms,
            duration_ms: 60_000,
        }],
        categories: vec![patina_activity_model::views::today::CategoryUsage {
            id: "other".into(),
            label: "Other".into(),
            color: 0x4285aa,
            hourly_duration_ms,
            duration_ms: 60_000,
        }],
        category_choices: vec![],
        total_duration_ms: 60_000,
        yesterday_duration_ms: 0,
        refresh_seconds: 60,
    }
}

pub(crate) fn answer_empty_today(
    cx: &mut TestAppContext,
    client: &Client,
    requests: &Receiver<FromWindow>,
) {
    cx.run_until_parked();
    let id = next_request(requests, |r| matches!(r, WindowRequest::Today));
    let mut empty = today_summary();
    empty.apps.clear();
    empty.categories.clear();
    empty.total_duration_ms = 0;
    client.test_answer(id, Reply::Today(empty));
    cx.run_until_parked();
}

pub(crate) fn history_day(start: i64) -> HistoryDay {
    HistoryDay {
        start,
        end: start + 86_400_000,
        apps: vec![],
        records: vec![],
        minimum_seconds: 0,
        timeline_merge_gap_ms: 0,
        colors: Default::default(),
        category_colors: Default::default(),
        browser_sites: Default::default(),
        category_segments: Default::default(),
        custom_colors: Default::default(),
        favicons: Default::default(),
        hours: [0; 24],
        category_hours: Default::default(),
        categories: vec![],
    }
}

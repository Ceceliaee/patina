use super::timeline::{merge_gap_ms, session_spans, SessionGroups, TimelineApp};
use crate::data::repositories::{
    classification_settings::load_classification_snapshot_in_tx,
    sessions::read::{load_history_range_in_tx, HistorySessionRow, TitleSampleRow},
};
use crate::domain::{
    activity_read_model::ANONYMOUS_ACTIVITY_KEY,
    classification::{canonical_exe, ClassificationSnapshot},
    window_titles::{GroupTitles, TitleInterval, TitleNames, TitleReport, TitleUsage},
};
use crate::platform::clock::{local_day_range_at, unix_timestamp_millis_i64};
use std::collections::{BTreeMap, HashMap};

pub(super) fn samples_by_session(rows: Vec<TitleSampleRow>) -> HashMap<i64, Vec<TitleSampleRow>> {
    let mut samples = HashMap::<_, Vec<_>>::new();
    for row in rows {
        samples.entry(row.session_id).or_default().push(row);
    }
    samples
}

pub(super) fn names(
    mapping: &ClassificationSnapshot,
    row: &HistorySessionRow,
    local: &BTreeMap<String, Vec<String>>,
) -> TitleNames {
    let key = canonical_exe(&row.exe_name);
    let aliases = if row.origin == "native" {
        local
            .get(&key.to_lowercase())
            .map(Vec::as_slice)
            .unwrap_or_default()
    } else {
        &[]
    };
    TitleNames::with_aliases(
        &row.exe_name,
        &row.app_name,
        mapping.app_appearance(&key).0,
        aliases,
    )
}

pub(super) fn visit_titles(
    row: &HistorySessionRow,
    samples: &HashMap<i64, Vec<TitleSampleRow>>,
    names: &TitleNames,
    lo: i64,
    hi: i64,
    mut visit: impl FnMut(i64, i64, &str),
) {
    if row.origin == "import_exact" {
        if let Some(title) = names.visible(&row.window_title) {
            visit(lo, hi, title);
        }
    } else if let Some(items) = samples.get(&row.id) {
        let first = items
            .partition_point(|item| item.start_time <= lo)
            .saturating_sub(1);
        for i in first..items.len() {
            let item = &items[i];
            if item.start_time >= hi {
                break;
            }
            let a = lo.max(item.start_time);
            let next = items.get(i + 1).map_or(hi, |s| s.start_time);
            let b = hi.min(next).min(item.end_time.unwrap_or(hi));
            if b > a {
                if let Some(title) = names.visible(&item.title) {
                    visit(a, b, title);
                }
            }
        }
    }
}

struct SourceTitles<'a> {
    app: String,
    name: String,
    source: &'a str,
    titles: GroupTitles,
}

pub(super) async fn load(
    queries: &super::queries::ActivityQueries,
    range: Option<(i64, i64)>,
    locale: crate::Locale,
    last: Option<i64>,
) -> Result<TitleReport, String> {
    let now = unix_timestamp_millis_i64();
    let live = last.unwrap_or(0).min(now);
    let mut tx = queries.pool.begin().await.map_err(|e| e.to_string())?;
    let (a, b) = match range {
        Some(range) => range,
        None => {
            let first: Option<i64> = sqlx::query_scalar(
                "SELECT MIN(t) FROM (
                   SELECT MIN(start_time) AS t FROM sessions
                   UNION ALL SELECT MIN(start_time) FROM import_exact_sessions
                 )",
            )
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            (first.unwrap_or(now), now)
        }
    };
    let from = local_day_range_at(a)?.0;
    let to = local_day_range_at(b)?.1.min(now);
    if to < from {
        return Err("invalid title dates".into());
    }
    let snapshot = load_classification_snapshot_in_tx(&mut tx).await?;
    let titles_enabled =
        crate::data::repositories::tracker_settings::load_title_recording_enabled(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
    let merge_gap = merge_gap_ms(&mut tx).await?;
    let facts = load_history_range_in_tx(&mut tx, from, to, live, true)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    let samples = samples_by_session(facts.title_samples);
    let local = queries.local_title_names(!samples.is_empty()).await;
    let mut sources = HashMap::new();
    let mut sessions = SessionGroups::default();
    let mut day = (from, from);
    let mut groups = BTreeMap::new();
    for span in session_spans(&facts.sessions, from, to, live) {
        let row = &facts.sessions[span.value];
        if row.exe_name == ANONYMOUS_ACTIVITY_KEY {
            continue;
        }
        let source = sources
            .entry((&row.exe_name, &row.app_name, row.origin == "native"))
            .or_insert_with(|| {
                TimelineApp::resolve(&snapshot, &row.exe_name, &row.app_name, locale)
                    .map(|app| (app, names(&snapshot, row, &local)))
            });
        let Some((app, aliases)) = source else {
            continue;
        };
        let id = sessions.assign(row, span.start_ms, span.end_ms, merge_gap);
        let mut start = span.start_ms;
        while start < span.end_ms {
            if start < day.0 || start >= day.1 {
                day = local_day_range_at(start)?;
            }
            let end = day.1.min(span.end_ms);
            let group = groups.entry((day.0, id)).or_insert_with(|| SourceTitles {
                app: app.key.clone(),
                name: app.name.clone(),
                source: &row.exe_name,
                titles: GroupTitles::default(),
            });
            group.titles.record_activity(start, end);
            visit_titles(row, &samples, aliases, start, end, |a, b, title| {
                group.titles.record_title(a, b, title, None);
            });
            start = end;
        }
    }
    let mut ranking = BTreeMap::new();
    let mut capture = BTreeMap::new();
    for group in groups.into_values() {
        for run in group.titles.into_runs() {
            for key in [&group.app, &canonical_exe(group.source)] {
                if !capture.contains_key(key) {
                    capture.insert(key.clone(), snapshot.captures_app_titles(key));
                }
            }
            let usage = ranking
                .entry((group.app.clone(), run.title.clone()))
                .or_insert_with(|| TitleUsage {
                    app: group.app.clone(),
                    name: group.name.clone(),
                    title: run.title,
                    duration: 0,
                    intervals: Vec::new(),
                });
            usage.duration += run.duration;
            usage.intervals.push(TitleInterval {
                start: run.start,
                end: run.end,
                source: group.source.to_owned(),
                duration: run.duration,
            });
        }
    }
    let mut rows: Vec<_> = ranking.into_values().collect();
    for row in &mut rows {
        row.intervals
            .sort_by_key(|i| std::cmp::Reverse((i.start, i.end)));
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.duration));
    Ok(TitleReport {
        rows,
        capture,
        titles_enabled,
    })
}

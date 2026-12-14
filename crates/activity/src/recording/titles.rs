use super::timeline::{merge_gap_ms, session_spans, TimelineApp};
use crate::data::repositories::{
    classification_settings::load_classification_snapshot,
    sessions::read::{
        load_history_range_in_tx, load_title_samples_in_tx, title_candidate_sessions,
        HistorySessionRow, TitleSampleRow,
    },
};
use crate::domain::{
    activity_read_model::ANONYMOUS_ACTIVITY_KEY,
    classification::{canonical_exe, ClassificationSnapshot},
    views::history::{merge_lane_fragments, LaneInterval},
    window_titles::{TitleInterval, TitleNames, TitleReport, TitleUsage},
};
use crate::platform::clock::{local_day_hours, local_day_range_at, unix_timestamp_millis_i64};
use std::collections::{BTreeMap, BTreeSet, HashMap};
pub(super) mod rules;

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
    source_names(
        mapping,
        &row.exe_name,
        &row.app_name,
        row.origin == "native",
        local,
    )
}

fn source_names(
    mapping: &ClassificationSnapshot,
    exe: &str,
    name: &str,
    native: bool,
    local: &BTreeMap<String, Vec<String>>,
) -> TitleNames {
    let key = canonical_exe(exe);
    let aliases = if native {
        local
            .get(&key.to_lowercase())
            .map(Vec::as_slice)
            .unwrap_or_default()
    } else {
        &[]
    };
    TitleNames::with_aliases(exe, name, mapping.app_appearance(&key).0, aliases)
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

struct TitleSource<'a> {
    app: String,
    name: String,
    source: &'a str,
}

pub(super) async fn load(
    queries: &super::queries::ActivityQueries,
    range: patina_activity_model::DataRange,
    locale: crate::Locale,
    last: Option<i64>,
) -> Result<TitleReport, String> {
    let mut ranking = BTreeMap::new();
    let mut capture = BTreeMap::new();
    let titles_enabled = visit_runs(
        queries,
        range,
        locale,
        last,
        None,
        |group, title, run, snapshot| {
            for key in [&group.app, &canonical_exe(group.source)] {
                capture
                    .entry(key.clone())
                    .or_insert_with(|| snapshot.captures_app_titles(key));
            }
            let usage = ranking
                .entry((group.app.clone(), title.to_owned()))
                .or_insert_with(|| TitleUsage {
                    app: group.app.clone(),
                    name: group.name.clone(),
                    title: title.to_owned(),
                    duration: 0,
                    interval_count: 0,
                    intervals_hash: None,
                });
            usage.record_interval(group.source, run.start, run.end, run.duration);
        },
    )
    .await?;
    let mut rows: Vec<_> = ranking.into_values().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.duration));
    Ok(TitleReport {
        rows,
        capture,
        titles_enabled,
        last_sample: last,
    })
}

pub(super) async fn intervals(
    queries: &super::queries::ActivityQueries,
    range: patina_activity_model::DataRange,
    app: &str,
    title: &str,
    locale: crate::Locale,
    last: Option<i64>,
) -> Result<Vec<TitleInterval>, String> {
    if let Some(intervals) = isolated_native_intervals(queries, range, app, title, last).await? {
        return Ok(intervals);
    }
    let mut intervals = Vec::new();
    visit_runs(
        queries,
        range,
        locale,
        last,
        Some(app),
        |group, text, run, _| {
            if text == title {
                intervals.push(TitleInterval {
                    start: run.start,
                    end: run.end,
                    source: group.source.to_owned(),
                    duration: run.duration,
                });
            }
        },
    )
    .await?;
    intervals.sort_by_key(|i| std::cmp::Reverse((i.start, i.end)));
    Ok(intervals)
}

async fn bounds(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    range: patina_activity_model::DataRange,
    now: i64,
) -> Result<(i64, i64), String> {
    let (a, b) = match range.dates {
        Some(range) => range,
        None => {
            let first: Option<i64> = sqlx::query_scalar(
                "SELECT MIN(t) FROM (
                   SELECT MIN(start_time) AS t FROM sessions
                   UNION ALL SELECT MIN(start_time) FROM import_exact_sessions
                 )",
            )
            .fetch_one(&mut **tx)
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
    Ok((from, to))
}

async fn isolated_native_intervals(
    queries: &super::queries::ActivityQueries,
    range: patina_activity_model::DataRange,
    app: &str,
    title: &str,
    last: Option<i64>,
) -> Result<Option<Vec<TitleInterval>>, String> {
    // Broad substring matches, overlapping imports and visits shared by multiple samples
    // go through the same precedence and grouping rules used by the ranking.
    const MAX_CANDIDATES: usize = 128;
    let now = unix_timestamp_millis_i64();
    let live = last.unwrap_or(0).min(now);
    let mut tx = queries.pool.begin().await.map_err(|e| e.to_string())?;
    let (from, to) = bounds(&mut tx, range, now).await?;
    let snapshot = load_classification_snapshot(&mut *tx).await?;
    let blocked: BTreeSet<String> =
        sqlx::query_scalar("SELECT title FROM blocked_window_titles WHERE app=?")
            .bind(app)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();
    if blocked.contains(title) {
        return Ok(Some(Vec::new()));
    }
    let mut rows =
        title_candidate_sessions(&mut tx, title, from, to, live, MAX_CANDIDATES as i64 + 1)
            .await
            .map_err(|e| e.to_string())?;
    if rows.len() > MAX_CANDIDATES {
        return Ok(None);
    }
    rows.retain(|r| {
        r.exe_name != ANONYMOUS_ACTIVITY_KEY
            && snapshot.tracked_app_owner(&r.exe_name).as_deref() == Some(app)
            && crate::domain::activity_read_model::should_track_activity_fact(
                &r.exe_name,
                &r.app_name,
                &r.window_title,
            )
    });
    let no_aliases = BTreeMap::new();
    if rows.iter().any(|r| {
        snapshot.legacy_title_parent(&r.exe_name).is_some()
            || (r.origin == "import_exact"
                && names(&snapshot, r, &no_aliases).visible(&r.window_title) == Some(title))
    }) {
        return Ok(None);
    }
    rows.retain(|r| r.origin == "native" && r.id > 0);
    let ids = rows.iter().map(|r| r.id).collect::<Vec<_>>();
    let samples = load_title_samples_in_tx(&mut tx, &ids, from, to, live)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    let local = if samples.is_empty() {
        None
    } else {
        queries.checked_title_aliases().await.ok()
    };
    if local.is_none() && rules::matches(&blocked, title, true).next().is_some() {
        return Ok(Some(Vec::new()));
    }
    let local = local.unwrap_or_default();
    let samples = samples_by_session(samples);
    let mut visits = BTreeMap::new();
    for row in &rows {
        let mut matches = Vec::new();
        visit_titles(
            row,
            &samples,
            &names(&snapshot, row, &local),
            from.max(row.start_time),
            to.min(row.end_time.unwrap_or(live)),
            |a, b, text| {
                if text == title {
                    matches.push((a, b));
                }
            },
        );
        for (mut start, end) in matches {
            while start < end {
                let day = local_day_range_at(start)?;
                let next = end.min(day.1);
                let (begin, finish) = local_day_hours(day, range.period.hours())?;
                let stop = next.min(finish);
                start = start.max(begin);
                if start >= stop {
                    start = next;
                    continue;
                }
                let key = (day.0, &row.exe_name);
                if visits
                    .insert(
                        key,
                        TitleInterval {
                            start,
                            end: stop,
                            duration: stop - start,
                            source: row.exe_name.clone(),
                        },
                    )
                    .is_some()
                {
                    return Ok(None);
                }
                start = next;
            }
        }
    }
    let mut result: Vec<_> = visits.into_values().collect();
    result.sort_by_key(|i| std::cmp::Reverse((i.start, i.end)));
    if result
        .windows(2)
        .any(|p| (p[0].start, p[0].end) == (p[1].start, p[1].end))
    {
        return Ok(None);
    }
    Ok(Some(result))
}

async fn visit_runs(
    queries: &super::queries::ActivityQueries,
    range: patina_activity_model::DataRange,
    locale: crate::Locale,
    last: Option<i64>,
    owner: Option<&str>,
    mut visit: impl FnMut(&TitleSource<'_>, &str, LaneInterval, &ClassificationSnapshot),
) -> Result<bool, String> {
    let now = unix_timestamp_millis_i64();
    let live = last.unwrap_or(0).min(now);
    let mut tx = queries.pool.begin().await.map_err(|e| e.to_string())?;
    let (from, to) = bounds(&mut tx, range, now).await?;
    let snapshot = load_classification_snapshot(&mut *tx).await?;
    let blocked = rules::load_keys(&mut tx).await?;
    let titles_enabled =
        crate::data::repositories::tracker_settings::load_title_recording_enabled(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
    let merge_gap = merge_gap_ms(&mut tx).await?;
    let mut facts = load_history_range_in_tx(&mut tx, from, to, live, owner.is_none())
        .await
        .map_err(|e| e.to_string())?;
    if let Some(owner) = owner {
        // All sessions establish native/import precedence. Only this owner's sources need title text.
        let ids: Vec<_> = facts
            .sessions
            .iter()
            .filter(|row| {
                row.origin == "native"
                    && row.id > 0
                    && snapshot.tracked_app_owner(&row.exe_name).as_deref() == Some(owner)
            })
            .map(|row| row.id)
            .collect();
        facts.title_samples = load_title_samples_in_tx(&mut tx, &ids, from, to, live)
            .await
            .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    let samples = samples_by_session(facts.title_samples);
    let local = if samples.is_empty() {
        None
    } else {
        queries.checked_title_aliases().await.ok()
    };
    let missing_aliases = local.is_none();
    let local = local.unwrap_or_default();
    let mut sources = HashMap::new();
    let mut day = (from, from);
    let mut window = day;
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
        if owner.is_some_and(|key| key != app.key) {
            continue;
        }
        let mut start = span.start_ms;
        while start < span.end_ms {
            if start < day.0 || start >= day.1 {
                day = local_day_range_at(start)?;
                window = local_day_hours(day, range.period.hours())?;
            }
            let next = day.1.min(span.end_ms);
            let end = next.min(window.1);
            start = start.max(window.0);
            if start >= end {
                start = next;
                continue;
            }
            let (_, lanes) = groups.entry((day.0, &row.exe_name)).or_insert_with(|| {
                (
                    TitleSource {
                        app: app.key.clone(),
                        name: app.name.clone(),
                        source: &row.exe_name,
                    },
                    BTreeMap::<String, Vec<(i64, i64)>>::new(),
                )
            });
            let rules_for_source = snapshot
                .title_rule_owners(&row.exe_name, &app.key)
                .filter_map(|key| blocked.get(key));
            visit_titles(row, &samples, aliases, start, end, |a, b, title| {
                if !rules_for_source.clone().any(|keys| {
                    rules::matches(keys, title, missing_aliases && row.origin == "native")
                        .next()
                        .is_some()
                }) {
                    lanes.entry(title.to_owned()).or_default().push((a, b));
                }
            });
            start = next;
        }
    }
    for (source, lanes) in groups.into_values() {
        for (title, fragments) in lanes {
            for (_, run) in merge_lane_fragments(fragments, |&span| span, merge_gap) {
                visit(&source, &title, run, &snapshot);
            }
        }
    }
    Ok(titles_enabled)
}

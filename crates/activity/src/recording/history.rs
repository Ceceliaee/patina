use super::timeline::{merge_gap_ms, session_spans, SessionGroups, TimelineApp};
use crate::data::{
    activity_read_model::{load_range_with_web_in_tx, WebCategories},
    repositories::{
        classification_settings::load_classification_snapshot,
        sessions::read::load_history_range_in_tx,
    },
};
use crate::domain::activity_read_model::ANONYMOUS_ACTIVITY_KEY;
use crate::platform::clock::{local_day_range_at, unix_timestamp_millis_i64};
use std::collections::BTreeMap;
#[path = "history/web.rs"]
mod web;

pub use patina_activity_model::views::history::{HistoryDay, HistoryRecord};

fn finish_colors(mut day: HistoryDay) -> HistoryDay {
    // Keep the existing window response for labels with a single color.
    day.category_colors.retain(|label, category_color| {
        day.colors.entry(label.clone()).or_insert(*category_color) != category_color
    });
    day
}

pub(super) async fn load(
    queries: &super::queries::ActivityQueries,
    day: i64,
    app: Option<String>,
    titles: bool,
    last_sample: Option<i64>,
    locale: crate::Locale,
    web: bool,
) -> Result<HistoryDay, String> {
    let now = unix_timestamp_millis_i64();
    let (start, end) = local_day_range_at(day)?;
    if start > now {
        return Err("future history date".into());
    }
    let cutoff = now.min(end);
    let live = last_sample.unwrap_or(now).min(now);
    let mut tx = queries.pool.begin().await.map_err(|e| e.to_string())?;
    let mapping = load_classification_snapshot(&mut *tx).await?;
    let minimum_key = if app.is_some() {
        "__ui_detail_min_secs"
    } else {
        "min_session_secs"
    };
    let (minimum, enabled, token): (Option<String>, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT (SELECT value FROM settings WHERE key=?),
             (SELECT value FROM settings WHERE key='web_activity_enabled'),
             (SELECT value FROM settings WHERE key='web_activity_token')",
        )
        .bind(minimum_key)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    let minimum_seconds = minimum
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(if app.is_some() { 60 } else { 300 })
        .clamp(0, 600);
    let merge_gap = merge_gap_ms(&mut tx).await?;
    if web {
        let mut snapshot = crate::data::repositories::web_links::recent_snapshot_in_tx(
            &mut tx, start, cutoff, now,
        )
        .await?;
        for segment in snapshot.segments.iter_mut().flatten() {
            segment.end_time = segment.end_time.min(cutoff);
        }
        for record in snapshot.anonymous_activity.iter_mut().flatten() {
            record.end_time = Some(record.end_time.unwrap_or(record.observed_until).min(cutoff));
        }
        tx.commit().await.map_err(|e| e.to_string())?;
        let mut day = HistoryDay {
            start,
            end,
            apps: Vec::new(),
            browser_sites: BTreeMap::new(),
            records: Vec::new(),
            category_segments: BTreeMap::new(),
            minimum_seconds,
            timeline_merge_gap_ms: merge_gap,
            colors: BTreeMap::new(),
            category_colors: BTreeMap::new(),
            custom_colors: BTreeMap::new(),
            favicons: BTreeMap::new(),
            hours: [0; 24],
            category_hours: BTreeMap::new(),
            categories: Vec::new(),
        };
        web::populate(
            &mut day,
            snapshot,
            &mapping,
            app.as_deref(),
            titles,
            merge_gap,
            locale,
        )?;
        return Ok(finish_colors(day));
    }
    let web_categories = if app.is_none() {
        let show_hosts = crate::WebActivityBridgeSettings::from_storage_values(
            None,
            enabled.as_deref(),
            token.as_deref(),
        )
        .enabled;
        WebCategories::load_with_hosts(&mut tx, &mapping, start, cutoff, live, show_hosts).await?
    } else {
        WebCategories::default()
    };
    let aggregate =
        load_range_with_web_in_tx(&mut tx, start, cutoff, &[], live, &web_categories).await?;
    let rows = load_history_range_in_tx(&mut tx, start, cutoff, live, titles)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    let mut colors = BTreeMap::new();
    let mut category_colors = BTreeMap::new();
    let mut custom_colors = BTreeMap::new();
    let mut totals = BTreeMap::new();
    let mut hours = [0i64; 24];
    let mut categories = BTreeMap::new();
    let mut category_hours = BTreeMap::<String, [i64; 24]>::new();
    for r in aggregate.records {
        if let Some(app) = TimelineApp::resolve(
            &mapping,
            if r.anonymous {
                ANONYMOUS_ACTIVITY_KEY
            } else {
                &r.exe_name
            },
            &r.app_name,
            locale,
        ) {
            use chrono::{Local, TimeZone, Timelike};
            let mut a = r.start_time.max(start);
            let end = r.end_time.min(cutoff);
            let TimelineApp {
                key,
                name,
                category,
                category_color,
                custom_color,
                fallback_color,
            } = app;
            if let Some(color) = custom_color {
                custom_colors.insert(key.clone(), color);
            }
            colors.insert(key.clone(), custom_color.unwrap_or(fallback_color));
            let (category, category_color) = match r.web_category {
                Some(c) => (
                    c.label.clone(),
                    super::today::parse_color(&c.color).unwrap_or(0x8f98a8),
                ),
                None => (category, category_color),
            };
            category_colors.insert(category.clone(), category_color);
            *categories.entry(category.clone()).or_insert(0) += (end - a).max(0);
            while a < end {
                let t = Local
                    .timestamp_millis_opt(a)
                    .single()
                    .ok_or("invalid local hour")?;
                let b = (a + 3_600_000
                    - i64::from(t.minute() * 60 + t.second()) * 1000
                    - i64::from(t.timestamp_subsec_millis()))
                .min(end);
                hours[t.hour() as usize] += b - a;
                category_hours.entry(category.clone()).or_insert([0; 24])[t.hour() as usize] +=
                    b - a;
                a = b;
            }
            let entry = totals.entry(key).or_insert((name, 0));
            entry.1 += (r.end_time.min(cutoff) - r.start_time.max(start)).max(0);
        }
    }
    let mut apps: Vec<_> = totals.into_iter().map(|(k, (n, d))| (k, n, d)).collect();
    apps.sort_by_key(|r| std::cmp::Reverse(r.2));
    let samples = super::titles::samples_by_session(rows.title_samples);
    let local = queries
        .local_title_names(titles && !samples.is_empty())
        .await;
    let mut records = Vec::new();
    let mut category_segments = BTreeMap::new();
    let mut sites = BTreeMap::<String, BTreeMap<String, i64>>::new();
    let mut groups = SessionGroups::default();
    let mut sources = std::collections::HashMap::new();
    for span in session_spans(&rows.sessions, start, cutoff, live) {
        let r = &rows.sessions[span.value];
        let source = sources
            .entry((
                r.exe_name.as_str(),
                r.app_name.as_str(),
                r.origin == "native",
            ))
            .or_insert_with(|| {
                TimelineApp::resolve(&mapping, &r.exe_name, &r.app_name, locale).map(
                    |mut source| {
                        if app.is_some() {
                            let member = crate::domain::classification::canonical_exe(&r.exe_name);
                            if member != source.key {
                                let observed = r.app_name.trim();
                                let fallback = if observed.is_empty() {
                                    member.trim_end_matches(".exe")
                                } else {
                                    observed
                                };
                                source.name = mapping
                                    .app_appearance(&member)
                                    .0
                                    .unwrap_or(fallback)
                                    .to_owned();
                            }
                        }
                        (
                            source,
                            titles.then(|| super::titles::names(&mapping, r, &local)),
                        )
                    },
                )
            });
        let Some((source, names)) = source.as_ref() else {
            continue;
        };
        if app.as_ref().is_some_and(|wanted| *wanted != source.key) {
            continue;
        }
        let (lo, hi) = (span.start_ms, span.end_ms);
        let mut detail = Vec::new();
        if let Some(names) = names
            .as_ref()
            .filter(|_| source.key != ANONYMOUS_ACTIVITY_KEY)
        {
            let observed_end = if r.end_time.is_none() {
                hi.min(last_sample.unwrap_or(lo))
            } else {
                hi
            };
            super::titles::visit_titles(r, &samples, names, lo, observed_end, |a, b, title| {
                detail.push((a, b, title.to_owned(), None))
            });
        }
        if r.origin == "native" && source.key != ANONYMOUS_ACTIVITY_KEY {
            web_categories.visit_hosts(r.id, lo, hi, |host, ms| {
                let totals = sites.entry(source.key.clone()).or_default();
                *totals.entry(host.to_owned()).or_default() += ms;
            });
            web_categories.visit(Some(r.id), lo, hi, |a, b, category| {
                if category.is_some() || a != lo || b != hi {
                    let label = category.map_or(&source.category, |c| &c.label);
                    category_segments
                        .entry(records.len())
                        .or_insert_with(Vec::new)
                        .push((a, b, label.clone()));
                }
            });
        }
        records.push(HistoryRecord {
            category: source.category.clone(),
            key: source.key.clone(),
            name: source.name.clone(),
            start: lo,
            end: hi,
            group_duration: 0,
            group_id: groups.assign(r, lo, hi, merge_gap),
            current: r.origin == "native" && r.end_time.is_none() && hi == live && end > now,
            titles: detail,
        });
    }
    for record in &mut records {
        record.group_duration = groups.duration(record.group_id);
    }
    let browser_sites = sites
        .into_iter()
        .map(|(app, hosts)| {
            let mut hosts: Vec<_> = hosts.into_iter().collect();
            hosts.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
            (app, hosts)
        })
        .collect();
    Ok(finish_colors(HistoryDay {
        start,
        end,
        apps,
        browser_sites,
        records,
        category_segments,
        minimum_seconds,
        timeline_merge_gap_ms: merge_gap,
        colors,
        category_colors,
        custom_colors,
        favicons: BTreeMap::new(),
        hours,
        category_hours,
        categories: categories.into_iter().collect(),
    }))
}

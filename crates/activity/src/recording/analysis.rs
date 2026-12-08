use crate::data::{
    activity_read_model::{load_range_with_web_in_tx, WebCategories},
    repositories::{
        classification_settings::load_classification_snapshot,
        sessions::read::earliest_activity_start,
    },
};
use crate::domain::activity_read_model::ANONYMOUS_ACTIVITY_KEY;
use crate::platform::clock::{local_day_hours, local_day_range_at, unix_timestamp_millis_i64};
pub use patina_activity_model::views::analysis::{Series, SeriesKind, Trends};
use std::collections::{BTreeMap, HashMap};

pub(super) async fn load(
    pool: sqlx::SqlitePool,
    range: patina_activity_model::DataRange,
    kind: SeriesKind,
    locale: crate::Locale,
) -> Result<Trends, String> {
    let now = unix_timestamp_millis_i64();
    let earliest = if kind == SeriesKind::Web {
        sqlx::query_scalar::<_, Option<i64>>("SELECT MIN(t) FROM (SELECT MIN(start_time) t FROM web_activity_segments UNION ALL SELECT MIN(start_time) t FROM anonymous_activity WHERE is_web=1)")
            .fetch_one(&pool).await.map_err(|e| e.to_string())?
    } else {
        earliest_activity_start(&pool)
            .await
            .map_err(|e| e.to_string())?
    };
    let (from, to) = match range.dates {
        Some((a, b)) => (local_day_range_at(a)?.0, local_day_range_at(b)?.1.min(now)),
        None => (local_day_range_at(earliest.unwrap_or(now))?.0, now),
    };
    if from < 0 || to < from {
        return Err("invalid trend dates".into());
    }
    let mut days = Vec::new();
    let mut windows = Vec::new();
    let mut bounds = Vec::new();
    let mut day = from;
    while day < to {
        let span = local_day_range_at(day)?;
        let (start, end) = local_day_hours(span, range.period.hours())?;
        days.push(day);
        windows.push((start, end));
        bounds.push(day);
        bounds.extend(
            [start, end]
                .into_iter()
                .filter(|&t| t > day && t < span.1 && t < to),
        );
        day = span.1;
    }
    bounds.dedup();
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    let mapping = load_classification_snapshot(&mut *tx).await?;
    let mut values = BTreeMap::<String, Series>::new();
    let mut appearance = BTreeMap::new();
    let mut add = |key: String, name: String, start: i64, duration: i64| {
        if duration <= 0 || start < from || start >= to {
            return;
        }
        let index = days.partition_point(|d| *d <= start) - 1;
        let (begin, end) = windows[index];
        if start < begin || start >= end {
            return;
        }
        let series = values.entry(key.clone()).or_insert_with(|| Series {
            key,
            name,
            daily: BTreeMap::new(),
            color: 0x8f98a8,
            custom_color: None,
            favicon: None,
        });
        *series.daily.entry(index).or_default() += duration;
    };
    if kind == SeriesKind::Web {
        let snapshot =
            crate::data::repositories::web_links::recent_snapshot_in_tx(&mut tx, from, to, now)
                .await?;
        tx.commit().await.map_err(|e| e.to_string())?;
        let mut names = BTreeMap::new();
        let mut icons: Vec<_> = snapshot
            .favicons
            .iter()
            .filter(|(domain, _)| mapping.is_web_domain_enabled(domain))
            .collect();
        icons.sort_by(|(a, _), (b, _)| {
            snapshot
                .totals
                .get(*b)
                .cmp(&snapshot.totals.get(*a))
                .then(a.cmp(b))
        });
        let mut owner_icons = BTreeMap::new();
        for (domain, icon) in icons {
            owner_icons
                .entry(crate::domain::web_links::resolve_owner(
                    domain,
                    &snapshot.rules,
                ))
                .or_insert(icon);
        }
        let mut seen_domains = std::collections::HashSet::new();
        // The last enabled segment supplies a linked site's display metadata.
        for r in snapshot.segments.iter().flatten().rev() {
            if !seen_domains.insert(r.normalized_domain.as_str())
                || !mapping.is_web_domain_enabled(&r.normalized_domain)
            {
                continue;
            }
            let key =
                crate::domain::web_links::resolve_owner(&r.normalized_domain, &snapshot.rules);
            if names.contains_key(&key) {
                continue;
            }
            let root = crate::domain::web_links::group_domain(&key);
            let rule = root.as_ref().and_then(|root| snapshot.rules.get(root));
            let raw = snapshot.overrides.get(&r.normalized_domain);
            let name = if root.is_some() {
                rule.and_then(|r| r.display_name.as_deref())
            } else {
                raw.and_then(|v| v.get("displayName"))
                    .and_then(|v| v.as_str())
            }
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| root.clone().unwrap_or_else(|| r.normalized_domain.clone()));
            let custom = if root.is_some() {
                rule.and_then(|r| r.color.as_deref())
            } else {
                raw.and_then(|v| v.get("color")).and_then(|v| v.as_str())
            }
            .and_then(super::today::parse_color);
            let category = mapping.resolve_web_category(&r.normalized_domain);
            let fallback = if category.id == "other" {
                crate::color::web_color(&key)
            } else {
                super::today::parse_color(&category.color).unwrap_or(0x8f98a8)
            };
            let favicon = owner_icons.remove(&key).cloned();
            appearance.insert(key.clone(), (fallback, custom, favicon));
            names.insert(key, name);
        }
        bounds.push(to);
        for record in
            crate::data::web_range::aggregate_website_snapshot(&snapshot, &mapping, &bounds)
        {
            let name = names
                .get(&record.normalized_domain)
                .cloned()
                .unwrap_or_else(|| crate::text(locale, "common.anonymousActivity"));
            add(
                record.normalized_domain,
                name,
                record.bucket_start_ms,
                record.duration_ms,
            );
        }
    } else {
        let web = if kind == SeriesKind::Category {
            WebCategories::load(&mut tx, &mapping, from, to, now).await?
        } else {
            WebCategories::default()
        };
        let records = load_range_with_web_in_tx(&mut tx, from, to, &bounds, now, &web)
            .await?
            .records;
        tx.commit().await.map_err(|e| e.to_string())?;
        let mut series_by_exe = HashMap::new();
        for record in records {
            let mut start = record.start_time.max(from);
            let end = record.end_time.min(to);
            if start >= end {
                continue;
            }
            let exe = (!record.anonymous).then_some(record.exe_name);
            let category = record.web_category.as_deref();
            let key = series_by_exe
                .entry((exe, category.map(|c| c.id.clone())))
                .or_insert_with_key(|(exe, _)| {
                    let series = app_series(
                        &mapping,
                        kind,
                        exe.as_deref(),
                        &record.app_name,
                        locale,
                        category,
                    )?;
                    let key = series.key.clone();
                    values.entry(key.clone()).or_insert(series);
                    Some(key)
                });
            let Some(series) = key.as_ref().and_then(|key| values.get_mut(key)) else {
                continue;
            };
            let mut index = days.partition_point(|day| *day <= start) - 1;
            while start < end {
                let next = days.get(index + 1).copied().unwrap_or(to).min(end);
                let (begin, stop) = windows[index];
                let overlap = next.min(stop) - start.max(begin);
                if overlap > 0 {
                    *series.daily.entry(index).or_default() += overlap;
                }
                start = next;
                index += 1;
            }
        }
    }
    let mut series: Vec<_> = values
        .into_values()
        .filter(|s| !s.daily.is_empty())
        .collect();
    for series in &mut series {
        if let Some((color, custom, favicon)) = appearance.remove(&series.key) {
            series.color = color;
            series.custom_color = custom;
            series.favicon = favicon;
        }
    }
    series.sort_by_cached_key(|s| std::cmp::Reverse(s.daily.values().sum::<i64>()));
    Ok(Trends {
        earliest,
        days,
        series,
    })
}

fn app_series(
    mapping: &crate::domain::classification::ClassificationSnapshot,
    kind: SeriesKind,
    exe: Option<&str>,
    app_name: &str,
    locale: crate::Locale,
    web_category: Option<&crate::domain::classification::ResolvedCategory>,
) -> Option<Series> {
    let (key, name, color, custom_color) = if let Some(exe) = exe {
        let key = mapping.tracked_app_owner(exe)?;
        let category = web_category
            .cloned()
            .unwrap_or_else(|| mapping.category_for_owner(&key));
        let color = super::today::parse_color(&category.color).unwrap_or(0x8f98a8);
        if kind == SeriesKind::Category {
            (category.id, category.label, color, None)
        } else {
            let (custom_name, custom_color) = mapping.app_appearance(&key);
            let name = custom_name
                .unwrap_or_else(|| {
                    if key.eq_ignore_ascii_case(exe) && !app_name.is_empty() {
                        app_name
                    } else {
                        key.trim_end_matches(".exe")
                    }
                })
                .to_owned();
            let color = if category.id == "other" {
                crate::color::app_color(&key)
            } else {
                color
            };
            (
                key,
                name,
                color,
                custom_color.and_then(super::today::parse_color),
            )
        }
    } else {
        (
            ANONYMOUS_ACTIVITY_KEY.into(),
            crate::text(locale, "common.anonymousActivity"),
            0x8f98a8,
            None,
        )
    };
    Some(Series {
        key,
        name,
        color,
        custom_color,
        daily: BTreeMap::new(),
        favicon: None,
    })
}

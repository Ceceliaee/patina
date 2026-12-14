use crate::data::activity_read_model::load_range_in_tx;
use crate::domain::{
    activity_read_model::{floor_to_hour, ANONYMOUS_ACTIVITY_KEY, HOUR_MS},
    classification::{canonical_exe, is_classifiable_app},
};
use crate::platform::clock::local_day_range_at;
use futures_util::TryStreamExt;
use patina_activity_model::ClassificationUsage;
use sqlx::SqlitePool;
use std::collections::BTreeMap;

pub(super) async fn load(
    pool: &SqlitePool,
    now: i64,
    last_sample: Option<i64>,
) -> Result<BTreeMap<String, ClassificationUsage>, String> {
    let live = last_sample.unwrap_or(now).min(now);
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    // Hourly totals do not preserve the order of foreground switches within an hour.
    let spans: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT exe_name, MIN(start_time), MAX(start_time), MAX(COALESCE(end_time, ?2))
         FROM sessions WHERE start_time <= ?1 GROUP BY exe_name COLLATE NOCASE
         UNION ALL
         SELECT exe_name, MIN(start_time), MAX(start_time), MAX(end_time)
         FROM import_exact_sessions WHERE start_time <= ?1 GROUP BY exe_name COLLATE NOCASE
         UNION ALL
         SELECT exe_name, MIN(bucket_start_time), MAX(bucket_start_time), MAX(bucket_start_time) + 3600000
         FROM import_time_buckets WHERE bucket_start_time <= ?1 GROUP BY exe_name COLLATE NOCASE",
    )
    .bind(now)
    .bind(live)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    let mut usage = BTreeMap::<String, ClassificationUsage>::new();
    let mut from = now;
    let mut to = i64::MIN;
    for (exe, first, latest, end) in spans {
        let key = canonical_exe(&exe);
        if !is_classifiable_app(&key) {
            continue;
        }
        let app = usage.entry(key).or_default();
        app.last_used_ms = app.last_used_ms.max(Some(latest));
        from = from.min(first);
        to = to.max(end.min(now));
    }
    let days = recent_days(now)?;
    // Bound the number of historical facts held in memory when hourly projections are dirty.
    while from < to {
        let end = (floor_to_hour(from) + 90 * 24 * HOUR_MS).min(to);
        let boundaries =
            &days[days.partition_point(|d| *d <= from)..days.partition_point(|d| *d < end)];
        let range = load_range_in_tx(&mut tx, from, end, boundaries, live).await?;
        for record in range.records {
            if record.anonymous {
                continue;
            }
            let Some(app) = usage.get_mut(&canonical_exe(&record.exe_name)) else {
                continue;
            };
            add_interval(app, &days, record.start_time, record.end_time);
        }
        from = end;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(usage)
}

fn recent_days(now: i64) -> Result<[i64; 30], String> {
    let mut days = [0; 30];
    let mut date = now;
    for start in days.iter_mut().rev() {
        *start = local_day_range_at(date)?.0;
        date = *start - 1;
    }
    Ok(days)
}

fn add_interval(usage: &mut ClassificationUsage, days: &[i64; 30], start: i64, end: i64) {
    usage.total_ms = usage.total_ms.saturating_add(end - start);
    let first_day = days.partition_point(|day| *day <= start).saturating_sub(1);
    let past_last_day = days.partition_point(|day| *day < end);
    for index in first_day..past_last_day {
        usage.active_days_mask |= 1 << index;
    }
}

pub(super) async fn load_web(
    pool: &SqlitePool,
    now: i64,
    owners: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, ClassificationUsage>, String> {
    let days = recent_days(now)?;
    let mut usage = BTreeMap::<String, ClassificationUsage>::new();
    // Map enabled domains to draft cards before merging overlaps within each browser source.
    let mut rows = sqlx::query_as::<_, (String, i64, i64, Option<i64>)>(
        "WITH spans AS (
            SELECT d.value AS owner, browser_client_id, browser_kind, browser_exe_name,
                   start_time, MIN(?2, COALESCE(end_time, updated_at + 45000)) AS finish
            FROM json_each(?1) AS d CROSS JOIN web_activity_segments AS s
            WHERE s.normalized_domain = d.key AND s.normalized_domain <> ?3 AND start_time < ?2
         )
         SELECT owner, start_time, finish, MAX(finish) OVER (
            PARTITION BY owner, browser_client_id, browser_kind, browser_exe_name
            ORDER BY start_time, finish ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING)
         FROM spans WHERE finish > start_time",
    )
    .bind(serde_json::to_string(owners).map_err(|e| e.to_string())?)
    .bind(now)
    .bind(ANONYMOUS_ACTIVITY_KEY)
    .fetch(pool);
    while let Some((owner, start, end, prior)) = rows.try_next().await.map_err(|e| e.to_string())? {
        let site = usage.entry(owner).or_default();
        site.last_used_ms = site.last_used_ms.max(Some(start));
        let from = start.max(prior.unwrap_or(start));
        if from < end {
            add_interval(site, &days, from, end);
        }
    }
    Ok(usage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Days, Local, TimeZone};

    #[tokio::test]
    async fn web_sort_uses_draft_groups_local_days_and_distinct_browser_sources() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::open_database(&dir.path().join("web.db"))
            .await
            .unwrap();
        let now = Local
            .with_ymd_and_hms(2026, 11, 15, 12, 0, 0)
            .unwrap()
            .timestamp_millis();
        let today = local_day_range_at(now).unwrap().0;
        for (client, domain, start, end) in [
            ("chrome", "a.test", today - 10, Some(today + 30)),
            ("chrome", "b.test", today, Some(today + 10)),
            ("chrome", "b.test", today + 20, Some(today + 40)),
            ("other", "b.test", today + 20, Some(today + 40)),
            ("chrome", "off.test", today, Some(now)),
            (
                "chrome",
                "old.test",
                today - 800 * HOUR_MS,
                Some(today - 800 * HOUR_MS + 10),
            ),
            ("chrome", "live.test", now - 50_000, None),
            ("chrome", "future.test", now + 1, Some(now + 50)),
        ] {
            sqlx::query("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,start_time,end_time,created_at,updated_at) VALUES(?,'chrome','chrome.exe',?,?,?,?,?,?)")
                .bind(client).bind(domain).bind(domain).bind(start).bind(end).bind(start).bind(start)
                .execute(&pool).await.unwrap();
        }
        let mut owners = BTreeMap::from([
            ("a.test".into(), "group".into()),
            ("b.test".into(), "group".into()),
            ("old.test".into(), "old".into()),
            ("live.test".into(), "live".into()),
            ("future.test".into(), "future".into()),
        ]);
        let usage = load_web(&pool, now, &owners).await.unwrap();
        assert_eq!(usage.len(), 3);
        assert_eq!(usage["group"].total_ms, 70);
        assert_eq!(usage["group"].last_used_ms, Some(today + 20));
        assert_eq!(usage["group"].active_days_mask, 3 << 28);
        assert_eq!(usage["old"].active_days_mask, 0);
        assert_eq!(usage["old"].total_ms, 10);
        assert_eq!(usage["live"].total_ms, 45_000);
        owners.insert("b.test".into(), "independent".into());
        let split = load_web(&pool, now, &owners).await.unwrap();
        assert_eq!(split["group"].total_ms, 40);
        assert_eq!(split["independent"].total_ms, 50);
    }

    #[tokio::test]
    async fn classification_sort_usage_counts_distinct_local_days_and_effective_time() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::open_database(&dir.path().join("patina.db"))
            .await
            .unwrap();
        let date = Local.with_ymd_and_hms(2026, 11, 15, 12, 0, 0).unwrap();
        let now = date.timestamp_millis();
        let today = local_day_range_at(now).unwrap().0;
        let first = local_day_range_at((date - Days::new(29)).timestamp_millis())
            .unwrap()
            .0;
        let old = (date - Days::new(120)).timestamp_millis();
        for (exe, start, end) in [
            ("EDITOR.EXE", old, Some(old + 5000)),
            ("editor.exe", first - 8000, Some(first - 5000)),
            ("editor.exe", first, Some(first + 1000)),
            ("editor.exe", today - 5000, Some(today + 2000)),
            ("editor.exe", today + 3000, Some(today + 4000)),
            ("future.exe", now + 1000, Some(now + 2000)),
            ("live.exe", now - 5000, None),
        ] {
            sqlx::query("INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration) VALUES('App',?,?,?,?)")
                .bind(exe).bind(start).bind(end).bind(end.map(|e| e - start))
                .execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO import_batches(id,imported_at,source_name,source_kind,source_fingerprint,exact_session_count,hour_bucket_count) VALUES('batch',1,'fixture','csv','fixture',1,1)")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO import_exact_sessions(batch_id,fingerprint,app_name,exe_name,start_time,end_time,duration) VALUES('batch','exact','Imported','imported.exe',?,?,3000)")
            .bind(today + 1000).bind(today + 4000).execute(&pool).await.unwrap();
        let bucket = floor_to_hour(today + 4 * HOUR_MS);
        sqlx::query("INSERT INTO import_time_buckets(batch_id,fingerprint,app_name,exe_name,bucket_start_time,duration) VALUES('batch','bucket','Hourly','hourly.exe',?,6000)")
            .bind(bucket).execute(&pool).await.unwrap();
        for projected in [false, true] {
            if projected {
                while crate::data::activity_read_model::maintain_once(&pool)
                    .await
                    .unwrap()
                {}
            }
            let usage = load(&pool, now, Some(now - 1000)).await.unwrap();
            let editor = usage["editor.exe"];
            assert_eq!(editor.total_ms, 17_000);
            assert_eq!(editor.active_days_mask, 1 | (1 << 28) | (1 << 29));
            assert_eq!(editor.last_used_ms, Some(today + 3000));
            assert_eq!(usage["imported.exe"].total_ms, 1000);
            assert_eq!(usage["imported.exe"].last_used_ms, Some(today + 1000));
            assert_eq!(usage["hourly.exe"].total_ms, 6000);
            assert_eq!(usage["hourly.exe"].active_days_mask, 1 << 29);
            assert_eq!(usage["hourly.exe"].last_used_ms, Some(bucket));
            assert_eq!(usage["live.exe"].total_ms, 4000);
            assert!(!usage.contains_key("future.exe"));
        }
    }
}

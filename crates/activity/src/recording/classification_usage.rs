use crate::data::activity_read_model::load_range_in_tx;
use crate::domain::{
    activity_read_model::{floor_to_hour, ANONYMOUS_ACTIVITY_KEY, HOUR_MS},
    classification::canonical_exe,
};
use crate::platform::clock::local_day_range_at;
use patina_activity_model::ClassificationAppUsage;
use sqlx::SqlitePool;
use std::collections::BTreeMap;

pub(super) async fn load(
    pool: &SqlitePool,
    now: i64,
    last_sample: Option<i64>,
) -> Result<BTreeMap<String, ClassificationAppUsage>, String> {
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
    let mut usage = BTreeMap::<String, ClassificationAppUsage>::new();
    let mut from = now;
    let mut to = i64::MIN;
    for (exe, first, latest, end) in spans {
        let key = canonical_exe(&exe);
        if key.is_empty() || key == ANONYMOUS_ACTIVITY_KEY {
            continue;
        }
        let app = usage.entry(key).or_default();
        app.last_used_ms = app.last_used_ms.max(Some(latest));
        from = from.min(first);
        to = to.max(end.min(now));
    }
    let mut days = [0; 30];
    let mut date = now;
    for start in days.iter_mut().rev() {
        *start = local_day_range_at(date)?.0;
        date = *start - 1;
    }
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
            app.total_ms += record.end_time - record.start_time;
            let first_day = days
                .partition_point(|day| *day <= record.start_time)
                .saturating_sub(1);
            let past_last_day = days.partition_point(|day| *day < record.end_time);
            for index in first_day..past_last_day {
                app.active_days_mask |= 1 << index;
            }
        }
        from = end;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(usage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Days, Local, TimeZone};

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

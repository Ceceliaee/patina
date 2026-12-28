use super::*;
use crate::{ActivityQueries, Locale, SeriesKind};
use chrono::{Local, TimeZone};

const MIN: i64 = 60_000;
fn start() -> i64 {
    Local
        .with_ymd_and_hms(2024, 1, 15, 10, 0, 0)
        .unwrap()
        .timestamp_millis()
}

async fn fixture() -> (tempfile::TempDir, SqlitePool) {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::open_database(&dir.path().join("patina.db"))
        .await
        .unwrap();
    pool.execute(
        r#"INSERT OR REPLACE INTO settings(key,value) VALUES
        ('__app_override::msedge.exe','{"category":"utility"}'),
        ('__app_override::chrome.exe','{"category":"office"}'),
        ('__app_override::firefox.exe','{"category":"learning"}'),
        ('__web_site::example.com','{"version":2,"category":"development"}'),
        ('__web_site::example.org','{"version":2,"category":"video"}')"#,
    )
    .await
    .unwrap();
    (dir, pool)
}
async fn session(pool: &SqlitePool, exe: &str, a: i64, b: i64) -> i64 {
    sqlx::query(
        "INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration) VALUES(?,?,?,?,?)",
    )
    .bind(exe)
    .bind(exe)
    .bind(a)
    .bind(b)
    .bind(b - a)
    .execute(pool)
    .await
    .unwrap()
    .last_insert_rowid()
}
async fn site(pool: &SqlitePool, id: i64, exe: &str, domain: &str, a: i64, b: i64) {
    let web = sqlx::query(
        "INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,
         domain,normalized_domain,start_time,end_time,duration,created_at,updated_at)
         VALUES('sample','chromium',?,?,?,?,?,?,?,?)",
    )
    .bind(exe)
    .bind(domain)
    .bind(domain)
    .bind(a)
    .bind(b)
    .bind(b - a)
    .bind(a)
    .bind(b)
    .execute(pool)
    .await
    .unwrap()
    .last_insert_rowid();
    if id != 0 {
        sqlx::query("INSERT INTO web_activity_native_sessions(segment_id,session_id) VALUES(?,?)")
            .bind(web)
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }
}
#[tokio::test]
async fn browser_sites_only_include_unambiguous_linked_foreground_time() {
    let (_dir, pool) = fixture().await;
    pool.execute(
        r#"DELETE FROM settings WHERE key LIKE '__web_site::%';
        INSERT OR REPLACE INTO settings(key,value) VALUES
        ('web_activity_enabled','1'),('web_activity_token','test'),
        ('__web_domain_override::hidden.example.com','{"enabled":false}')"#,
    )
    .await
    .unwrap();
    let q = ActivityQueries::new(pool.clone());
    let t = start();
    let edge = session(&pool, "msedge.exe", t, t + 20 * MIN).await;
    let chrome = session(&pool, "chrome.exe", t + 20 * MIN, t + 30 * MIN).await;
    for (id, exe, host, a, b) in [
        (edge, "msedge.exe", "docs.example.com", -1, 8),
        (edge, "msedge.exe", "docs.example.com", 3, 7),
        (edge, "msedge.exe", "mail.example.com", 6, 10),
        (edge, "msedge.exe", "hidden.example.com", 10, 15),
        (edge, "chrome.exe", "wrong.example.com", 12, 15),
        (0, "msedge.exe", "unlinked.example.com", 15, 18),
        (edge, "msedge.exe", "mail.example.com", 19, 21),
        (chrome, "chrome.exe", "other.example.com", 20, 24),
    ] {
        site(&pool, id, exe, host, t + a * MIN, t + b * MIN).await;
    }
    let read = || q.history_source(t, None, false, false, Locale::EnUs, None);
    let day = read().await.unwrap();
    assert_eq!(day.apps.iter().map(|a| a.2).sum::<i64>(), 30 * MIN);
    assert_eq!(day.browser_sites.len(), 2);
    assert_eq!(
        day.browser_sites["msedge.exe"],
        vec![
            ("docs.example.com".into(), 6 * MIN),
            ("mail.example.com".into(), 3 * MIN),
        ]
    );
    assert_eq!(
        day.browser_sites["chrome.exe"],
        vec![("other.example.com".into(), 4 * MIN)]
    );
    pool.execute("UPDATE settings SET value='0' WHERE key='web_activity_enabled'")
        .await
        .unwrap();
    let off = read().await.unwrap();
    assert!(off.browser_sites.is_empty());
    assert_eq!(day.apps, off.apps);
    assert_eq!(day.categories, off.categories);
}

#[tokio::test]
async fn day_period_splits_apps_web_and_categories_at_local_boundaries() {
    use patina_activity_model::{DataRange, DayPeriod};
    let (_dir, pool) = fixture().await;
    let q = ActivityQueries::new(pool.clone());
    let noon = start() + 120 * MIN;
    for offset in [-360, 0, 360, 720] {
        let time = noon + offset * MIN;
        let a = time - 10 * MIN;
        let b = time + 15 * MIN;
        let id = session(&pool, "chrome.exe", a, b).await;
        site(&pool, id, "chrome.exe", "docs.example.com", a, b).await;
    }
    for projected in [false, true] {
        if projected {
            drain(&pool).await;
        }
        for kind in [SeriesKind::App, SeriesKind::Web, SeriesKind::Category] {
            for (period, expected) in [
                (DayPeriod::All, [85, 15]),
                (DayPeriod::Overnight, [10, 15]),
                (DayPeriod::Morning, [25, 0]),
                (DayPeriod::Afternoon, [25, 0]),
                (DayPeriod::Evening, [25, 0]),
            ] {
                let range = DataRange {
                    dates: Some((noon, noon + 1440 * MIN)),
                    period,
                };
                let trends = q.trends(range, kind, Locale::EnUs).await.unwrap();
                assert_eq!(trends.days.len(), 2);
                assert_eq!(trends.series.len(), 1);
                let series = &trends.series[0];
                if kind == SeriesKind::Category {
                    assert_eq!(series.key, "development");
                }
                for (index, minutes) in expected.into_iter().enumerate() {
                    assert_eq!(
                        series.daily.get(&index).copied().unwrap_or_default(),
                        minutes * MIN,
                        "{kind:?} {period:?} on day {index}, projected={projected}"
                    );
                }
            }
        }
    }
}
async fn hour(pool: &SqlitePool, t: i64) {
    let exe = "msedge.exe";
    let id = session(pool, exe, t, t + 60 * MIN).await;
    for (domain, a, b) in [
        ("docs.example.com", 0, 30),
        ("example.org", 30, 50),
        ("example.net", 50, 60),
    ] {
        site(pool, id, exe, domain, t + a * MIN, t + b * MIN).await;
    }
}
#[tokio::test]
async fn web_categories_agree_across_views() {
    let (_dir, pool) = fixture().await;
    let t = start();
    hour(&pool, t).await;
    let q = ActivityQueries::new(pool.clone());
    for projected in [false, true] {
        if projected {
            drain(&pool).await;
        }
        let day = q
            .load_day_summary_at(t + 60 * MIN, Locale::EnUs)
            .await
            .unwrap();
        let history = q
            .history_source(t, None, true, false, Locale::EnUs, None)
            .await
            .unwrap();
        let trends = q
            .trends(Some((t, t)), SeriesKind::Category, Locale::EnUs)
            .await
            .unwrap();
        assert_eq!(day.total_duration_ms, 60 * MIN);
        assert_eq!(day.apps.len(), 1);
        assert_eq!(day.apps[0].category, "utility");
        assert_eq!(day.apps[0].duration_ms, 60 * MIN);
        assert_eq!(history.records.len(), 1);
        assert_eq!(history.apps[0].2, 60 * MIN);
        let detail = q
            .history_source(
                t,
                Some("msedge.exe".into()),
                true,
                false,
                Locale::EnUs,
                None,
            )
            .await
            .unwrap();
        assert_eq!(detail.records.len(), 1);
        assert_eq!(
            (detail.records[0].start, detail.records[0].end),
            (t, t + HOUR_MS)
        );
        assert!(detail.category_segments.is_empty());
        let web = q
            .history_source(t, None, false, true, Locale::EnUs, None)
            .await
            .unwrap();
        assert_eq!(web.apps.iter().map(|a| a.2).sum::<i64>(), HOUR_MS);
        assert_eq!(web.apps.len(), 3);
        let encoded = serde_json::to_vec(&history).unwrap();
        let decoded: crate::HistoryDay = serde_json::from_slice(&encoded).unwrap();
        let parts = decoded.timeline_records(true);
        assert_eq!(
            parts
                .iter()
                .map(|p| (p.start - t, p.end - t))
                .collect::<Vec<_>>(),
            [(0, 30 * MIN), (30 * MIN, 50 * MIN), (50 * MIN, 60 * MIN)]
        );
        assert_eq!(history.dominant_records(false).len(), 1);
        assert_eq!(history.dominant_records(true).len(), 3);
        let actual: BTreeMap<_, _> = day
            .categories
            .iter()
            .map(|c| (c.id.as_str(), c.duration_ms / MIN))
            .collect();
        assert_eq!(
            actual,
            BTreeMap::from([("development", 30), ("video", 20), ("utility", 10)])
        );
        for c in &day.categories {
            let s = trends.series.iter().find(|s| s.key == c.id).unwrap();
            assert_eq!(s.daily[&0], c.duration_ms);
            assert_eq!(history.category_hours[&s.name][10], c.duration_ms);
            assert_eq!(c.hourly_duration_ms[10], c.duration_ms);
        }
    }
}

async fn totals(pool: &SqlitePool, at: i64) -> BTreeMap<String, i64> {
    let day = ActivityQueries::new(pool.clone())
        .load_day_summary_at(at, Locale::EnUs)
        .await
        .unwrap();
    let sums: BTreeMap<_, _> = day
        .categories
        .iter()
        .map(|c| (c.id.clone(), c.duration_ms))
        .collect();
    assert_eq!(sums.values().sum::<i64>(), day.total_duration_ms);
    assert_eq!(
        day.apps.iter().map(|a| a.duration_ms).sum::<i64>(),
        day.total_duration_ms
    );
    for i in 0..24 {
        assert_eq!(
            day.apps
                .iter()
                .map(|a| a.hourly_duration_ms[i])
                .sum::<i64>(),
            day.categories
                .iter()
                .map(|c| c.hourly_duration_ms[i])
                .sum::<i64>()
        );
    }
    sums
}

#[tokio::test]
async fn multiple_browsers_reject_unlinked_wrong_and_stale_sources() {
    let (_dir, pool) = fixture().await;
    let t = start();
    let edge = "msedge.exe";
    let mut ids = vec![];
    for (exe, a, b, domain) in [
        (edge, 0, 30, "example.com"),
        ("chrome.exe", 30, 50, "example.org"),
        ("firefox.exe", 50, 65, "example.net"),
        (edge, 65, 75, "example.net"),
    ] {
        let id = session(&pool, exe, t + a * MIN, t + b * MIN).await;
        ids.push(id);
        site(&pool, id, exe, domain, t + a * MIN, t + b * MIN).await;
    }
    site(&pool, 0, edge, "example.org", t, t + 75 * MIN).await;
    site(&pool, ids[0], "chrome.exe", "example.org", t, t + 30 * MIN).await;
    site(
        &pool,
        ids[0],
        edge,
        "example.com",
        t + 65 * MIN,
        t + 75 * MIN,
    )
    .await;
    let end = t + 75 * MIN;
    let expected = BTreeMap::from([
        ("development".into(), 30 * MIN),
        ("video".into(), 20 * MIN),
        ("learning".into(), 15 * MIN),
        ("utility".into(), 10 * MIN),
    ]);
    assert_eq!(totals(&pool, end).await, expected);
    drain(&pool).await;
    assert_eq!(totals(&pool, end).await, expected);
    let q = ActivityQueries::new(pool.clone());
    let day = q.load_day_summary_at(end, Locale::EnUs).await.unwrap();
    assert_eq!(
        day.apps
            .iter()
            .map(|a| (a.key.as_str(), a.duration_ms / MIN))
            .collect::<Vec<_>>(),
        [("msedge.exe", 40), ("chrome.exe", 20), ("firefox.exe", 15)]
    );
    pool.execute("DELETE FROM web_activity_segments WHERE normalized_domain='example.net'")
        .await
        .unwrap();
    assert_eq!(totals(&pool, end).await, expected);
    pool.execute("DELETE FROM sessions WHERE exe_name='chrome.exe'")
        .await
        .unwrap();
    let result = totals(&pool, end).await;
    assert_eq!(result.values().sum::<i64>(), 55 * MIN);
    assert!(!result.contains_key("video"));
}

#[tokio::test]
async fn recorded_switches_keep_titles_and_reject_late_observations_and_stops() {
    use crate::data::repositories::{
        sessions,
        web_activity::{end_active_segment_for_source, upsert_active_segment},
    };
    use crate::domain::web_activity::WebActivitySegmentInput;
    let (_dir, pool) = fixture().await;
    pool.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('web_activity_enabled','1')")
        .await
        .unwrap();
    let t = start();
    let mut observations = Vec::<WebActivitySegmentInput>::new();
    for (offset, kind, exe, profile, domain) in [
        (0, "edge", "msedge.exe", "A", "example.com"),
        (10_000, "chrome", "chrome.exe", "B", "example.org"),
        (20_000, "chrome", "chrome.exe", "C", "example.com"),
    ] {
        let at = t + offset;
        let id = sessions::start_session(&pool, kind, exe, profile, at, at)
            .await
            .unwrap()
            .unwrap();
        let observation = WebActivitySegmentInput {
            native_session_id: id,
            browser_client_id: profile.into(),
            browser_kind: kind.into(),
            browser_exe_name: exe.into(),
            domain: domain.into(),
            normalized_domain: domain.into(),
            url: None,
            title: None,
            favicon_url: None,
        };
        assert!(upsert_active_segment(&pool, &observation, at)
            .await
            .unwrap()
            .changed());
        if let Some(old) = observations.last() {
            assert!(!upsert_active_segment(&pool, old, at + 1)
                .await
                .unwrap()
                .changed());
            assert!(!end_active_segment_for_source(
                &pool,
                &old.browser_client_id,
                old.native_session_id,
                at + 2
            )
            .await
            .unwrap());
        }
        observations.push(observation);
    }
    let last = observations.last().unwrap();
    assert!(
        end_active_segment_for_source(&pool, "C", last.native_session_id, t + 25_000)
            .await
            .unwrap()
    );
    assert!(upsert_active_segment(&pool, last, t + 30_000)
        .await
        .unwrap()
        .changed());
    sessions::end_active_sessions(&pool, t + 80_000)
        .await
        .unwrap();
    let expected = BTreeMap::from([
        ("development".into(), 60_000),
        ("video".into(), 10_000),
        ("office".into(), 10_000),
    ]);
    assert_eq!(totals(&pool, t + 80_000).await, expected);
    let q = ActivityQueries::new(pool.clone());
    let history = q
        .history_source(t, None, true, false, Locale::EnUs, None)
        .await
        .unwrap();
    assert_eq!(history.records.len(), 3);
    assert_eq!(
        history.records[2].titles,
        vec![(t + 20_000, t + 80_000, "C".to_owned(), None)]
    );
    assert_eq!(
        history
            .timeline_records(true)
            .iter()
            .map(|r| r.end - r.start)
            .sum::<i64>(),
        80_000
    );
}

#[tokio::test]
async fn chrome_tabs_in_one_session_follow_the_saved_site_then_the_browser() {
    let (_dir, pool) = fixture().await;
    let t = start();
    let end = t + HOUR_MS;
    let id = session(&pool, "chrome.exe", t, end).await;
    for (name, lo, hi) in [
        ("example.com", 0, 30),
        ("example.org", 30, 50),
        ("example.net", 50, 60),
    ] {
        site(&pool, id, "chrome.exe", name, t + lo * MIN, t + hi * MIN).await;
    }
    let q = ActivityQueries::new(pool.clone());
    for (rule, expected) in [
        (
            r#"{"version":2,"category":"development"}"#,
            BTreeMap::from([
                ("development".into(), 30 * MIN),
                ("video".into(), 20 * MIN),
                ("office".into(), 10 * MIN),
            ]),
        ),
        (
            r#"{"version":2,"category":"office"}"#,
            BTreeMap::from([("office".into(), 40 * MIN), ("video".into(), 20 * MIN)]),
        ),
        (
            r#"{"version":2}"#,
            BTreeMap::from([("office".into(), 40 * MIN), ("video".into(), 20 * MIN)]),
        ),
    ] {
        sqlx::query("UPDATE settings SET value=? WHERE key='__web_site::example.com'")
            .bind(rule)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(totals(&pool, end).await, expected);
        let day = q
            .history_source(t, None, false, false, Locale::EnUs, None)
            .await
            .unwrap();
        assert_eq!(day.records.len(), 1);
        assert_eq!(day.records[0].key, "chrome.exe");
        assert_eq!(day.dominant_records(true).len(), 3);
    }
    pool.execute(r#"UPDATE settings SET value='{"category":"utility"}' WHERE key='__app_override::chrome.exe'"#).await.unwrap();
    assert_eq!(totals(&pool, end).await["utility"], 40 * MIN);
    pool.execute("DELETE FROM settings WHERE key='__app_override::chrome.exe'")
        .await
        .unwrap();
    assert_eq!(totals(&pool, end).await["other"], 40 * MIN);
}
#[tokio::test]
async fn overlap_is_local_and_independent_of_write_order() {
    let (_dir, pool) = fixture().await;
    let t = start();
    let exe = "msedge.exe";
    let id = session(&pool, exe, t, t + HOUR_MS).await;
    let mut sites = [
        ("example.com", 0, 30),
        ("docs.example.com", 0, 30),
        ("example.org", 20, 40),
    ];
    for _ in 0..2 {
        for (domain, a, b) in sites {
            site(&pool, id, exe, domain, t + a * MIN, t + b * MIN).await;
        }
        let sums = totals(&pool, t + HOUR_MS).await;
        assert_eq!(
            sums,
            BTreeMap::from([
                ("utility".into(), 30 * MIN),
                ("development".into(), 20 * MIN),
                ("video".into(), 10 * MIN)
            ])
        );
        let partial = totals(&pool, t + 35 * MIN).await;
        assert_eq!(partial["utility"], 10 * MIN);
        assert_eq!(partial["video"], 5 * MIN);
        sites.reverse();
        pool.execute("DELETE FROM web_activity_segments")
            .await
            .unwrap();
    }
    assert_eq!(totals(&pool, t + HOUR_MS).await["utility"], HOUR_MS);
}

#[tokio::test]
async fn saved_rules_reclassify_history_without_rewriting_sessions() {
    let (dir, pool) = fixture().await;
    let t = start();
    hour(&pool, t).await;
    let end = t + HOUR_MS;
    drain(&pool).await;
    pool.execute(r#"UPDATE settings SET value='{"version":2,"category":"utility"}' WHERE key='__web_site::example.com'"#).await.unwrap();
    assert_eq!(totals(&pool, end).await["utility"], 40 * MIN);
    pool.execute(r#"UPDATE settings SET value='{"version":2,"category":"development","exceptions":["docs.example.com"]}' WHERE key='__web_site::example.com';
        INSERT INTO settings(key,value) VALUES('__web_domain_override::docs.example.com','{"category":"learning"}')"#).await.unwrap();
    assert_eq!(totals(&pool, end).await["learning"], 30 * MIN);
    pool.execute(r#"UPDATE settings SET value='{"enabled":false,"category":"learning"}' WHERE key='__web_domain_override::docs.example.com'"#).await.unwrap();
    assert_eq!(totals(&pool, end).await["utility"], 40 * MIN);
    pool.execute(r#"UPDATE settings SET value='{"version":2,"category":"development"}' WHERE key='__web_site::example.com';
        DELETE FROM settings WHERE key='__web_domain_override::docs.example.com';
        INSERT OR REPLACE INTO settings(key,value) VALUES('web_activity_enabled','0')"#).await.unwrap();
    assert_eq!(totals(&pool, end).await["development"], 30 * MIN);
    pool.execute("INSERT INTO settings(key,value) VALUES('__deleted_category::development','1')")
        .await
        .unwrap();
    assert_eq!(totals(&pool, end).await["utility"], 40 * MIN);
    pool.execute("DELETE FROM settings WHERE key='__deleted_category::development'; DELETE FROM web_activity_segments").await.unwrap();
    pool.close().await;
    let pool = crate::open_database(&dir.path().join("patina.db"))
        .await
        .unwrap();
    assert_eq!(
        totals(&pool, end).await,
        BTreeMap::from([("utility".into(), HOUR_MS)])
    );
}

#[tokio::test]
async fn midnight_precise_tail_and_anonymous_web_time_conserve_each_day() {
    let (_dir, pool) = fixture().await;
    let t = start() + 14 * HOUR_MS;
    let exe = "msedge.exe";
    let id = session(&pool, exe, t - 20 * MIN, t + 20 * MIN).await;
    site(&pool, id, exe, "example.com", t - 10 * MIN, t + 5 * MIN).await;
    sqlx::query("INSERT INTO anonymous_activity(id,start_time,end_time,observed_until,is_web) VALUES('anon',?,?,?,1)").bind(t+20*MIN).bind(t+22*MIN).bind(t+22*MIN).execute(&pool).await.unwrap();
    let q = ActivityQueries::new(pool.clone());
    for projected in [false, true] {
        if projected {
            drain(&pool).await;
        }
        let s = q
            .trends(Some((t - MIN, t)), SeriesKind::Category, Locale::EnUs)
            .await
            .unwrap();
        let dev = s.series.iter().find(|s| s.key == "development").unwrap();
        assert_eq!(dev.daily, BTreeMap::from([(0, 10 * MIN), (1, 5 * MIN)]));
        let first = totals(&pool, t - 1).await;
        assert_eq!(first["development"], 10 * MIN - 1);
        let second = totals(&pool, t + HOUR_MS).await;
        assert_eq!(second["anonymous"], 2 * MIN);
        assert_eq!(second["utility"], 15 * MIN);
        assert_eq!(second["development"], 5 * MIN);
    }
}

#[tokio::test]
async fn native_links_precede_app_aliases_and_leave_other_projected_hours_intact() {
    let (_dir, pool) = fixture().await;
    let t = start();
    pool.execute(r#"INSERT INTO settings(key,value) VALUES('__app_link::chrome.exe','msedge.exe'),('__app_override::editor.exe','{"category":"development"}')"#).await.unwrap();
    hour(&pool, t).await;
    session(&pool, "editor.exe", t + HOUR_MS, t + HOUR_MS + 20 * MIN).await;
    let later = t + 2 * HOUR_MS;
    let id = session(&pool, "chrome.exe", later + 40 * MIN, later + HOUR_MS).await;
    site(
        &pool,
        id,
        "chrome.exe",
        "example.com",
        later + 40 * MIN,
        later + 50 * MIN,
    )
    .await;
    site(
        &pool,
        id,
        "msedge.exe",
        "example.org",
        later + 50 * MIN,
        later + HOUR_MS,
    )
    .await;
    drain(&pool).await;
    let sums = totals(&pool, later).await;
    assert_eq!(sums["development"], 50 * MIN);
    assert_eq!(sums.values().sum::<i64>(), 80 * MIN);
    let sums = totals(&pool, later + HOUR_MS).await;
    assert_eq!(sums["development"], 60 * MIN);
    assert_eq!(sums["utility"], 20 * MIN);
    assert_eq!(sums["video"], 20 * MIN);
    let q = ActivityQueries::new(pool.clone());
    let apps = q
        .trends(Some((t, t)), SeriesKind::App, Locale::EnUs)
        .await
        .unwrap();
    assert_eq!(
        apps.series
            .iter()
            .find(|s| s.key == "msedge.exe")
            .unwrap()
            .daily[&0],
        80 * MIN
    );
    pool.execute(
        r#"UPDATE settings SET value='{"track":false}' WHERE key='__app_override::chrome.exe'"#,
    )
    .await
    .unwrap();
    assert_eq!(
        totals(&pool, later + HOUR_MS).await.values().sum::<i64>(),
        80 * MIN
    );
}
#[tokio::test]
async fn live_web_expires_and_read_errors_are_retryable() {
    let (_dir, pool) = fixture().await;
    let t = start();
    let exe = "msedge.exe";
    let id = session(&pool, exe, t, t + HOUR_MS).await;
    site(&pool, id, exe, "example.com", t, t + MIN).await;
    pool.execute("UPDATE web_activity_segments SET end_time=NULL,duration=NULL")
        .await
        .unwrap();
    assert_eq!(
        totals(&pool, t + 2 * MIN).await["development"],
        MIN + 45_000
    );
    let q = ActivityQueries::new(pool.clone());
    pool.execute("ALTER TABLE web_activity_native_sessions RENAME TO unavailable_links")
        .await
        .unwrap();
    assert!(q
        .load_day_summary_at(t + 2 * MIN, Locale::EnUs)
        .await
        .is_err());
    pool.execute("ALTER TABLE unavailable_links RENAME TO web_activity_native_sessions")
        .await
        .unwrap();
    assert_eq!(totals(&pool, t + 2 * MIN).await["utility"], 15_000);
}
#[tokio::test]
#[ignore = "manual comparison of cold and repeated activity queries"]
async fn measure_category_queries() {
    let (_dir, pool) = fixture().await;
    let t = start();
    for d in 0..90 {
        hour(&pool, t + d * 24 * HOUR_MS).await;
    }
    drain(&pool).await;
    let q = ActivityQueries::new(pool.clone());
    for with_web in [true, false] {
        if !with_web {
            pool.execute("DELETE FROM web_activity_segments")
                .await
                .unwrap();
        }
        for n in [1, 30, 90] {
            let range = Some((t, t + (n - 1) * 24 * HOUR_MS));
            let mut times = vec![];
            for _ in 0..6 {
                let timer = std::time::Instant::now();
                let s = q
                    .trends(range, SeriesKind::Category, Locale::EnUs)
                    .await
                    .unwrap();
                times.push(timer.elapsed().as_micros());
                assert_eq!(
                    s.series.iter().flat_map(|s| s.daily.values()).sum::<i64>(),
                    n * 60 * MIN
                );
            }
            let first = times.remove(0);
            times.sort();
            eprintln!(
                "web={with_web} days={n} first_us={first} median_us={}",
                times[2]
            );
        }
    }
}

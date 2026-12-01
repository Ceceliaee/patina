use super::fixture::Error;
use chrono::{Local, TimeZone};
use patina_activity::{open_database, ActivityQueries, Locale};
use sqlx::SqlitePool;

const MIN: i64 = 60_000;
fn time(day: u32, h: u32, m: u32) -> i64 {
    Local
        .with_ymd_and_hms(2024, 3, day, h, m, 0)
        .earliest()
        .unwrap()
        .timestamp_millis()
}
async fn session(
    db: &SqlitePool,
    exe: &str,
    name: &str,
    start: i64,
    end: i64,
    title: &str,
) -> Result<i64, Error> {
    Ok(sqlx::query("INSERT INTO sessions(exe_name,app_name,start_time,end_time,duration,window_title) VALUES(?,?,?,?,?,?)")
        .bind(exe).bind(name).bind(start).bind(end).bind(end-start).bind(title).execute(db).await?.last_insert_rowid())
}
async fn sample(db: &SqlitePool, id: i64, start: i64, end: i64, title: &str) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO session_title_samples(session_id,start_time,end_time,title) VALUES(?,?,?,?)",
    )
    .bind(id)
    .bind(start)
    .bind(end)
    .bind(title)
    .execute(db)
    .await?;
    Ok(())
}

#[tokio::test]
async fn capture_switch_shares_classification_policy_and_keeps_historical_titles(
) -> Result<(), Error> {
    use patina_activity::{AppEdit, Classification};
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("capture.db")).await?;
    let rules = Classification::new(db.clone());
    let queries = ActivityQueries::new(db.clone());
    let start = time(14, 9, 0);
    let range = Some((start, start));
    let read = || queries.title_usage(range, Locale::EnUs, None);
    for (i, exe) in ["editor.exe", "renderer.game", "reader.exe"]
        .into_iter()
        .enumerate()
    {
        let t = start + (i as i64) * MIN;
        let id = session(&db, exe, exe, t, t + MIN, "Budget").await?;
        sample(&db, id, t, t + MIN, "Budget").await?;
    }
    sqlx::query("INSERT INTO settings(key,value) VALUES('__app_link::renderer.game','editor.exe'),('__app_override::editor.exe','{\"displayName\":\"Work\",\"category\":\"office\"}')").execute(&db).await?;
    let before = read().await?;
    assert!(before.titles_enabled);
    assert_eq!(before.rows[0].duration, 2 * MIN);
    let live_start = Local::now().timestamp_millis() - MIN;
    let live = session(
        &db,
        "editor.exe",
        "Editor",
        live_start,
        live_start + MIN,
        "Draft",
    )
    .await?;
    sqlx::query("UPDATE sessions SET end_time=NULL WHERE id=?")
        .bind(live)
        .execute(&db)
        .await?;
    sqlx::query(
        "INSERT INTO session_title_samples(session_id,start_time,title) VALUES(?,?,'Draft')",
    )
    .bind(live)
    .bind(live_start)
    .execute(&db)
    .await?;
    let set = |value| rules.edit_app("editor.exe".into(), AppEdit::CaptureTitles(value));
    set(false).await?;
    let live_state: (Option<i64>, String, Option<i64>) = sqlx::query_as(
        "SELECT s.end_time,s.window_title,t.end_time FROM sessions s JOIN session_title_samples t ON t.session_id=s.id WHERE s.id=?"
    ).bind(live).fetch_one(&db).await?;
    assert!(live_state.0.is_none() && live_state.1.is_empty());
    assert!(live_state.2.is_some_and(|end| end >= live_start));
    let after = read().await?;
    assert!(!after.capture["editor.exe"]);
    assert!(after.capture["reader.exe"] && after.capture["renderer.game"]);
    assert_eq!(after.rows[0].duration, before.rows[0].duration);
    assert_eq!(after.rows[0].title, before.rows[0].title);
    assert_eq!(
        after.rows[0].intervals.len(),
        before.rows[0].intervals.len()
    );
    let loaded = rules.load_classification_rules().await?;
    let mut member = loaded
        .apps
        .into_iter()
        .find(|a| a.exe == "renderer.game")
        .unwrap();
    assert!(member.titles && member.track);
    member.titles = false;
    rules
        .save_classification_rules(vec![member], None, vec![], vec![])
        .await?;
    assert!(!read().await?.capture["renderer.game"]);
    set(true).await?;
    let restored = read().await?;
    assert!(restored.capture["editor.exe"] && !restored.capture["renderer.game"]);
    rules
        .edit_app("renderer.game".into(), AppEdit::CaptureTitles(true))
        .await?;
    assert!(read().await?.capture["renderer.game"]);
    let loaded = rules.load_classification_rules().await?;
    let app = loaded.apps.iter().find(|a| a.exe == "editor.exe").unwrap();
    assert!(app.titles && app.track);
    assert_eq!((&*app.name, &*app.category), ("Work", "office"));
    sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES('title_recording_enabled','0')")
        .execute(&db)
        .await?;
    assert!(!read().await?.titles_enabled);
    assert!(set(false).await.is_err());
    Ok(())
}
#[tokio::test]
async fn ranking_matches_details_across_dates_sources_and_visibility() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("sample.db")).await?;
    let q = ActivityQueries::new(db.clone());
    let locale = Locale::EnUs;
    let range = Some((time(10, 0, 0), time(16, 12, 0)));
    for (day, mins) in [(11, 32), (12, 26), (13, 45), (14, 21)] {
        let start = time(day, 9, 0);
        let id = session(
            &db,
            "excel.exe",
            "Sheet",
            start,
            start + mins * MIN,
            "月度预算.xlsx - Excel",
        )
        .await?;
        sample(&db, id, start, start + mins * MIN, "月度预算.xlsx - Excel").await?;
    }
    let start = time(14, 13, 0);
    let id = session(
        &db,
        "reader.exe",
        "Reader",
        start,
        start + 77_000,
        "last title",
    )
    .await?;
    sample(&db, id, start, start + 6_000, "Reader").await?;
    sample(&db, id, start + 6_000, start + 58_000, "月度预算.xlsx").await?;
    sample(&db, id, start + 58_000, start + 76_000, "Reader").await?;
    let report = q.title_usage(range, locale, None).await?;
    assert_eq!(report.rows.len(), 2);
    assert_eq!(
        (report.rows[0].duration, report.rows[0].intervals.len()),
        (124 * MIN, 4)
    );
    assert_eq!(report.rows[0].title, report.rows[1].title);
    assert_eq!(report.rows[1].duration, 52_000);
    assert_eq!(
        report.rows[0].duration,
        report.rows[0]
            .intervals
            .iter()
            .map(|i| i.duration)
            .sum::<i64>()
    );
    let day = q
        .history_source(start, Some("reader.exe".into()), true, false, locale, None)
        .await?;
    assert_eq!(
        day.records[0].titles,
        vec![(start + 6000, start + 58000, "月度预算.xlsx".into(), None)]
    );
    assert_eq!(day.records[0].end - day.records[0].start, 77_000);
    assert_eq!(
        q.title_usage(Some((start, start)), locale, None)
            .await?
            .rows[0]
            .duration,
        21 * MIN
    );

    let raw: String = sqlx::query_scalar("SELECT window_title FROM sessions WHERE id=?")
        .bind(id)
        .fetch_one(&db)
        .await?;
    assert_eq!(raw, "last title");
    sqlx::query("INSERT INTO settings(key,value) VALUES('__app_override::excel.exe','{\"track\":false,\"enabled\":false}') ON CONFLICT(key) DO UPDATE SET value=excluded.value").execute(&db).await?;
    assert_eq!(q.title_usage(range, locale, None).await?.rows.len(), 1);
    sqlx::query("DELETE FROM settings WHERE key='__app_override::excel.exe'")
        .execute(&db)
        .await?;
    assert_eq!(q.title_usage(range, locale, None).await?.rows.len(), 2);
    let pure_start = start + 2 * MIN;
    let pure = session(
        &db,
        "chat.exe",
        "Chat",
        pure_start,
        pure_start + MIN,
        "Chat",
    )
    .await?;
    sample(&db, pure, pure_start, pure_start + MIN, "Chat").await?;
    let pure_day = q
        .history_source(start, Some("chat.exe".into()), true, false, locale, None)
        .await?;
    assert_eq!(pure_day.records.len(), 1);
    assert!(pure_day.records[0].titles.is_empty());
    assert_eq!(
        pure_day.apps.iter().find(|a| a.0 == "chat.exe").unwrap().2,
        MIN
    );
    sqlx::query("DELETE FROM sessions WHERE id=?")
        .bind(id)
        .execute(&db)
        .await?;
    assert_eq!(q.title_usage(range, locale, None).await?.rows.len(), 1);
    Ok(())
}

#[tokio::test]
async fn local_names_filter_both_views_of_existing_native_sessions() -> Result<(), Error> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static LOADS: AtomicUsize = AtomicUsize::new(0);
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("sample.db")).await?;
    let start = time(14, 9, 0);
    let guide = "《星布谷地》设备推荐清单-星布谷地社区-米游社";
    for (i, (exe, name, title)) in [
        ("Weixin.exe", "Weixin", "微信"),
        ("PetitPlanet.exe", "", "星布谷地"),
        ("Chrome.exe", "Google Chrome", guide),
        ("Chrome.exe", "Google Chrome", "微信"),
        ("Weixin.exe", "Weixin", "项目讨论 - 微信"),
    ]
    .into_iter()
    .enumerate()
    {
        let a = start + i as i64 * MIN;
        let id = session(&db, exe, name, a, a + MIN, title).await?;
        sample(&db, id, a, a + MIN, title).await?;
    }
    let q = ActivityQueries::new(db.clone()).with_title_aliases(|| {
        LOADS.fetch_add(1, Ordering::SeqCst);
        Ok([
            ("weixin.exe".into(), vec!["微信".into()]),
            ("petitplanet.exe".into(), vec!["星布谷地".into()]),
        ]
        .into())
    });
    let report = q
        .title_usage(Some((start, start)), Locale::EnUs, None)
        .await?;
    let day = q
        .history_source(start, None, true, false, Locale::EnUs, None)
        .await?;
    assert_eq!(LOADS.load(Ordering::SeqCst), 1);
    let mut expected = vec![guide, "微信", "项目讨论"];
    expected.sort();
    let mut ranked: Vec<_> = report.rows.iter().map(|r| r.title.as_str()).collect();
    ranked.sort();
    assert_eq!(ranked, expected);
    let mut detailed: Vec<_> = day
        .records
        .iter()
        .flat_map(|r| r.titles.iter().map(|t| t.2.as_str()))
        .collect();
    detailed.sort();
    assert_eq!(detailed, expected);
    assert_eq!(
        report.rows.iter().find(|r| r.title == "微信").unwrap().app,
        "chrome.exe"
    );
    assert_eq!(day.apps.iter().map(|a| a.2).sum::<i64>(), 5 * MIN);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM session_title_samples WHERE title IN ('星布谷地', '微信')"
        )
        .fetch_one(&db)
        .await?,
        3
    );
    sqlx::query("INSERT INTO import_batches(id,imported_at,source_name,source_kind,source_fingerprint) VALUES('remote',0,'fixture','csv','remote')")
        .execute(&db).await?;
    sqlx::query("INSERT INTO import_exact_sessions(batch_id,fingerprint,exe_name,app_name,window_title,start_time,end_time,duration)
        VALUES('remote','remote-session','Weixin.exe','Weixin','微信',?1,?1+60000,60000)")
        .bind(start + 6 * MIN).execute(&db).await?;
    let report = q
        .title_usage(Some((start, start)), Locale::EnUs, None)
        .await?;
    let remote = report
        .rows
        .iter()
        .find(|r| r.title == "微信" && r.app == "weixin.exe")
        .unwrap();
    assert_eq!(remote.duration, MIN);
    let day = q
        .history_source(
            start,
            Some("weixin.exe".into()),
            true,
            false,
            Locale::EnUs,
            None,
        )
        .await?;
    assert!(day
        .records
        .iter()
        .any(|r| r.start == start + 6 * MIN && r.titles[0].2 == "微信"));
    Ok(())
}

#[tokio::test]
async fn original_and_custom_names_follow_the_source_through_linking() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("sample.db")).await?;
    let q = ActivityQueries::new(db.clone());
    let start = time(14, 9, 0);
    let id = session(
        &db,
        "assistant.exe",
        "ChatGPT",
        start,
        start + 7 * MIN,
        "ChatGPT",
    )
    .await?;
    for (offset, raw) in [
        "ChatGPT",
        "方案讨论 - ChatGPT",
        "Codex",
        "方案讨论 - Codex",
        "设置 - 示例库 - ChatGPT 1.2.3",
        "设置 - 另一库 - ChatGPT 2.3",
        "设置 - 示例库 - ChatGPT 2.3",
    ]
    .iter()
    .enumerate()
    {
        let a = start + offset as i64 * MIN;
        sample(&db, id, a, a + MIN, raw).await?;
    }
    sqlx::query("INSERT INTO settings(key,value) VALUES('__app_override::assistant.exe',?)")
        .bind(r#"{"displayName":"Codex"}"#)
        .execute(&db)
        .await?;
    let range = Some((start, start));
    let r = q.title_usage(range, Locale::EnUs, None).await?;
    assert_eq!(r.rows.len(), 3);
    assert_eq!(
        (&*r.rows[0].name, &*r.rows[0].title, r.rows[0].duration),
        ("Codex", "方案讨论", 2 * MIN)
    );
    assert_eq!(r.rows[0].intervals.len(), 2);
    assert_eq!(
        r.rows
            .iter()
            .find(|r| r.title == "设置 - 示例库")
            .unwrap()
            .duration,
        2 * MIN
    );
    let day = q
        .history_source(
            start,
            Some("assistant.exe".into()),
            true,
            false,
            Locale::EnUs,
            None,
        )
        .await?;
    assert_eq!(day.records[0].titles.len(), 5);
    assert_eq!(day.records[0].end - day.records[0].start, 7 * MIN);
    sqlx::query("INSERT INTO settings(key,value) VALUES('__app_link::helper.exe','assistant.exe')")
        .execute(&db)
        .await?;
    let linked = session(
        &db,
        "helper.exe",
        "Helper",
        start + 8 * MIN,
        start + 9 * MIN,
        "Codex - Helper",
    )
    .await?;
    sample(
        &db,
        linked,
        start + 8 * MIN,
        start + 9 * MIN,
        "Codex - Helper",
    )
    .await?;
    let r = q.title_usage(range, Locale::EnUs, None).await?;
    let kept = r.rows.iter().find(|r| r.title == "Codex").unwrap();
    assert_eq!(
        (&*kept.app, &*kept.intervals[0].source),
        ("assistant.exe", "helper.exe")
    );
    let a = start + 9 * MIN;
    for (exe, name, caption, offset) in [
        ("assistant.exe", "ChatGPT", "项目讨论 - ChatGPT", 0),
        ("helper.exe", "Helper", "项目讨论 - Helper", MIN),
    ] {
        let begin = a + offset;
        let id = session(&db, exe, name, begin, begin + MIN, caption).await?;
        sample(&db, id, begin, begin + MIN, caption).await?;
    }
    let report = q.title_usage(range, Locale::EnUs, None).await?;
    let project = report.rows.iter().find(|r| r.title == "项目讨论").unwrap();
    assert_eq!(project.duration, 2 * MIN);
    assert_eq!(
        project
            .intervals
            .iter()
            .map(|i| i.source.as_str())
            .collect::<Vec<_>>(),
        ["helper.exe", "assistant.exe"]
    );
    Ok(())
}

#[tokio::test]
async fn import_yields_to_native_and_anonymous_time_even_without_a_visible_title(
) -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("sample.db")).await?;
    let start = time(10, 8, 0);
    sqlx::query("INSERT INTO import_batches(id,imported_at,source_name,source_kind,source_fingerprint) VALUES('batch',0,'fixture','csv','fixture')").execute(&db).await?;
    sqlx::query("INSERT INTO import_exact_sessions(batch_id,fingerprint,exe_name,app_name,window_title,start_time,end_time,duration)
        VALUES('batch','exact','reader.exe','Reader','Paper - Reader',?1,?1+240000,240000)").bind(start).execute(&db).await?;
    session(
        &db,
        "editor.exe",
        "Editor",
        start + MIN,
        start + 2 * MIN,
        "",
    )
    .await?;
    sqlx::query("INSERT INTO anonymous_activity(id,start_time,end_time,observed_until,is_web) VALUES('redacted',?1+120000,?1+180000,?1+180000,0)").bind(start).execute(&db).await?;
    let q = ActivityQueries::new(db);
    let r = q
        .title_usage(Some((start, start)), Locale::EnUs, None)
        .await?;
    assert_eq!(r.rows.len(), 1);
    let row = &r.rows[0];
    assert_eq!(
        (&*row.title, row.duration, row.intervals.len()),
        ("Paper", 2 * MIN, 1)
    );
    let visit = &row.intervals[0];
    assert_eq!(
        (visit.start, visit.end, visit.duration),
        (start, start + 4 * MIN, 2 * MIN)
    );
    Ok(())
}

#[tokio::test]
async fn title_visits_follow_the_same_groups_as_app_details() -> Result<(), Error> {
    use patina_activity_model::window_titles::GroupTitles;

    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("titles.db")).await?;
    let q = ActivityQueries::new(db.clone());
    let start = time(11, 12, 27);
    let title = "《星布谷地》设备推荐清单-星布谷地社区-米游社";
    for (a, b, caption) in [
        (-2000, -1000, "米游社"),
        (-1000, 0, "星布谷地社区-米游社"),
        (0, 13_000, title),
        (16_000, 17_000, title),
        (19_000, 79_000, title),
        (150_000, 160_000, title),
        (161_000, 162_000, "另一篇文章"),
        (162_000, 170_000, title),
    ] {
        let id = session(
            &db,
            "chrome.exe",
            "Google Chrome",
            start + a,
            start + b,
            caption,
        )
        .await?;
        sample(&db, id, start + a, start + b, caption).await?;
    }
    let day = Some((start, start));
    let visits = |report: patina_activity_model::window_titles::TitleReport| {
        report
            .rows
            .into_iter()
            .find(|r| r.title == title)
            .unwrap()
            .intervals
            .into_iter()
            .map(|i| (i.start - start, i.end - start, i.duration))
            .collect::<Vec<_>>()
    };
    sqlx::query(
        "INSERT OR REPLACE INTO settings(key,value) VALUES('timeline_merge_gap_secs','60')",
    )
    .execute(&db)
    .await?;
    let report = q.title_usage(day, Locale::EnUs, None).await?;
    assert_eq!(report.rows[0].duration, 92_000);
    let actual = visits(report);
    assert_eq!(
        actual,
        [
            (162_000, 170_000, 8000),
            (150_000, 160_000, 10_000),
            (0, 79_000, 74_000)
        ]
    );

    let details = q
        .history_source(
            start,
            Some("chrome.exe".into()),
            true,
            false,
            Locale::EnUs,
            None,
        )
        .await?;
    let mut groups = std::collections::BTreeMap::<_, GroupTitles>::new();
    for record in details.records {
        let group = groups.entry(record.group_id).or_default();
        group.record_activity(record.start, record.end);
        for (a, b, text, url) in record.titles {
            group.record_title(a, b, &text, url.as_deref());
        }
    }
    let mut expected = groups
        .into_values()
        .flat_map(GroupTitles::into_runs)
        .filter(|run| run.title == title)
        .map(|run| (run.start - start, run.end - start, run.duration))
        .collect::<Vec<_>>();
    expected.sort_by_key(|run| std::cmp::Reverse(run.0));
    assert_eq!(actual, expected);

    sqlx::query("UPDATE settings SET value='180' WHERE key='timeline_merge_gap_secs'")
        .execute(&db)
        .await?;
    assert_eq!(
        visits(q.title_usage(day, Locale::EnUs, None).await?),
        [(162_000, 170_000, 8000), (0, 160_000, 84_000)]
    );
    Ok(())
}

#[tokio::test]
#[ignore = "synthetic range benchmark"]
async fn title_range_measurement() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("benchmark.db")).await?;
    let base = time(1, 0, 0);
    sqlx::query("WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<11999)
        INSERT INTO sessions(exe_name,app_name,start_time,end_time,duration,window_title)
        SELECT 'editor.exe','Editor',?1+(i/400)*86400000+(i%400)*60000,?1+(i/400)*86400000+(i%400)*60000+50000,50000,'Editor' FROM n")
        .bind(base).execute(&db).await?;
    sqlx::query(
        "INSERT INTO session_title_samples(session_id,start_time,end_time,title)
        SELECT id,start_time,end_time,printf('Document %04d - Editor',id%2000) FROM sessions",
    )
    .execute(&db)
    .await?;
    let q = ActivityQueries::new(db);
    for days in [7, 30] {
        let t = std::time::Instant::now();
        let r = q
            .title_usage(Some((base, time(days, 12, 0))), Locale::EnUs, None)
            .await?;
        let intervals: usize = r.rows.iter().map(|row| row.intervals.len()).sum();
        assert_eq!(intervals, days as usize * 400);
        println!(
            "{days}d: {intervals} intervals, {} titles, {:?}",
            r.rows.len(),
            t.elapsed()
        );
    }
    Ok(())
}

#[tokio::test]
async fn title_samples_stop_at_midnight_and_the_last_observation() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("sample.db")).await?;
    let q = ActivityQueries::new(db.clone());
    let locale = Locale::EnUs;
    let start = time(12, 17, 50);
    let id = session(&db, "excel.exe", "Excel", start, start + 40 * MIN, "B").await?;
    sample(&db, id, start, start + 20 * MIN, "A").await?;
    sample(&db, id, start + 20 * MIN, start + 40 * MIN, "B").await?;
    let range = Some((start, start));
    let titles = q.title_usage(range, locale, None).await?;
    assert_eq!(
        titles
            .rows
            .iter()
            .map(|r| (r.title.as_str(), r.duration))
            .collect::<Vec<_>>(),
        [("A", 20 * MIN), ("B", 20 * MIN)]
    );
    let old = session(
        &db,
        "legacy.exe",
        "Legacy",
        start,
        start + MIN,
        "Never sampled",
    )
    .await?;
    let midnight = time(13, 0, 0);
    let cross = session(
        &db,
        "reader.exe",
        "Reader",
        midnight - MIN,
        midnight + MIN,
        "Read",
    )
    .await?;
    sample(&db, cross, midnight - MIN, midnight + MIN, "Read").await?;
    let before = session(
        &db,
        "another.exe",
        "Another",
        midnight - MIN,
        midnight,
        "Previous day",
    )
    .await?;
    sample(&db, before, midnight - MIN, midnight, "Previous day").await?;
    let next = Some((midnight, midnight));
    let both = q.title_usage(Some((start, midnight)), locale, None).await?;
    let nights = &both
        .rows
        .iter()
        .find(|r| r.title == "Read")
        .unwrap()
        .intervals;
    assert_eq!(
        nights
            .iter()
            .map(|i| (i.start, i.end, i.duration))
            .collect::<Vec<_>>(),
        [
            (midnight, midnight + MIN, MIN),
            (midnight - MIN, midnight, MIN)
        ]
    );
    let clipped = q.title_usage(next, locale, None).await?;
    assert_eq!(clipped.rows.len(), 1);
    assert_eq!(clipped.rows[0].duration, MIN);
    assert_eq!(clipped.rows[0].intervals[0].start, midnight);
    let legacy_day = q
        .history_source(start, Some("legacy.exe".into()), true, false, locale, None)
        .await?;
    assert_eq!(legacy_day.records.len(), 1);
    assert!(legacy_day.records[0].titles.is_empty());
    for i in 0..6 {
        let begin = time(13, 10, i);
        let id = session(&db, "reader.exe", "Reader", begin, begin + 20_000, "Short").await?;
        sample(&db, id, begin, begin + 20_000, "Short").await?;
    }
    sqlx::query("UPDATE sessions SET end_time=NULL WHERE id=?")
        .bind(old)
        .execute(&db)
        .await?;
    sample(&db, old, start, start + MIN, "Live").await?;
    let r = q.title_usage(range, locale, Some(start + 15_000)).await?;
    assert_eq!(
        r.rows.iter().find(|r| r.title == "Live").unwrap().duration,
        15000
    );
    assert_eq!(
        q.title_usage(next, locale, None)
            .await?
            .rows
            .iter()
            .find(|r| r.title == "Short")
            .unwrap()
            .duration,
        120_000
    );
    Ok(())
}

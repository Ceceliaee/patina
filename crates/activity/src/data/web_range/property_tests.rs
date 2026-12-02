use chrono::TimeZone;

#[tokio::test]
async fn generated_short_web_titles_keep_their_own_intervals_and_untitled_gaps() {
    let directory = tempfile::tempdir().unwrap();
    let pool = crate::open_database(&directory.path().join("patina.db"))
        .await
        .unwrap();
    let queries = crate::ActivityQueries::new(pool.clone());
    let group = crate::domain::web_links::group_key("example.com");
    let noon = chrono::Local
        .with_ymd_and_hms(2024, 12, 1, 12, 0, 0)
        .single()
        .unwrap()
        .timestamp_millis();
    let facts = [
        (0, 100, Some("First")),
        (100, 320, None),
        (560, 800, Some("Second")),
        (800, 870, Some("First")),
    ];
    for mask in 0..1_u32 << facts.len() {
        let start = noon + i64::from(mask) * 86_400_000;
        let mut expected = Vec::new();
        for (bit, &(lo, hi, title)) in facts.iter().enumerate() {
            if mask & (1 << bit) == 0 {
                continue;
            }
            sqlx::query("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,
                 domain,normalized_domain,title,start_time,end_time,duration,created_at,updated_at)
                 VALUES('a','chromium','chrome.exe','docs.example.com','docs.example.com',?,?,?,?,?,?)")
                .bind(title).bind(start+lo).bind(start+hi).bind(hi-lo).bind(start+lo).bind(start+hi)
                .execute(&pool).await.unwrap();
            expected.push((lo, hi, title.map(|text| (lo, hi, text))));
        }
        let total: i64 = expected.iter().map(|(lo, hi, _)| hi - lo).sum();
        for target in [None, Some(group.clone())] {
            let day = queries
                .history_source(start, target, true, true, crate::Locale::EnUs, None)
                .await
                .unwrap();
            let mut actual = Vec::new();
            for row in &day.records {
                assert_eq!(row.group_duration, total, "mask {mask}");
                assert!(row.titles.len() <= 1);
                let title = row
                    .titles
                    .first()
                    .map(|(lo, hi, text, _)| (lo - start, hi - start, text.as_str()));
                actual.push((row.start - start, row.end - start, title));
            }
            actual.sort_by_key(|row| row.0);
            assert_eq!(actual, expected, "mask {mask}");
        }
    }
    pool.close().await;
}

#[tokio::test]
async fn generated_web_intervals_agree_across_overview_history_and_trends() {
    let directory = tempfile::tempdir().unwrap();
    let pool = crate::open_database(&directory.path().join("patina.db"))
        .await
        .unwrap();
    let queries = crate::ActivityQueries::new(pool.clone());
    let noon = chrono::Local
        .with_ymd_and_hms(2024, 12, 1, 12, 0, 0)
        .single()
        .unwrap()
        .timestamp_millis();
    let group = crate::domain::web_links::group_key("example.com");
    let intervals = [
        ("a", 0, 2),
        ("a", 1, 3),
        ("a", 0, 2),
        ("a", 4, 5),
        ("b", 0, 2),
        ("b", 3, 4),
    ];
    for mask in 0..1_u32 << intervals.len() {
        let start = noon + i64::from(mask) * 86_400_000;
        let mut occupied = [[false; 5]; 2];
        for (bit, &(source, begin, end)) in intervals.iter().enumerate().rev() {
            if mask & (1 << bit) == 0 {
                continue;
            }
            occupied[usize::from(source == "b")][begin..end].fill(true);
            let begin_ms = start + begin as i64 * 1000;
            let end_ms = start + end as i64 * 1000;
            sqlx::query(
                "INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,
                 domain,normalized_domain,start_time,end_time,duration,created_at,updated_at)
                 VALUES(?,'chromium','chrome.exe','docs.example.com','docs.example.com',?,?,?,?,?)",
            )
            .bind(source)
            .bind(begin_ms)
            .bind(end_ms)
            .bind(end_ms - begin_ms)
            .bind(begin_ms)
            .bind(end_ms)
            .execute(&pool)
            .await
            .unwrap();
        }
        let expected: i64 = occupied
            .iter()
            .flatten()
            .map(|&b| i64::from(b) * 1000)
            .sum();
        let locale = crate::Locale::EnUs;
        let day = queries
            .history_source(start, None, true, true, locale, None)
            .await
            .unwrap();
        let detail = queries
            .history_source(start, Some(group.clone()), true, true, locale, None)
            .await
            .unwrap();
        let trends = queries
            .trends(Some((start, start)), crate::SeriesKind::Web, locale)
            .await
            .unwrap();
        let daily: i64 = trends
            .series
            .iter()
            .flat_map(|series| series.daily.values())
            .sum();
        let details: i64 = detail.records.iter().map(|row| row.end - row.start).sum();
        assert_eq!(
            [
                day.hours.iter().sum(),
                day.apps.iter().map(|app| app.2).sum(),
                details,
                daily
            ],
            [expected; 4],
            "mask {mask:06b}"
        );
    }
    pool.close().await;
}

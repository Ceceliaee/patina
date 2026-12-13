use super::*;
use crate::data::repositories::anonymous_activity;
use crate::domain::web_activity::WEB_ACTIVITY_OBSERVATION_TTL_MS;
use serde_json::json;

const PAGE: &str = "https://example.org/page";
const STOP: &str = "about:blank";

#[derive(Default)]
struct Receiver {
    runtime: WebActivityRuntimeState,
    tracking: TrackingRuntimeSnapshotState,
    titles: TitleRecordingRuntimeState,
}

impl Receiver {
    async fn observe(
        &self,
        pool: &SqlitePool,
        at: i64,
        kind: Option<&str>,
        client: Option<&str>,
        url: &str,
    ) -> WebActivityChange {
        let mut payload = json!({"protocolVersion": 1, "url": url, "incognito": false});
        if url != STOP {
            payload["title"] = json!("Page");
        }
        if let Some(kind) = kind {
            payload["browserKind"] = json!(kind);
        }
        if let Some(client) = client {
            payload["browserClientId"] = json!(client);
        }
        self.submit(pool, at, payload).await.unwrap()
    }

    async fn submit(
        &self,
        pool: &SqlitePool,
        at: i64,
        payload: serde_json::Value,
    ) -> Result<WebActivityChange, String> {
        record_active_tab(
            WebActivityContext {
                runtime: &self.runtime,
                tracking: &self.tracking,
                titles: Some(&self.titles),
            },
            &SqliteWebActivityStore::new(pool.clone()),
            &WebActivitySettings {
                enabled: true,
                token: String::new(),
            },
            serde_json::from_value(payload).unwrap(),
            at,
            0,
        )
        .await
    }

    async fn start(&self, exe: &str, anonymous: bool) -> (SqlitePool, i64) {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        for migration in db_schema::tracker_migrations() {
            pool.execute(migration.sql).await.unwrap();
        }
        if anonymous {
            crate::data::repositories::tracker_settings::save_setting_value(
                &pool,
                "__web_domain_override::example.org",
                r#"{"enabled":false}"#,
            )
            .await
            .unwrap();
        }
        let start = crate::platform::clock::unix_timestamp_millis_i64() - 2_000;
        self.focus(&pool, exe, start).await;
        (pool, start)
    }

    async fn switch_from_firefox(&self, exe: &str, anonymous: bool) -> (SqlitePool, i64) {
        let (pool, first) = self.start("firefox.exe", anonymous).await;
        assert!(self
            .observe(&pool, first, None, None, "https://example.net/previous")
            .await
            .changed());
        // The first stop never reached the receiver. Only the native focus change did.
        let switch = first + 500;
        crate::data::repositories::sessions::end_active_sessions(&pool, switch)
            .await
            .unwrap();
        self.focus(&pool, exe, switch).await;
        (pool, switch)
    }

    async fn focus(&self, pool: &SqlitePool, exe: &str, start: i64) {
        let mut snapshot = edge_snapshot(start);
        snapshot.window.exe_name = exe.into();
        let native = snapshot.active_session.as_mut().unwrap();
        native.exe_name = exe.into();
        native.start_time = start;
        native.id =
            crate::data::repositories::sessions::start_session(pool, exe, exe, "", start, start)
                .await
                .unwrap()
                .unwrap();
        self.tracking.replace(snapshot);
    }
}

#[tokio::test]
async fn late_firefox_stop_preserves_anonymous_chromium_time_until_its_own_stop() {
    for (exe, kind) in [("chrome.exe", "chrome"), ("msedge.exe", "edge")] {
        for delayed in [false, true] {
            let host = Receiver::default();
            let (pool, start) = host.switch_from_firefox(exe, true).await;
            let owner = Some("current-profile");
            let kind = Some(kind);
            assert!(host
                .observe(&pool, start, kind, owner, PAGE)
                .await
                .changed());
            if delayed {
                assert!(!host
                    .observe(&pool, start + 100, None, None, STOP)
                    .await
                    .changed());
                assert!(!host
                    .observe(&pool, start + 200, kind, Some("old-profile"), STOP)
                    .await
                    .changed());
            }
            let snapshot = host.tracking.snapshot().unwrap();
            assert!(host
                .titles
                .is_anonymous_web(snapshot.source_window(), start + 300));
            anonymous_activity::observe(&pool, start + 500, true)
                .await
                .unwrap();
            assert!(host
                .observe(&pool, start + 800, kind, owner, STOP)
                .await
                .changed());
            assert!(!host
                .titles
                .is_anonymous_web(snapshot.source_window(), start + 900));
            let rows = anonymous_activity::read_range(&pool, start, start + 1_000)
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert!(rows[0].is_web);
            assert_eq!(
                (rows[0].start_time, rows[0].observed_until, rows[0].end_time),
                (start, start + 800, Some(start + 800))
            );
        }
    }
}

#[tokio::test]
async fn foreign_stop_preserves_named_title_and_segment() {
    let host = Receiver::default();
    let (pool, start) = host.switch_from_firefox("msedge.exe", false).await;
    let kind = Some("edge");
    let owner = Some("current-profile");
    assert!(host
        .observe(&pool, start, kind, owner, PAGE)
        .await
        .changed());
    let snapshot = host.tracking.snapshot().unwrap();
    assert!(!host
        .observe(&pool, start + 50, kind, owner, "edge://settings")
        .await
        .changed());
    for (other_kind, other_client) in [(None, None), (kind, Some("old-profile"))] {
        assert!(!host
            .observe(&pool, start + 100, other_kind, other_client, STOP)
            .await
            .changed());
        assert!(host
            .titles
            .permits_browser_title(&snapshot.window, start + 200));
    }
    assert!(host
        .observe(&pool, start + 300, kind, owner, STOP)
        .await
        .changed());
    assert!(!host
        .titles
        .permits_browser_title(&snapshot.window, start + 400));
    let durations: Vec<(String, i64)> = sqlx::query_as(
        "SELECT browser_exe_name, duration FROM web_activity_segments ORDER BY start_time",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        durations,
        [("firefox.exe".into(), 500), ("msedge.exe".into(), 300)]
    );
}

#[tokio::test]
async fn firefox_without_technical_fields_waits_for_firefox_native_sample() {
    let host = Receiver::default();
    let (pool, start) = host.start("chrome.exe", false).await;
    assert!(host
        .observe(
            &pool,
            start,
            Some("chrome"),
            Some("current"),
            "https://example.net/previous"
        )
        .await
        .changed());
    let mismatch = host.observe(&pool, start + 200, None, None, PAGE).await;
    assert_eq!(mismatch, WebActivityChange::ForegroundMismatch);
    let response =
        crate::platform::web_activity_request::recording_response(&mismatch, start + 200);
    let body: serde_json::Value = serde_json::from_str(&response.body).unwrap();
    assert_eq!(body["changed"], false);
    assert_eq!(body["reason"], "foreground-browser-mismatch");
    let active: (String, i64) = sqlx::query_as(
        "SELECT browser_client_id,updated_at FROM web_activity_segments WHERE end_time IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active, ("current".into(), start));
    host.focus(&pool, "firefox.exe", start + 900).await;
    // A focus change alone cannot replay the rejected page for a legacy client.
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM web_activity_segments WHERE end_time IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    let retry = start + 1_200;
    assert!(host.observe(&pool, retry, None, None, PAGE).await.changed());
    for id in [None, Some("unknown-browser-client"), Some("  ")] {
        assert!(!host
            .observe(&pool, retry + 100, None, id, STOP)
            .await
            .changed());
    }
    assert!(host
        .titles
        .permits_browser_title(&host.tracking.snapshot().unwrap().window, retry + 200));
    let store = SqliteWebActivityStore::new(pool.clone());
    let cutoff = retry + WEB_ACTIVITY_OBSERVATION_TTL_MS;
    assert!(!store.expire_active_segment(cutoff).await.unwrap());
    assert!(store.expire_active_segment(cutoff + 1).await.unwrap());
    let rows: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT browser_kind,browser_exe_name,start_time,end_time FROM web_activity_segments ORDER BY start_time",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            ("chrome".into(), "chrome.exe".into(), start, start + 900),
            ("firefox".into(), "firefox.exe".into(), retry, cutoff),
        ]
    );
}

#[tokio::test]
async fn firefox_kind_and_process_agree_in_exports_without_technical_consent() {
    use crate::data::export::write::{write_export, ExportDataRequest};
    let host = Receiver::default();
    let (pool, start) = host.start("firefox.exe", false).await;
    assert!(host.observe(&pool, start, None, None, PAGE).await.changed());
    host.focus(&pool, "zen.exe", start + 100).await;
    assert!(host
        .observe(&pool, start + 200, Some("zen"), Some("owner"), PAGE)
        .await
        .changed());
    assert!(host
        .observe(&pool, start + 300, Some("zen"), Some("owner"), STOP)
        .await
        .changed());
    let tmp = tempfile::tempdir().unwrap();
    for (format, firefox, zen) in [
        ("csv", "firefox,firefox.exe", "zen,zen.exe"),
        ("markdown", "| firefox | firefox.exe |", "| zen | zen.exe |"),
    ] {
        let path = tmp.path().join(format);
        write_export(
            &pool,
            &tmp.path().join("test.db"),
            ExportDataRequest {
                format: format.into(),
                output_path: path.to_string_lossy().into_owned(),
                start_time: None,
                end_time: None,
                selected_fields: Some(vec!["browser_kind".into(), "browser_exe_name".into()]),
            },
        )
        .await
        .unwrap();
        let body = std::fs::read_to_string(path).unwrap();
        assert!(body.lines().any(|line| line == firefox), "{body}");
        assert!(body.lines().any(|line| line == zen), "{body}");
    }
}

#[tokio::test]
async fn firefox_anonymous_stop_requires_the_latest_observations_client() {
    let host = Receiver::default();
    let (pool, start) = host.start("firefox.exe", true).await;
    let kind = Some("firefox");
    let owner = Some("profile");
    assert!(host
        .observe(&pool, start, kind, owner, PAGE)
        .await
        .changed());
    let snapshot = host.tracking.snapshot().unwrap();
    // Revoking consent and a failed permissions read both omit all technical fields.
    assert!(!host
        .observe(&pool, start + 100, None, None, STOP)
        .await
        .changed());
    assert!(host
        .titles
        .is_anonymous_web(snapshot.source_window(), start + 100));
    // A new observation can renew the interval without identifying a profile.
    host.observe(&pool, start + 200, None, None, PAGE).await;
    for (other_kind, id) in [(None, None), (kind, owner), (kind, Some("other"))] {
        assert!(!host
            .observe(&pool, start + 300, other_kind, id, STOP)
            .await
            .changed());
    }
    assert!(host
        .titles
        .is_anonymous_web(snapshot.source_window(), start + 400));
    host.observe(&pool, start + 500, kind, owner, PAGE).await;
    assert!(host
        .observe(&pool, start + 600, kind, owner, STOP)
        .await
        .changed());
    let rows = anonymous_activity::read_range(&pool, start, start + 1_000)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].end_time, Some(start + 600));
    let named: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM web_activity_segments")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(named, 0);
}

#[tokio::test]
async fn only_accepted_anonymous_observations_transfer_stop_ownership() {
    let kind = Some("chrome");
    for (received, captured, last, owner, rejected) in [
        (250, Some(100), 200, "A", "B"),
        (100, None, 200, "A", "B"), // received first, but processed after A
        (250, Some(225), 225, "B", "A"),
        (200, None, 200, "B", "A"), // equal observations follow ingestion order
    ] {
        let host = Receiver::default();
        let (pool, start) = host.start("chrome.exe", true).await;
        assert!(host
            .observe(&pool, start + 200, kind, Some("A"), PAGE)
            .await
            .changed());
        let mut payload = json!({"url": PAGE, "browserKind":"chrome", "browserClientId":"B"});
        if let Some(offset) = captured {
            payload["capturedAtMs"] = json!(start + offset);
        }
        assert_eq!(
            host.submit(&pool, start + received, payload).await.unwrap(),
            WebActivityChange::None
        );
        let until: i64 = sqlx::query_scalar(
            "SELECT observed_until FROM anonymous_activity WHERE end_time IS NULL",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(until, start + last);
        let snapshot = host.tracking.snapshot().unwrap();
        assert!(!host
            .observe(&pool, start + 300, kind, Some(rejected), STOP)
            .await
            .changed());
        assert!(host.titles.matches_anonymous_web(
            snapshot.source_window(),
            start + 310,
            Some(owner)
        ));
        assert!(host
            .observe(&pool, start + 350, kind, Some(owner), STOP)
            .await
            .changed());
        let rows = anonymous_activity::read_range(&pool, start, start + 400)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].is_web);
        assert_eq!(
            (rows[0].start_time, rows[0].end_time),
            (start + 200, Some(start + 350))
        );
        let native: i64 = sqlx::query_scalar("SELECT SUM(duration) FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(native + rows[0].observed_until - rows[0].start_time, 350);
    }
}

#[tokio::test]
async fn late_named_page_cannot_clear_anonymous_stop_authority_or_reveal_a_title() {
    let host = Receiver::default();
    let (pool, start) = host.start("chrome.exe", true).await;
    let kind = Some("chrome");
    assert!(host
        .observe(&pool, start + 200, kind, Some("A"), PAGE)
        .await
        .changed());
    let snapshot = host.tracking.snapshot().unwrap();
    let window = snapshot.source_window();
    for title in [Some("Page"), None] {
        let late = json!({
            "url":"https://example.net/", "title":title, "browserKind":"chrome",
            "browserClientId":"B", "capturedAtMs":start + 100
        });
        assert!(!host
            .submit(&pool, start + 250, late)
            .await
            .unwrap()
            .changed());
        assert!(host
            .titles
            .matches_anonymous_web(window, start + 300, Some("A")));
        assert!(!host.titles.permits_browser_title(window, start + 300));
    }
    assert!(host
        .observe(&pool, start + 350, kind, Some("A"), STOP)
        .await
        .changed());
}

#[tokio::test]
async fn late_anonymous_page_cannot_retroactively_close_a_named_session() {
    let host = Receiver::default();
    let (pool, start) = host.start("chrome.exe", true).await;
    let kind = Some("chrome");
    let page = json!({"url":"https://example.net/", "browserKind":"chrome", "browserClientId":"A"});
    assert!(host
        .submit(&pool, start + 200, page)
        .await
        .unwrap()
        .changed());
    // Received earlier without capturedAtMs, then processed after the ordinary page.
    assert!(!host
        .observe(&pool, start + 100, kind, Some("B"), PAGE)
        .await
        .changed());
    assert!(!host.tracking.snapshot().unwrap().anonymous);
    assert!(host
        .observe(&pool, start + 350, kind, Some("A"), STOP)
        .await
        .changed());
    let duration: i64 = sqlx::query_scalar("SELECT duration FROM web_activity_segments")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(duration, 150);
}

#[tokio::test]
async fn current_named_page_can_revoke_anonymous_mode_before_the_next_native_sample() {
    for offset in [200, 250] {
        let host = Receiver::default();
        let (pool, start) = host.start("chrome.exe", true).await;
        let kind = Some("chrome");
        assert!(host
            .observe(&pool, start + 200, kind, Some("A"), PAGE)
            .await
            .changed());
        let snapshot = host.tracking.snapshot().unwrap();
        let window = snapshot.source_window();
        assert!(!host
            .observe(
                &pool,
                start + offset,
                kind,
                Some("B"),
                "https://example.net/"
            )
            .await
            .changed());
        assert!(host.titles.permits_browser_title(window, start + 300));
        assert!(!host.titles.is_anonymous_web(window, start + 300));
        if offset > 200 {
            assert!(!host
                .observe(&pool, start + 225, kind, Some("A"), PAGE)
                .await
                .changed());
            assert!(!host.titles.is_anonymous_web(window, start + 300));
        }
    }
}

#[tokio::test]
async fn failed_named_write_cannot_grant_a_title_or_advance_the_observation_time() {
    let host = Receiver::default();
    let (pool, start) = host.start("chrome.exe", true).await;
    pool.execute("CREATE TRIGGER reject_page BEFORE INSERT ON web_activity_segments BEGIN SELECT RAISE(ABORT, 'reject'); END").await.unwrap();
    let page = json!({"url":"https://example.net/", "browserKind":"chrome", "title":"Page"});
    let error = host.submit(&pool, start + 200, page).await.unwrap_err();
    assert!(error.contains("reject"), "{error}");
    let snapshot = host.tracking.snapshot().unwrap();
    assert!(!host
        .titles
        .permits_browser_title(snapshot.source_window(), start + 250));
    assert!(host
        .observe(&pool, start + 100, Some("chrome"), Some("A"), PAGE)
        .await
        .changed());
}

#[tokio::test]
async fn failed_or_paused_observation_cannot_extend_the_anonymous_grant() {
    let host = Receiver::default();
    let (pool, start) = host.start("chrome.exe", true).await;
    let kind = Some("chrome");
    assert!(host
        .observe(&pool, start, kind, Some("A"), PAGE)
        .await
        .changed());
    pool.execute("CREATE TRIGGER reject_web BEFORE UPDATE ON anonymous_activity BEGIN SELECT RAISE(ABORT, 'reject'); END").await.unwrap();
    let payload = json!({"url": PAGE, "browserKind":"chrome", "browserClientId":"B"});
    let error = host.submit(&pool, start + 100, payload).await.unwrap_err();
    assert!(error.contains("reject"), "{error}");
    pool.execute("DROP TRIGGER reject_web").await.unwrap();
    let snapshot = host.tracking.snapshot().unwrap();
    host.tracking.invalidate_activity();
    assert!(!host
        .observe(&pool, start + 200, kind, Some("B"), PAGE)
        .await
        .changed());
    let until: i64 =
        sqlx::query_scalar("SELECT observed_until FROM anonymous_activity WHERE end_time IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(until, start);
    let window = snapshot.source_window();
    assert!(host
        .titles
        .matches_anonymous_web(window, start + 250, Some("A")));
    assert!(!host
        .titles
        .is_anonymous_web(window, start + WEB_ACTIVITY_OBSERVATION_TTL_MS));
}

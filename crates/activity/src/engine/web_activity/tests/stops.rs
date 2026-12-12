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
        .unwrap()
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
    assert_eq!(
        host.observe(&pool, start, None, None, PAGE).await,
        WebActivityChange::ForegroundMismatch
    );
    host.focus(&pool, "firefox.exe", start + 500).await;
    let retry = start + 1_000;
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
    let rows: Vec<(String, i64, i64)> =
        sqlx::query_as("SELECT browser_exe_name,start_time,end_time FROM web_activity_segments")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows, [("firefox.exe".into(), retry, cutoff)]);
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

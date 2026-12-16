use crate::domain::settings::WebActivitySettings;
use crate::domain::web_activity::{
    sanitize_active_tab_payload, sanitize_browser_client_id, BrowserActiveTabPayload,
    WebActivityChange, WebActivitySegmentInput,
};
use crate::engine::tracking::ports::AnonymousObservation;
use crate::engine::tracking::runtime_snapshot::TrackingRuntimeSnapshotState;
use crate::engine::tracking::title_state::TitleRecordingRuntimeState;

pub trait WebActivityStore: Send + Sync {
    async fn seal_anonymous(&self, now_ms: i64) -> Result<bool, String>;
    async fn record_anonymous(&self, now_ms: i64) -> Result<AnonymousObservation, String>;
    async fn browser_recording_enabled(&self, exe_name: &str) -> Result<bool, String>;
    async fn expire_active_segment(&self, now_ms: i64) -> Result<bool, String>;
    async fn seal_source(
        &self,
        client: &str,
        native_session_id: i64,
        now_ms: i64,
    ) -> Result<bool, String>;
    async fn load_domain_recording_enabled(&self, normalized_domain: &str) -> Result<bool, String>;
    async fn load_domain_title_recording_enabled(
        &self,
        normalized_domain: &str,
    ) -> Result<bool, String>;
    async fn upsert_active_segment(
        &self,
        input: &WebActivitySegmentInput,
        now_ms: i64,
    ) -> Result<WebActivityChange, String>;
    #[cfg(test)]
    async fn seal_active_segment(&self, now_ms: i64) -> Result<bool, String>;
}

#[derive(Debug, Default)]
pub struct WebActivityRuntimeState {
    pub(crate) expiry_changed: tokio::sync::Notify,
    // Named and anonymous activity use different tables. Serialize both against
    // the last accepted (tracking generation, observation time), without page data.
    ingest: tokio::sync::Mutex<Option<(u64, i64)>>,
}

pub struct WebActivityContext<'a> {
    pub runtime: &'a WebActivityRuntimeState,
    pub tracking: &'a TrackingRuntimeSnapshotState,
    pub titles: Option<&'a TitleRecordingRuntimeState>,
}

fn timely_observation(timestamp_ms: i64, received_ms: i64) -> bool {
    (0..=5_000).contains(&received_ms.saturating_sub(timestamp_ms))
}

pub async fn record_active_tab(
    context: WebActivityContext<'_>,
    store: &impl WebActivityStore,
    settings: &WebActivitySettings,
    payload: BrowserActiveTabPayload,
    now_ms: i64,
    generation: u64,
) -> Result<WebActivityChange, String> {
    let WebActivityContext {
        runtime,
        tracking,
        titles,
    } = context;
    let entry = tracking.snapshot();
    let mut last_accepted = runtime.ingest.lock().await;
    let _transition = tracking.transition.lock().await;
    let processed_at = crate::platform::clock::unix_timestamp_millis_i64();
    if !timely_observation(now_ms, processed_at) {
        return Ok(WebActivityChange::None);
    }
    if !tracking.accepts_sample(generation) {
        return Ok(WebActivityChange::None);
    }
    let Some(snapshot) = tracking.snapshot() else {
        return Ok(WebActivityChange::None);
    };
    let native = snapshot.active_session.as_ref();
    if entry
        .and_then(|value| value.active_session)
        .map(|value| value.id)
        != native.map(|session| session.id)
        || !settings.enabled
    {
        return Ok(WebActivityChange::None);
    }
    let observed_at = payload.captured_at_ms.unwrap_or(now_ms);
    if observed_at
        < native
            .map(|session| session.start_time)
            .unwrap_or(snapshot.sampled_at_ms)
        || !timely_observation(observed_at, now_ms)
    {
        return Ok(WebActivityChange::None);
    }
    if !has_current_native_activity(&snapshot, processed_at) {
        return Ok(WebActivityChange::None);
    }
    if !browser_kind_matches_foreground(
        payload.browser_kind.as_deref(),
        &snapshot.source_window().exe_name,
    ) {
        return Ok(WebActivityChange::ForegroundMismatch);
    }
    if last_accepted
        .is_some_and(|(epoch, at)| epoch == generation && observed_at < at && at <= processed_at)
    {
        return Ok(WebActivityChange::None);
    }
    let client = payload
        .browser_client_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty() && *id != "unknown-browser-client")
        .filter(|id| sanitize_browser_client_id(Some(id)) == *id);
    if payload.url.as_deref() == Some("about:blank") && payload.incognito == Some(false) {
        // A Firefox stop without technical consent is identical across profiles.
        // The current foreground process alone cannot prove which profile sent it.
        let Some(client) = client else {
            return Ok(WebActivityChange::None);
        };
        let changed = if let Some(native) = native {
            store.seal_source(client, native.id, observed_at).await?
        } else if titles.is_some_and(|state| {
            state.matches_anonymous_web(snapshot.source_window(), observed_at, Some(client))
        }) {
            store.seal_anonymous(observed_at).await?
        } else {
            false
        };
        if changed {
            *last_accepted = Some((generation, observed_at));
            if let Some(titles) = titles {
                titles.clear_browser_title();
                titles.clear_anonymous_web();
            }
        }
        return Ok(WebActivityChange::from_transition(changed));
    }
    let identified = client.is_some();
    let Some(mut sanitized) = sanitize_active_tab_payload(payload)? else {
        return Ok(WebActivityChange::None);
    };
    if !store
        .load_domain_recording_enabled(&sanitized.normalized_domain)
        .await?
        || !store
            .browser_recording_enabled(&snapshot.source_window().exe_name)
            .await?
    {
        if !tracking.accepts_sample(generation) {
            return Ok(WebActivityChange::None);
        }
        // A renewal may transfer stop authority even though the interval did not change.
        let changed = match store.record_anonymous(observed_at).await? {
            AnonymousObservation::Stale => return Ok(WebActivityChange::None),
            AnonymousObservation::Renewed => false,
            AnonymousObservation::Started => true,
        };
        *last_accepted = Some((generation, observed_at));
        if let Some(titles) = titles {
            titles.confirm_anonymous_web(
                snapshot.source_window(),
                observed_at,
                identified.then_some(&sanitized.browser_client_id),
            );
        }
        tracking.anonymize_activity();
        return Ok(WebActivityChange::from_transition(changed));
    }
    let confirmed_page_title = sanitized.title.clone();
    let global_title_enabled = titles.map(|state| state.is_enabled()).unwrap_or(true);
    if !global_title_enabled
        || !store
            .load_domain_title_recording_enabled(&sanitized.normalized_domain)
            .await?
    {
        sanitized.title = None;
    }
    // Power notifications invalidate eligibility synchronously, including while
    // domain policy reads were awaiting SQLite.
    if !tracking.accepts_sample(generation) {
        return Ok(WebActivityChange::None);
    }
    let change = if let Some(native) = native {
        let input = WebActivitySegmentInput::from_sanitized(
            sanitized,
            snapshot
                .source_window()
                .exe_name
                .trim()
                .to_ascii_lowercase(),
            native.id,
        );
        let change = store.upsert_active_segment(&input, observed_at).await?;
        if !change.changed() || !tracking.accepts_sample(generation) {
            return Ok(change);
        }
        change
    } else {
        // A current ordinary page can end anonymous mode before the native
        // sampler starts the next session. It cannot create a named row yet.
        WebActivityChange::None
    };
    *last_accepted = Some((generation, observed_at));
    if let Some(titles) = titles {
        match confirmed_page_title.as_deref() {
            Some(title) => {
                titles.confirm_browser_title(snapshot.source_window(), title, observed_at)
            }
            None => {
                titles.clear_browser_title();
                titles.clear_anonymous_web();
            }
        }
    }
    Ok(change)
}

fn has_current_native_activity(
    snapshot: &crate::engine::tracking::runtime_snapshot::TrackingRuntimeSnapshot,
    now_ms: i64,
) -> bool {
    use crate::engine::tracking::runtime_snapshot::TrackingRuntimeProbeStatus;
    let window = snapshot.source_window();
    let native_valid = snapshot.active_session.as_ref().is_some_and(|native| {
        now_ms >= native.start_time && native.exe_name.eq_ignore_ascii_case(&window.exe_name)
    });
    snapshot.status.is_tracking_active
        && !window.is_afk
        && snapshot.probe_status == TrackingRuntimeProbeStatus::Ok
        && (0..=8_000).contains(&now_ms.saturating_sub(snapshot.sampled_at_ms))
        && (native_valid || snapshot.anonymous)
}

fn browser_kind_matches_foreground(kind: Option<&str>, exe: &str) -> bool {
    use crate::domain::web_activity::{
        resolve_web_activity_browser_family, WebActivityBrowserFamily,
    };
    let exe = exe.trim().to_ascii_lowercase();
    let family = resolve_web_activity_browser_family(&exe);
    let Some(kind) = kind.map(str::trim).filter(|kind| !kind.is_empty()) else {
        // Only Firefox clients can omit the optional technical fields. During a
        // switch the desktop can still be sampling the previous Chromium window.
        return family == Some(WebActivityBrowserFamily::Firefox);
    };
    match kind.to_ascii_lowercase().as_str() {
        "edge" => exe == "msedge.exe",
        "opera" => exe == "opera.exe",
        "vivaldi" => exe == "vivaldi.exe",
        "brave" => exe == "brave.exe",
        "firefox" | "zen" | "floorp" | "iceweasel" => {
            family == Some(WebActivityBrowserFamily::Firefox)
        }
        "chrome" | "chromium" => {
            family == Some(WebActivityBrowserFamily::Chromium)
                && !matches!(exe.as_str(), "msedge.exe" | "opera.exe" | "vivaldi.exe")
        }
        _ => false,
    }
}

pub async fn expire_active_segment(
    store: &impl WebActivityStore,
    now_ms: i64,
) -> Result<bool, String> {
    store.expire_active_segment(now_ms).await
}

#[cfg(test)]
pub async fn seal_active_segment(
    store: &impl WebActivityStore,
    now_ms: i64,
) -> Result<bool, String> {
    store
        .seal_active_segment(now_ms)
        .await
        .map_err(|error| format!("failed to seal web activity: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::repositories::web_activity::upsert_active_segment;
    use crate::data::schema as db_schema;
    use crate::data::web_activity_store::SqliteWebActivityStore;
    use sqlx::{Executor, SqlitePool};

    mod stops;

    fn edge_snapshot(
        sampled_at_ms: i64,
    ) -> crate::engine::tracking::runtime_snapshot::TrackingRuntimeSnapshot {
        use crate::engine::tracking::runtime_snapshot::{
            TrackingRuntimeProbeDiagnostics, TrackingRuntimeProbeStatus, TrackingRuntimeSnapshot,
        };
        let window = serde_json::from_value(serde_json::json!({
            "hwnd":"1", "root_owner_hwnd":"1", "process_id":1, "window_class":"Browser", "title":"Page",
            "exe_name":"msedge.exe", "process_path":"", "is_afk":false, "idle_time_ms":0
        })).unwrap();
        TrackingRuntimeSnapshot {
            generation: 0,
            source_window: None,
            anonymous: false,
            window,
            status: crate::domain::tracking::TrackingStatusSnapshot {
                is_tracking_active: true,
                ..Default::default()
            },
            sampled_at_ms,
            probe_status: TrackingRuntimeProbeStatus::Ok,
            degraded_reason: None,
            probe_diagnostics: TrackingRuntimeProbeDiagnostics::default(),
            active_session: Some(crate::domain::tracking::ActiveSessionSnapshot {
                id: 1,
                app_name: "Edge".into(),
                exe_name: "msedge.exe".into(),
                start_time: 1_000,
                continuity_group_start_time: 1_000,
                closed_duration_ms: 0,
            }),
        }
    }

    #[test]
    fn observation_and_queue_delays_reject_future_and_expired_timestamps() {
        for (at, expected) in [
            (10_001, false),
            (10_000, true),
            (5_000, true),
            (4_999, false),
            (i64::MIN, false),
        ] {
            assert_eq!(timely_observation(at, 10_000), expected, "{at}");
        }
    }

    #[test]
    fn browser_eligibility_requires_coherent_fresh_native_facts_and_available_source_evidence() {
        use crate::engine::tracking::runtime_snapshot::TrackingRuntimeProbeStatus;
        let mut snapshot = edge_snapshot(2_000);
        assert!(has_current_native_activity(&snapshot, 3_000));
        assert!(browser_kind_matches_foreground(
            Some("edge"),
            &snapshot.source_window().exe_name
        ));
        assert!(!browser_kind_matches_foreground(
            Some("chrome"),
            &snapshot.source_window().exe_name
        ));
        assert!(has_current_native_activity(&snapshot, 10_000));
        assert!(!has_current_native_activity(&snapshot, 10_001));
        assert!(!has_current_native_activity(&snapshot, 1_999));
        snapshot.probe_status = TrackingRuntimeProbeStatus::TimeoutFallback;
        assert!(!has_current_native_activity(&snapshot, 3_000));
        snapshot.probe_status = TrackingRuntimeProbeStatus::Ok;
        snapshot.window.exe_name = "chrome.exe".into();
        assert!(!has_current_native_activity(&snapshot, 3_000));
        snapshot.active_session = None;
        assert!(!has_current_native_activity(&snapshot, 3_000));
        snapshot.redact_anonymous();
        assert!(has_current_native_activity(&snapshot, 3_000));
        assert!(browser_kind_matches_foreground(
            Some("chrome"),
            &snapshot.source_window().exe_name
        ));
        let public = serde_json::to_string(&snapshot).unwrap();
        assert!(!public.contains("chrome.exe") && !public.contains("Page"));
        assert_eq!(snapshot.source_window().exe_name, "chrome.exe");
        assert!(browser_kind_matches_foreground(None, "firefox.exe"));
        assert!(!browser_kind_matches_foreground(Some("edge"), "chrome.exe"));
        assert!(!browser_kind_matches_foreground(None, "code.exe"));
    }

    #[tokio::test]
    async fn ego_web_activity_follows_the_foreground_process() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::open_database(&dir.path().join("records.db"))
            .await
            .unwrap();
        let store = SqliteWebActivityStore::new(pool.clone());
        let tracking = TrackingRuntimeSnapshotState::default();
        let runtime = WebActivityRuntimeState::default();
        for (exe, kind, change) in [
            (
                "ego.exe",
                "chrome",
                WebActivityChange::TargetChanged {
                    normalized_domain: Some("example.org".into()),
                },
            ),
            ("notes.exe", "chrome", WebActivityChange::ForegroundMismatch),
            ("ego.exe", "edge", WebActivityChange::ForegroundMismatch),
        ] {
            let now = crate::platform::clock::unix_timestamp_millis_i64();
            let id =
                crate::data::repositories::sessions::start_session(&pool, exe, exe, "", now, now)
                    .await
                    .unwrap()
                    .unwrap();
            let mut snapshot = edge_snapshot(now);
            snapshot.window.exe_name = exe.into();
            let native = snapshot.active_session.as_mut().unwrap();
            native.id = id;
            native.exe_name = exe.into();
            native.start_time = now;
            tracking.replace(snapshot);
            let payload = serde_json::from_value(serde_json::json!({
                "browserKind": kind, "url": "https://example.org/page"
            }))
            .unwrap();
            let result = record_active_tab(
                WebActivityContext {
                    runtime: &runtime,
                    tracking: &tracking,
                    titles: None,
                },
                &store,
                &WebActivitySettings {
                    enabled: true,
                    token: String::new(),
                },
                payload,
                now,
                0,
            )
            .await
            .unwrap();
            assert_eq!(result, change);
        }
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT browser_exe_name,url FROM web_activity_segments")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            rows,
            [("ego.exe".into(), "https://example.org/page".into())]
        );
        pool.close().await;
    }

    #[tokio::test]
    async fn web_sync_exclusion_of_either_app_or_domain_only_writes_anonymous_activity() {
        for (exclude_app, exclude_domain) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let dir = tempfile::tempdir().unwrap();
            let pool = crate::open_database(&dir.path().join("records.db"))
                .await
                .unwrap();
            pool.execute("INSERT INTO sessions(id,app_name,exe_name,start_time) VALUES (1,'Edge','msedge.exe',1000)").await.unwrap();
            for (excluded, key, value) in [
                (
                    exclude_app,
                    "__app_override::msedge.exe",
                    r#"{"track":false}"#,
                ),
                (
                    exclude_domain,
                    "__web_domain_override::example.org",
                    r#"{"enabled":false}"#,
                ),
            ] {
                if excluded {
                    crate::data::repositories::tracker_settings::save_setting_value(
                        &pool, key, value,
                    )
                    .await
                    .unwrap();
                }
            }
            let now = crate::platform::clock::unix_timestamp_millis_i64();
            let tracking = TrackingRuntimeSnapshotState::default();
            tracking.replace(edge_snapshot(now));
            let payload = serde_json::from_value(serde_json::json!({
                "browserKind": "edge", "url": "https://example.org/note", "title": "Fixture",
                "eventReason": "heartbeat", "capturedAtMs": now
            }))
            .unwrap();
            let result = record_active_tab(
                WebActivityContext {
                    runtime: &WebActivityRuntimeState::default(),
                    tracking: &tracking,
                    titles: None,
                },
                &SqliteWebActivityStore::new(pool.clone()),
                &WebActivitySettings {
                    enabled: true,
                    token: String::new(),
                },
                payload,
                now,
                0,
            )
            .await
            .unwrap();
            assert!(result.changed());
            let named: Vec<(String, String, String)> =
                sqlx::query_as("SELECT normalized_domain,title,url FROM web_activity_segments")
                    .fetch_all(&pool)
                    .await
                    .unwrap();
            let anonymous: Vec<i64> = sqlx::query_scalar("SELECT is_web FROM anonymous_activity")
                .fetch_all(&pool)
                .await
                .unwrap();
            if exclude_app || exclude_domain {
                assert!(named.is_empty());
                assert_eq!(anonymous, [1]);
                assert!(tracking.snapshot().unwrap().anonymous);
            } else {
                assert_eq!(
                    named,
                    [(
                        "example.org".into(),
                        "Fixture".into(),
                        "https://example.org/note".into()
                    )]
                );
                assert!(anonymous.is_empty());
                assert!(!tracking.snapshot().unwrap().anonymous);
            }
            pool.close().await;
        }
    }

    async fn setup_test_db() -> SqlitePool {
        let pool = crate::data::test_pool(&[
            db_schema::CURRENT_BASELINE_SCHEMA_SQL,
            db_schema::WEB_ACTIVITY_SCHEMA_SQL,
            db_schema::WEB_ACTIVITY_SESSION_SCHEMA_SQL,
        ])
        .await;
        crate::data::repositories::sessions::start_session(&pool, "Chrome", "chrome.exe", "", 0, 0)
            .await
            .unwrap();
        pool
    }

    #[tokio::test]
    async fn inactive_settings_seal_existing_web_segment() {
        let pool = setup_test_db().await;
        let input = WebActivitySegmentInput {
            native_session_id: 1,
            browser_client_id: "client".into(),
            browser_kind: "chrome".into(),
            browser_exe_name: "chrome.exe".into(),
            domain: "github.com".into(),
            normalized_domain: "github.com".into(),
            url: None,
            title: Some("Issue".into()),
            favicon_url: None,
        };
        upsert_active_segment(&pool, &input, 1_000).await.unwrap();
        let store = SqliteWebActivityStore::new(pool.clone());
        assert!(seal_active_segment(&store, 2_000).await.unwrap());

        let duration: Option<i64> =
            sqlx::query_scalar("SELECT duration FROM web_activity_segments LIMIT 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(duration, Some(1_000));
    }
}

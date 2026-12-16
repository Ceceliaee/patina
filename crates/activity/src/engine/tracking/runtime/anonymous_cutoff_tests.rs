use super::*;
use crate::data::{
    repositories::tracker_settings, schema as db_schema, tracking_runtime::TrackingRuntimeDataStore,
};
use sqlx::{Executor, SqlitePool};

#[tokio::test]
async fn native_afk_retracts_anonymous_desktop_time_split_by_web_sync() {
    use crate::data::repositories::anonymous_activity;
    use crate::data::web_activity_store::SqliteWebActivityStore;
    use crate::domain::settings::WebActivitySettings;
    use crate::engine::tracking::{
        active_session, runtime_snapshot::*, test_fixtures::make_window, transition,
    };
    use crate::engine::web_activity::{
        record_active_tab, WebActivityContext, WebActivityRuntimeState,
    };

    for idle_at_report in [178_000, 130_000] {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        for migration in db_schema::tracker_migrations() {
            pool.execute(migration.sql).await.unwrap();
        }
        let data = TrackingRuntimeDataStore::new(pool.clone());
        tracker_settings::save_setting_value(
            &pool,
            "__app_override::chrome.exe",
            r#"{"track":false}"#,
        )
        .await
        .unwrap();
        let reported = crate::platform::clock::unix_timestamp_millis_i64();
        let last_input = reported - idle_at_report;
        let mut window = make_window(&[("exe_name", "chrome.exe")]);
        window.idle_time_ms = (idle_at_report - 1_000) as u32;
        let tracking = TrackingRuntimeSnapshotState::default();
        let mut sample = TrackingRuntimeSnapshot {
            generation: 0,
            window: window.clone(),
            source_window: None,
            anonymous: false,
            status: TrackingStatusSnapshot {
                is_tracking_active: true,
                ..Default::default()
            },
            sampled_at_ms: reported - 1_000,
            probe_status: TrackingRuntimeProbeStatus::Ok,
            degraded_reason: None,
            probe_diagnostics: Default::default(),
            active_session: None,
        };
        sample.redact_anonymous();
        tracking.replace(sample);
        let start = last_input - 10_000;
        let archive = anonymous_activity::AnonymousActivityRecord {
            id: uuid::Uuid::new_v4().to_string(),
            start_time: start,
            end_time: Some(reported),
            observed_until: reported,
            is_web: false,
        };
        let mut tx = pool.begin().await.unwrap();
        anonymous_activity::merge_for_restore(&mut tx, std::slice::from_ref(&archive))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        data.observe_anonymous_activity(start, false).await.unwrap();
        let titles = TitleRecordingRuntimeState::default();
        let page = serde_json::from_value(serde_json::json!({
            "browserKind": "chrome",
            "url": "https://example.test/",
            "eventReason": "heartbeat",
            "capturedAtMs": reported
        }))
        .unwrap();
        let result = record_active_tab(
            WebActivityContext {
                runtime: &WebActivityRuntimeState::default(),
                tracking: &tracking,
                titles: Some(&titles),
            },
            &SqliteWebActivityStore::new(pool.clone()),
            &WebActivitySettings {
                enabled: true,
                token: String::new(),
            },
            page,
            reported,
            0,
        )
        .await
        .unwrap();
        assert!(result.changed());
        assert!(titles.is_anonymous_web(&window, reported));
        let now = last_input + 180_500;
        if now > reported + 45_000 {
            let polled = reported + 45_001;
            let still_active = TrackingLoopState {
                continuity_window_secs: 180,
                sustained_participation_secs: 900,
                tracking_paused: false,
                app_tracking_enabled: false,
                anonymous_web: false,
                capture_window_title: false,
                tracked_window: tracker::WindowInfo {
                    idle_time_ms: (polled - last_input) as u32,
                    ..window.clone()
                },
                tracking_status: TrackingStatusSnapshot {
                    is_tracking_active: true,
                    ..Default::default()
                },
            };
            let expired = titles
                .take_invalid_anonymous_web_cutoff(&window, polled)
                .unwrap();
            assert_eq!(expired, reported + 45_000);
            still_active
                .close_anonymous_segment(&data, &tracking, Some(&window), None, expired, polled)
                .await
                .unwrap();
            data.observe_anonymous_activity(polled, false)
                .await
                .unwrap();
        }
        let afk = tracker::WindowInfo {
            is_afk: true,
            idle_time_ms: 180_500,
            ..window.clone()
        };
        assert_eq!(
            transition::plan_window_transition(Some(&window), &afk, now).resolved_end_time(now),
            last_input
        );
        transition::apply_window_transition_with_title_policy(
            &data,
            Some(&window),
            &afk,
            now,
            now,
            false,
            active_session::start_session_for_transition,
        )
        .await
        .unwrap();
        let rows = anonymous_activity::read_range(&pool, start, now)
            .await
            .unwrap();
        assert!(rows.contains(&archive));
        let local: Vec<_> = rows.iter().filter(|row| row.id != archive.id).collect();
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].end_time, Some(last_input));
    }
}

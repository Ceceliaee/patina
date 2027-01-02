use super::super::sustained_participation::{
    apply_tracking_mode_window_state, resolve_tracking_status_with_runtime,
    SustainedParticipationRuntimeState, SustainedParticipationStatusInput,
};
use super::super::test_fixtures::{data_store, make_window, setup_test_db};
use super::loop_state::TrackingLoopState;
use super::{active_session, transition};
use crate::data::repositories::{anonymous_activity, sessions};
use crate::domain::tracking::{
    SustainedParticipationSignalSnapshot as Signal, SustainedParticipationSignalSource as Source,
};
use crate::engine::tracking::ports::TrackingDataStore;
use sqlx::Executor;

#[derive(Clone, Copy)]
enum Playback {
    Playing,
    Audio,
    Stopped,
    Missing,
}

fn sample(
    state: &mut SustainedParticipationRuntimeState,
    now: i64,
    last_input: i64,
    playback: Playback,
) -> TrackingLoopState {
    sample_for(state, now, last_input, playback, "Editor.exe", 180)
}

fn sample_for(
    state: &mut SustainedParticipationRuntimeState,
    now: i64,
    last_input: i64,
    playback: Playback,
    exe: &str,
    continuity_window_secs: u64,
) -> TrackingLoopState {
    let mut window = make_window(&[("exe_name", exe), ("process_path", "")]);
    window.idle_time_ms = (now - last_input) as u32;
    window.is_afk = window.idle_time_ms > 180_000;
    let signal = |source| Signal {
        is_available: true,
        is_active: matches!(playback, Playback::Playing | Playback::Audio),
        source_app_id: Some(window.exe_name.clone()),
        signal_source: Some(source),
        ..Default::default()
    };
    let (system, audio) = match playback {
        Playback::Playing | Playback::Stopped => (signal(Source::SystemMedia), Signal::default()),
        Playback::Audio => (Signal::default(), signal(Source::AudioSession)),
        Playback::Missing => (Signal::default(), Signal::default()),
    };
    let (status, next) = resolve_tracking_status_with_runtime(SustainedParticipationStatusInput {
        exe_name: &window.exe_name,
        process_path: "",
        idle_time_ms: window.idle_time_ms,
        is_afk: window.is_afk,
        continuity_window_secs,
        sustained_participation_secs: 900,
        tracking_paused: false,
        now_ms: now,
        previous_state: state,
        system_media_signal: &system,
        audio_signal: &audio,
    });
    *state = next;
    TrackingLoopState {
        continuity_window_secs,
        sustained_participation_secs: 900,
        tracking_paused: false,
        app_tracking_enabled: true,
        anonymous_web: false,
        capture_window_title: true,
        tracked_window: apply_tracking_mode_window_state(window, &status),
        tracking_status: status,
    }
}

#[tokio::test]
async fn playback_end_preserves_verified_time_in_committed_sessions() {
    use Playback::*;
    for (last_playing, stop, last_input, expected) in [
        (301_000, Stopped, 1_000, 301_000),
        (301_000, Missing, 1_000, 301_000),
        (121_000, Stopped, 1_000, 121_000),
        (121_000, Missing, 1_000, 121_000),
        (301_000, Stopped, 302_000, 302_000),
        (895_000, Missing, 1_000, 895_000),
        (900_000, Playing, 1_000, 901_000),
    ] {
        let pool = setup_test_db().await;
        let data = data_store(&pool);
        sessions::start_session(&pool, "Editor", "Editor.exe", "", 1_500, 1_500)
            .await
            .unwrap();
        let mut state = Default::default();
        let source = if matches!(stop, Missing) {
            Audio
        } else {
            Playing
        };
        let mut previous = sample(&mut state, last_playing, 1_000, source);
        for now in (last_playing + 1_000..=last_playing + 185_000).step_by(1_000) {
            let current = sample(&mut state, now, last_input, stop);
            let window = Some(&previous.tracked_window);
            let status = Some(&previous.tracking_status);
            if current
                .seal_stop(&data, window, status, now, true)
                .await
                .unwrap()
                .is_some()
            {
                break;
            }
            if current.tracked_window.is_afk {
                transition::apply_window_transition(
                    &data,
                    window,
                    &current.tracked_window,
                    now,
                    now,
                    active_session::start_session_for_transition,
                )
                .await
                .unwrap();
                break;
            }
            previous = current;
        }
        let row: (i64, i64) = sqlx::query_as("SELECT end_time, duration FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row, (expected, expected - 1_500));
    }
}

#[tokio::test]
async fn shortening_the_live_idle_setting_cannot_erase_playback() {
    let pool = setup_test_db().await;
    let data = data_store(&pool);
    sessions::start_session(&pool, "Editor", "Editor.exe", "", 81_000, 81_000)
        .await
        .unwrap();
    let mut state = Default::default();
    let previous = sample(&mut state, 121_000, 1_000, Playback::Playing);
    let current = sample_for(
        &mut state,
        122_000,
        1_000,
        Playback::Stopped,
        "Editor.exe",
        60,
    );
    // Windows still uses the startup threshold of 180 s.
    assert!(!current.tracked_window.is_afk);
    assert!(!current.tracking_status.is_tracking_active);
    current
        .seal_stop(
            &data,
            Some(&previous.tracked_window),
            Some(&previous.tracking_status),
            122_000,
            true,
        )
        .await
        .unwrap()
        .unwrap();
    let row: (i64, i64) = sqlx::query_as("SELECT end_time, duration FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(row, (121_000, 40_000));
}

#[test]
fn only_a_new_match_can_restart_grace_after_playback_ends() {
    use Playback::*;
    for stop in [Missing, Stopped] {
        let mut state = Default::default();
        sample(&mut state, 301_000, 1_000, Playing);
        let first = sample(&mut state, 302_000, 1_000, stop);
        assert_eq!(
            first.tracking_status.is_tracking_active,
            matches!(stop, Missing)
        );
        for t in 303..=340 {
            let current = sample(&mut state, t * 1_000, 1_000, Missing);
            if matches!(stop, Stopped) || t >= 317 {
                assert!(!current.tracking_status.is_tracking_active, "t={t}");
            }
        }
        assert!(
            sample(&mut state, 341_000, 1_000, Playing)
                .tracking_status
                .is_tracking_active
        );
        assert!(
            sample(&mut state, 342_000, 1_000, Missing)
                .tracking_status
                .is_tracking_active
        );
        assert!(
            sample(&mut state, 343_000, 1_000, Playing)
                .tracking_status
                .is_tracking_active
        );
    }
}

async fn anonymous_pool() -> sqlx::SqlitePool {
    let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
    for migration in crate::data::schema::tracker_migrations() {
        pool.execute(migration.sql).await.unwrap();
    }
    pool
}

#[tokio::test]
async fn switching_anonymous_apps_keeps_playback_without_transferring_grace() {
    let pool = anonymous_pool().await;
    let data = data_store(&pool);
    let mut state = Default::default();
    let previous = sample(&mut state, 121_000, 1_000, Playback::Audio);
    data.observe_anonymous_activity(1_500, false).await.unwrap();
    data.observe_anonymous_activity(121_000, false)
        .await
        .unwrap();
    let mut viewer = Default::default();
    let mut current = sample_for(
        &mut viewer,
        122_000,
        1_000,
        Playback::Missing,
        "Viewer.exe",
        180,
    );
    current.app_tracking_enabled = false;
    assert!(!current.ends_previous_anonymous_segment(false, &state));
    assert!(current.ends_previous_anonymous_segment(true, &state));
    current
        .close_anonymous_segment(
            &data,
            &Default::default(),
            Some(&previous.tracked_window),
            Some(&previous.tracking_status),
            122_000,
            122_000,
        )
        .await
        .unwrap();
    data.observe_anonymous_activity(122_000, false)
        .await
        .unwrap();
    let away = sample_for(
        &mut viewer,
        182_000,
        1_000,
        Playback::Missing,
        "Viewer.exe",
        180,
    );
    assert!(!away.tracking_status.is_tracking_active);
    transition::apply_window_transition(
        &data,
        Some(&current.tracked_window),
        &away.tracked_window,
        182_000,
        182_000,
        active_session::start_session_for_transition,
    )
    .await
    .unwrap();
    let rows = anonymous_activity::read_range(&pool, 0, 183_000)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].end_time, Some(122_000));
}

#[tokio::test]
async fn anonymous_playback_respects_both_the_signal_and_web_grant_cutoffs() {
    for (grant, expected) in [(300_000, 300_000), (302_000, 301_000)] {
        let pool = anonymous_pool().await;
        let data = data_store(&pool);
        data.observe_anonymous_activity(1_500, true).await.unwrap();
        data.observe_anonymous_activity(301_000, true)
            .await
            .unwrap();
        let mut state = Default::default();
        let previous = sample(&mut state, 301_000, 1_000, Playback::Playing);
        let current = sample(&mut state, 302_000, 1_000, Playback::Stopped);
        current
            .close_anonymous_segment(
                &data,
                &Default::default(),
                Some(&previous.tracked_window),
                Some(&previous.tracking_status),
                grant,
                302_000,
            )
            .await
            .unwrap();
        let rows = anonymous_activity::read_range(&pool, 0, 303_000)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].end_time, Some(expected));
    }
}

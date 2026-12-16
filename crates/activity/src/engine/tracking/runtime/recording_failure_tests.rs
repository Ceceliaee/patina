use super::super::runtime_snapshot::TrackingRuntimeProbeStatus;
use super::super::test_fixtures::{data_store, make_window};
use super::window_polling::WindowPollOutcome;
use super::*;
use crate::{load_app_preferences, open_database, ActivityBridges, Preferences, RecordingSignals};
use sqlx::{Executor, SqlitePool};
use tokio::sync::{mpsc, oneshot};

type Poll = oneshot::Sender<WindowPollOutcome>;

struct Sampler {
    requests: mpsc::UnboundedReceiver<Poll>,
    ready: Option<Poll>,
    health: Arc<watchdog::RuntimeHealthState>,
    task: tokio::task::JoinHandle<Result<(), String>>,
}

impl Sampler {
    async fn start(host: &RecordingSignals, pool: &SqlitePool) -> Self {
        let health = Arc::new(watchdog::RuntimeHealthState::default());
        let (send, mut requests) = mpsc::unbounded_channel();
        let task = tokio::spawn(run_with_poll(
            host.clone(),
            health.clone(),
            data_store(pool).clone_store(),
            move || {
                let (reply, sample) = oneshot::channel();
                send.send(reply).unwrap();
                async { sample.await.unwrap() }
            },
        ));
        let ready = requests.recv().await;
        Self {
            requests,
            ready,
            health,
            task,
        }
    }

    async fn sample(&mut self, exe: &str, title: &str) {
        self.ready
            .take()
            .unwrap()
            .send(WindowPollOutcome {
                window: make_window(&[("exe_name", exe), ("title", title), ("process_path", "")]),
                probe_status: TrackingRuntimeProbeStatus::Ok,
                degraded_reason: None,
                probe_diagnostics: Default::default(),
            })
            .unwrap();
        // The next poll begins after the transition lock has been released.
        self.ready = Some(
            tokio::time::timeout(Duration::from_secs(10), self.requests.recv())
                .await
                .expect("recorder blocked")
                .expect("recorder exited"),
        );
    }

    async fn stop(self) {
        self.task.abort();
        assert!(self.task.await.unwrap_err().is_cancelled());
    }
}

fn preferences(host: &RecordingSignals, pool: &SqlitePool) -> Preferences {
    Preferences::with_recording(
        pool.clone(),
        std::rc::Rc::new(std::cell::Cell::new(crate::Locale::EnUs)),
        host.clone(),
        Arc::new(ActivityBridges::new(pool.clone(), host.clone())),
    )
}

async fn break_title_read(pool: &SqlitePool) {
    // Only the global setting fails to decode. Application policy reads still work.
    pool.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('title_recording_enabled',CAST(X'FF' AS TEXT))").await.unwrap();
    assert!(data_store(pool)
        .load_title_recording_enabled()
        .await
        .is_err());
}

#[tokio::test]
async fn verified_title_preference_survives_a_failed_reread_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("titles.db");
    let pool = open_database(&path).await.unwrap();
    tracker_settings::save_setting_value(&pool, "title_recording_enabled", "0")
        .await
        .unwrap();
    let initial = load_app_preferences(pool.clone()).await.unwrap();
    assert!(!initial.titles);
    break_title_read(&pool).await;
    let host = RecordingSignals::new(|| {});
    startup::initialize_tracker(&host, &data_store(&pool), Some(initial.titles))
        .await
        .unwrap();
    tracker_settings::save_setting_value(&pool, "title_recording_enabled", "0")
        .await
        .unwrap();
    let mut sampler = Sampler::start(&host, &pool).await;
    sampler.sample("editor.exe", "First private title").await;
    sampler.sample("editor.exe", "Second private title").await;
    sampler.sample("viewer.exe", "Third private title").await;
    sampler.stop().await;
    pool.close().await;

    let pool = open_database(&path).await.unwrap();
    let host = RecordingSignals::new(|| {});
    startup::initialize_tracker(&host, &data_store(&pool), None)
        .await
        .unwrap();
    let rows: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT exe_name, window_title, duration FROM sessions ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, "editor.exe");
    assert!(rows[0].2 > 0);
    assert!(rows.iter().all(|row| row.1.is_empty()));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM session_title_samples")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );

    let mut enabled = initial.clone();
    enabled.titles = true;
    preferences(&host, &pool)
        .save_preferences(initial, enabled)
        .await
        .unwrap();
    tracker_settings::save_setting_value(
        &pool,
        "__app_override::viewer.exe",
        r#"{"captureTitle":false}"#,
    )
    .await
    .unwrap();
    let mut sampler = Sampler::start(&host, &pool).await;
    sampler.sample("viewer.exe", "Still private").await;
    sampler.sample("editor.exe", "New public title").await;
    sampler.stop().await;
    let saved: Vec<String> = sqlx::query_scalar("SELECT title FROM session_title_samples")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(saved, ["New public title"]);
    pool.close().await;
}

#[tokio::test]
async fn unknown_global_policy_skips_titles_then_retries_while_recording() {
    let dir = tempfile::tempdir().unwrap();
    let pool = open_database(&dir.path().join("unknown.db")).await.unwrap();
    break_title_read(&pool).await;
    let host = RecordingSignals::new(|| {});
    startup::initialize_tracker(&host, &data_store(&pool), None)
        .await
        .unwrap();
    assert!(!host.titles().is_enabled());
    let mut sampler = Sampler::start(&host, &pool).await;
    sampler.sample("editor.exe", "Unverified").await;
    let active: String =
        sqlx::query_scalar("SELECT window_title FROM sessions WHERE end_time IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(active.is_empty());
    tracker_settings::save_setting_value(&pool, "title_recording_enabled", "1")
        .await
        .unwrap();
    sampler.sample("editor.exe", "Verified").await;
    sampler.stop().await;
    let saved: Vec<String> = sqlx::query_scalar("SELECT title FROM session_title_samples")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(saved, ["Verified"]);
    pool.close().await;
}

#[tokio::test]
async fn late_title_read_does_not_override_a_saved_choice() {
    let dir = tempfile::tempdir().unwrap();
    let pool = open_database(&dir.path().join("delayed.db")).await.unwrap();
    let host = RecordingSignals::new(|| {});
    let data = data_store(&pool);
    let connection = pool.acquire().await.unwrap();
    let verification = host.titles().ensure_verified(&data);
    tokio::pin!(verification);
    assert!(futures_util::poll!(&mut verification).is_pending());
    host.titles().set_enabled(false);
    drop(connection);
    verification.await.unwrap();
    assert!(data.load_title_recording_enabled().await.unwrap());
    assert!(!host.titles().is_enabled());
    pool.close().await;
}

const REJECT_CLOSE: &str = "CREATE TEMP TRIGGER reject_anonymous_close
    BEFORE UPDATE OF end_time ON anonymous_activity
    WHEN OLD.end_time IS NULL AND NEW.end_time IS NOT NULL
    BEGIN SELECT RAISE(ABORT, 'injected anonymous close failure'); END";
const ALLOW_CLOSE: &str = "DROP TRIGGER reject_anonymous_close";

#[tokio::test]
async fn anonymous_close_retries_at_the_original_app_or_web_boundary() {
    for web in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let pool = open_database(&dir.path().join("retry.db")).await.unwrap();
        let host = RecordingSignals::new(|| {});
        let data = data_store(&pool);
        startup::initialize_tracker(&host, &data, None)
            .await
            .unwrap();
        let mut sampler = Sampler::start(&host, &pool).await;
        let expiry = now_ms() - 1_000;
        if web {
            let reported = expiry - crate::domain::web_activity::WEB_ACTIVITY_OBSERVATION_TTL_MS;
            let window = make_window(&[
                ("exe_name", "chrome.exe"),
                ("title", "Page"),
                ("process_path", ""),
            ]);
            data.observe_anonymous_activity(reported, true)
                .await
                .unwrap();
            host.titles().confirm_anonymous_web(&window, reported, None);
        } else {
            tracker_settings::save_setting_value(
                &pool,
                "__app_override::private.exe",
                r#"{"track":false}"#,
            )
            .await
            .unwrap();
            sampler.sample("private.exe", "Private").await;
        }
        let last = sampler.health.snapshot().last_successful_sample_ms;
        pool.execute(REJECT_CLOSE).await.unwrap();
        let first_attempt = now_ms();
        sampler
            .sample(if web { "chrome.exe" } else { "viewer.exe" }, "Page")
            .await;
        let boundary = host
            .projection()
            .pending_anonymous()
            .expect("injected fault missed");
        if web {
            assert_eq!(boundary.segment_end, expiry);
        } else {
            assert!(boundary.segment_end >= first_attempt);
        }
        assert!(host
            .projection()
            .snapshot()
            .is_none_or(|s| !s.status.is_tracking_active));
        assert_eq!(sampler.health.snapshot().last_successful_sample_ms, last);
        assert!(data.load_active_session().await.unwrap().is_none());
        let still_open: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM anonymous_activity WHERE end_time IS NULL")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(still_open, 1);
        pool.execute(ALLOW_CLOSE).await.unwrap();
        let resumed = now_ms();
        assert!(boundary.segment_end < resumed);
        sampler.sample("editor.exe", "Fresh").await;
        let active = data.load_active_session().await.unwrap().unwrap();
        assert_eq!(active.exe_name, "editor.exe");
        assert!(active.start_time >= resumed);
        assert_eq!(
            sampler.health.snapshot().last_successful_sample_ms,
            Some(active.start_time)
        );
        assert!(host.projection().pending_anonymous().is_none());
        let closed: Vec<(i64, i64, bool)> =
            sqlx::query_as("SELECT end_time, observed_until, is_web FROM anonymous_activity")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(closed, [(boundary.segment_end, boundary.segment_end, web)]);
        sampler.stop().await;
        pool.close().await;
    }
}

#[tokio::test]
async fn paused_recording_reconciles_an_earlier_anonymous_close_before_resume() {
    let dir = tempfile::tempdir().unwrap();
    let pool = open_database(&dir.path().join("pause.db")).await.unwrap();
    let host = RecordingSignals::new(|| {});
    let data = data_store(&pool);
    startup::initialize_tracker(&host, &data, None)
        .await
        .unwrap();
    let prefs = preferences(&host, &pool);
    let original = prefs.preferences().await.unwrap();
    let mut paused = original.clone();
    paused.paused = true;
    tracker_settings::save_setting_value(
        &pool,
        "__app_override::private.exe",
        r#"{"track":false}"#,
    )
    .await
    .unwrap();
    let mut sampler = Sampler::start(&host, &pool).await;
    sampler.sample("private.exe", "Private").await;
    let last = sampler.health.snapshot().last_successful_sample_ms;
    pool.execute(REJECT_CLOSE).await.unwrap();
    sampler.sample("editor.exe", "First attempt").await;
    let cutoff = host.projection().pending_anonymous().unwrap().segment_end;
    sampler.sample("viewer.exe", "Second attempt").await;
    assert_eq!(
        host.projection().pending_anonymous().unwrap().segment_end,
        cutoff
    );
    assert_eq!(sampler.health.snapshot().last_successful_sample_ms, last);
    assert!(prefs
        .save_preferences(original.clone(), paused.clone())
        .await
        .is_err());
    assert!(!prefs.preferences().await.unwrap().paused);
    assert!(
        !host
            .projection()
            .snapshot()
            .unwrap()
            .status
            .is_tracking_active
    );
    pool.execute(ALLOW_CLOSE).await.unwrap();
    prefs
        .save_preferences(original.clone(), paused.clone())
        .await
        .unwrap();
    let end: i64 = sqlx::query_scalar("SELECT end_time FROM anonymous_activity")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(end, cutoff);
    prefs.save_preferences(paused, original).await.unwrap();
    // A window already being polled when pause was committed is stale.
    sampler.sample("stale.exe", "Old generation").await;
    assert!(data.load_active_session().await.unwrap().is_none());
    sampler.sample("after.exe", "Resumed").await;
    let recorded: Vec<String> = sqlx::query_scalar("SELECT exe_name FROM sessions")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(recorded, ["after.exe"]);
    sampler.stop().await;
    pool.close().await;
}

#[tokio::test]
async fn interrupted_close_recovers_only_the_last_anonymous_observation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("interrupted.db");
    let pool = open_database(&path).await.unwrap();
    let host = RecordingSignals::new(|| {});
    startup::initialize_tracker(&host, &data_store(&pool), None)
        .await
        .unwrap();
    tracker_settings::save_setting_value(
        &pool,
        "__app_override::private.exe",
        r#"{"track":false}"#,
    )
    .await
    .unwrap();
    let mut sampler = Sampler::start(&host, &pool).await;
    sampler.sample("private.exe", "Private").await;
    sampler.sample("private.exe", "Private").await;
    let last = sampler.health.snapshot().last_successful_sample_ms.unwrap();
    pool.execute(REJECT_CLOSE).await.unwrap();
    sampler.sample("editor.exe", "Failed").await;
    assert!(host.projection().pending_anonymous().unwrap().segment_end > last);
    sampler.stop().await;
    pool.close().await;

    let pool = open_database(&path).await.unwrap();
    let host = RecordingSignals::new(|| {});
    let data = data_store(&pool);
    startup::initialize_tracker(&host, &data, None)
        .await
        .unwrap();
    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT end_time,observed_until FROM anonymous_activity")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows, [(last, last)]);
    assert!(data.load_active_session().await.unwrap().is_none());
    pool.close().await;
}

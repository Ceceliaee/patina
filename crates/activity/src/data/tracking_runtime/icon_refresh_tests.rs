use crate::data::{schema, tracking_runtime::TrackingRuntimeDataStore};
use crate::engine::tracking::metadata::{
    ensure_icon_cache_with, IconFailureCache, IconMetadataSource, ICON_REFRESH_INTERVAL_MS,
};
use crate::engine::tracking::ports::{TrackingDataError, TrackingDataStore};
use sqlx::{Executor, SqlitePool};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Semaphore;

fn source(exe: &str) -> IconMetadataSource<'_> {
    IconMetadataSource {
        process_id: 0,
        exe_name: exe,
        process_path: "",
        app_user_model_id: "",
        window_class: "",
        root_owner_hwnd: "",
        hwnd: "",
    }
}

async fn fixture(exe: &str, time: Option<i64>) -> (SqlitePool, TrackingRuntimeDataStore) {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
        .await
        .unwrap();
    sqlx::query("INSERT INTO icon_cache VALUES (?, 'old', ?)")
        .bind(exe)
        .bind(time)
        .execute(&pool)
        .await
        .unwrap();
    let store = TrackingRuntimeDataStore::new(pool.clone());
    (pool, store)
}

#[tokio::test]
async fn refresh_pipeline_preserves_fresh_icons_and_refreshes_only_when_due() {
    let failures = IconFailureCache::default();
    let exe = "refresh-pipeline.exe";
    let (pool, store) = fixture(exe, Some(100)).await;
    let calls = AtomicUsize::new(0);
    refresh(
        &failures,
        &store,
        source(exe),
        || 101,
        || async {
            calls.fetch_add(1, Ordering::SeqCst);
            Some("unexpected".into())
        },
    )
    .await
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let now = 100 + ICON_REFRESH_INTERVAL_MS;
    refresh(
        &failures,
        &store,
        source(exe),
        || now,
        || async {
            calls.fetch_add(1, Ordering::SeqCst);
            Some("new".into())
        },
    )
    .await
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let row: (String, i64) = sqlx::query_as("SELECT icon_base64, last_updated FROM icon_cache")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(row, ("new".into(), now));
    refresh(
        &failures,
        &store,
        source(exe),
        || now + 1,
        || async { panic!("already confirmed") },
    )
    .await
    .unwrap();
    pool.close().await;
}

#[tokio::test]
async fn failed_refresh_retains_old_icon_and_backs_off_even_for_packaged_apps() {
    let failures = IconFailureCache::default();
    let exe = "refresh-failure.exe";
    let (pool, store) = fixture(exe, None).await;
    let mut identity = source(exe);
    identity.app_user_model_id = "package!App";
    refresh(&failures, &store, identity, || 10_000, || async { None })
        .await
        .unwrap();
    refresh(
        &failures,
        &store,
        identity,
        || 50_000,
        || async { panic!("refresh must use long backoff") },
    )
    .await
    .unwrap();
    let row: (String, Option<i64>) =
        sqlx::query_as("SELECT icon_base64, last_updated FROM icon_cache")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(row, ("old".into(), None));
    refresh(
        &failures,
        &store,
        identity,
        || 10_000 + (60 * 60 * 1000),
        || async { Some("old".into()) },
    )
    .await
    .unwrap();
    assert_eq!(
        store.read_icon_cache(exe).await.unwrap().last_updated,
        Some(Some(10_000 + (60 * 60 * 1000)))
    );
    pool.close().await;
}

#[tokio::test]
async fn one_fixture_failure_cannot_hide_another_fixtures_icon() {
    let exe = "fixture-isolation.exe";
    for package in ["", "fixture!App"] {
        for delay in [0, 1, 15_000] {
            let (_, first) = fixture(exe, None).await;
            let (_, second) = fixture(exe, None).await;
            let mut identity = source(exe);
            identity.app_user_model_id = package;
            let failed = IconFailureCache::default();
            let healthy = IconFailureCache::default();
            refresh(&failed, &first, identity, || 10, || async { None })
                .await
                .unwrap();
            refresh(
                &healthy,
                &second,
                identity,
                || 10 + delay,
                || async { Some("new".into()) },
            )
            .await
            .unwrap();
            assert_eq!(
                first.read_icon_cache(exe).await.unwrap().last_updated,
                Some(None)
            );
            assert_eq!(
                second.read_icon_cache(exe).await.unwrap().last_updated,
                Some(Some(10 + delay)),
            );
        }
    }
}

#[tokio::test]
async fn in_flight_refresh_is_deduplicated_and_cancellation_releases_guard() {
    let failures = Arc::new(IconFailureCache::default());
    let exe = "refresh-in-flight.exe";
    let (pool, store) = fixture(exe, None).await;
    let (started, ready) = tokio::sync::oneshot::channel();
    let task_store = store.clone();
    let task_failures = failures.clone();
    let task = tokio::spawn(async move {
        refresh(
            &task_failures,
            &task_store,
            source(exe),
            || 10,
            || async {
                started.send(()).unwrap();
                std::future::pending::<Option<String>>().await
            },
        )
        .await
    });
    ready.await.unwrap();
    let visible: String = sqlx::query_scalar("SELECT icon_base64 FROM icon_cache WHERE exe_name=?")
        .bind(exe)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(visible, "old");
    refresh(
        &failures,
        &store,
        source(exe),
        || 10,
        || async { panic!("duplicate extraction") },
    )
    .await
    .unwrap();
    task.abort();
    let _ = task.await;
    refresh(
        &failures,
        &store,
        source(exe),
        || 11,
        || async { Some("new".into()) },
    )
    .await
    .unwrap();
    assert_eq!(
        store.read_icon_cache(exe).await.unwrap().last_updated,
        Some(Some(11))
    );
    pool.close().await;
}

async fn refresh<F, Fut>(
    failures: &IconFailureCache,
    data: &dyn TrackingDataStore,
    source: IconMetadataSource<'_>,
    clock: impl Fn() -> i64,
    extract: F,
) -> Result<(), TrackingDataError>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    ensure_icon_cache_with(
        data,
        source,
        clock,
        &Arc::new(Semaphore::new(2)),
        failures,
        |permit| async move {
            let _permit = permit;
            extract().await
        },
    )
    .await
}

#[tokio::test]
async fn exhausted_capacity_does_not_mark_confirmation_and_can_retry() {
    let failures = IconFailureCache::default();
    let exe = "refresh-capacity.exe";
    let (pool, store) = fixture(exe, None).await;
    let semaphore = Arc::new(Semaphore::new(1));
    let permit = semaphore.clone().acquire_owned().await.unwrap();
    ensure_icon_cache_with(
        &store,
        source(exe),
        || 100,
        &semaphore,
        &failures,
        |_permit| async { panic!("capacity exhausted") },
    )
    .await
    .unwrap();
    assert_eq!(
        store.read_icon_cache(exe).await.unwrap().last_updated,
        Some(None)
    );
    drop(permit);
    ensure_icon_cache_with(
        &store,
        source(exe),
        || 100,
        &semaphore,
        &failures,
        |_permit| async { Some("old".into()) },
    )
    .await
    .unwrap();
    assert_eq!(
        store.read_icon_cache(exe).await.unwrap().last_updated,
        Some(Some(100))
    );
    pool.close().await;
}

#[tokio::test]
async fn refresh_query_cost_and_observable_work_counts() {
    let failures = IconFailureCache::default();
    let exe = "refresh-measure.exe";
    let (pool, store) = fixture(exe, Some(100)).await;
    let mut tx = pool.begin().await.unwrap();
    for index in 0..256 {
        sqlx::query("INSERT INTO icon_cache VALUES (?, ?, 100)")
            .bind(format!("app-{index}.exe"))
            .bind("a".repeat(4096))
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let mut baseline = Vec::new();
    let mut fresh = Vec::new();
    for _ in 0..200 {
        let start = std::time::Instant::now();
        sqlx::query("SELECT exe_name FROM icon_cache WHERE exe_name = ? COLLATE NOCASE LIMIT 1")
            .bind(exe)
            .fetch_optional(&pool)
            .await
            .unwrap();
        baseline.push(start.elapsed().as_micros());
        let start = std::time::Instant::now();
        refresh(
            &failures,
            &store,
            source(exe),
            || 101,
            || async { panic!("fresh cache must not extract") },
        )
        .await
        .unwrap();
        fresh.push(start.elapsed().as_micros());
    }
    for (name, mut samples) in [
        ("baseline-existence-query", baseline),
        ("fresh-refresh-pipeline", fresh),
    ] {
        samples.sort_unstable();
        println!(
            "ICON_REFRESH_COST scenario={name} samples={} avg_us={} p50_us={} p95_us={} max_us={}",
            samples.len(),
            samples.iter().sum::<u128>() / samples.len() as u128,
            samples[100],
            samples[190],
            samples[199]
        );
    }
    let time: i64 = sqlx::query_scalar(
        "SELECT last_updated FROM icon_cache WHERE exe_name = 'refresh-measure.exe'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(time, 100);
    for (name, icon) in [("same", "old"), ("changed", "new")] {
        let start = std::time::Instant::now();
        let current = store.read_icon_cache(exe).await.unwrap();
        let changed = (current.confirm)(icon.into(), 200).await.unwrap();
        assert_eq!(changed, name == "changed");
        println!(
            "ICON_REFRESH_COST scenario={name} samples=1 elapsed_us={}",
            start.elapsed().as_micros()
        );
    }
    pool.close().await;
}

#[tokio::test]
async fn cancelled_icon_waiter_keeps_native_capacity_until_worker_finishes() {
    let failures = Arc::new(IconFailureCache::default());
    let (pool, store) = fixture("cancelled-native-icon.exe", None).await;
    let semaphore = Arc::new(Semaphore::new(1));
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::sync_channel(1);
    let task_store = store.clone();
    let task_semaphore = semaphore.clone();
    let task_failures = failures.clone();
    let task = tokio::spawn(async move {
        ensure_icon_cache_with(
            &task_store,
            source("cancelled-native-icon.exe"),
            || 100,
            &task_semaphore,
            &task_failures,
            |permit| async move {
                crate::engine::tracking::metadata::run_icon_extraction(permit, move || {
                    let _ = started.send(());
                    let _ = blocked.recv_timeout(std::time::Duration::from_secs(5));
                    Some("late-result".into())
                })
                .await
            },
        )
        .await
    });
    ready.await.unwrap();
    task.abort();
    let _ = task.await;
    assert_eq!(
        semaphore.available_permits(),
        0,
        "cancellation freed a still-running native slot"
    );
    for _ in 0..32 {
        ensure_icon_cache_with(
            &store,
            source("new-native-icon.exe"),
            || 101,
            &semaphore,
            &failures,
            |_permit| async { panic!("cancelled native work allowed replacement work") },
        )
        .await
        .unwrap();
    }
    release.send(()).unwrap();
    let permit = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        semaphore.clone().acquire_owned(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        store
            .read_icon_cache("cancelled-native-icon.exe")
            .await
            .unwrap()
            .last_updated,
        Some(None),
        "cancelled caller must not confirm the late icon"
    );
    drop(permit);
    ensure_icon_cache_with(
        &store,
        source("cancelled-native-icon.exe"),
        || 102,
        &semaphore,
        &failures,
        |_permit| async { Some("recovered".into()) },
    )
    .await
    .unwrap();
    assert_eq!(
        store
            .read_icon_cache("cancelled-native-icon.exe")
            .await
            .unwrap()
            .last_updated,
        Some(Some(102))
    );
    pool.close().await;
}

#[tokio::test]
async fn refresh_write_failure_enters_backoff_without_losing_cached_content() {
    let failures = IconFailureCache::default();
    let exe = "refresh-write-failure.exe";
    let (pool, store) = fixture(exe, None).await;
    pool.execute("CREATE TRIGGER fail_icon_update BEFORE UPDATE ON icon_cache BEGIN SELECT RAISE(ABORT, 'fixture write error'); END;").await.unwrap();
    assert!(refresh(
        &failures,
        &store,
        source(exe),
        || 10,
        || async { Some("new".into()) }
    )
    .await
    .is_err());
    refresh(
        &failures,
        &store,
        source(exe),
        || 11,
        || async { panic!("write failures must back off") },
    )
    .await
    .unwrap();
    assert_eq!(
        store.read_icon_cache(exe).await.unwrap().last_updated,
        Some(None)
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT icon_base64 FROM icon_cache")
            .fetch_one(&pool)
            .await
            .unwrap(),
        "old"
    );
    pool.close().await;
}

#[tokio::test]
async fn successful_confirmation_survives_database_reopen() {
    let failures = IconFailureCache::default();
    let path =
        std::env::temp_dir().join(format!("patina-icon-reopen-{}.sqlite", std::process::id()));
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options.clone())
        .await
        .unwrap();
    pool.execute(schema::CURRENT_BASELINE_SCHEMA_SQL)
        .await
        .unwrap();
    let store = TrackingRuntimeDataStore::new(pool.clone());
    refresh(
        &failures,
        &store,
        source("reopened.exe"),
        || 100,
        || async { Some("icon".into()) },
    )
    .await
    .unwrap();
    // Explicit connection close waits for the single SQLite worker's shutdown
    // before the fixture is reopened or deleted.
    pool.acquire().await.unwrap().close().await.unwrap();
    pool.close().await;
    let reopened = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    let store = TrackingRuntimeDataStore::new(reopened.clone());
    refresh(
        &failures,
        &store,
        source("reopened.exe"),
        || 101,
        || async { panic!("persisted confirmation must survive a process restart") },
    )
    .await
    .unwrap();
    assert_eq!(
        store
            .read_icon_cache("reopened.exe")
            .await
            .unwrap()
            .last_updated,
        Some(Some(100))
    );
    reopened.acquire().await.unwrap().close().await.unwrap();
    reopened.close().await;
    std::fs::remove_file(path).unwrap();
}

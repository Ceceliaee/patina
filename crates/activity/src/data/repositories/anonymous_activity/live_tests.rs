use super::*;
use sqlx::Executor;

async fn live_count(pool: &Pool<Sqlite>) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM anonymous_activity_live_segments")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn native_boundary_clips_every_owned_fragment_across_web_expiry_and_reentry() {
    let pool = tests::setup().await;
    for mask in 0..8 {
        for cutoff in 0..=5 {
            pool.execute("DELETE FROM anonymous_activity")
                .await
                .unwrap();
            observe(&pool, 0, false).await.unwrap();
            for tick in 1..=3 {
                let web = mask & (1 << (tick - 1)) != 0;
                observe(&pool, tick, web).await.unwrap();
                if web {
                    close_segment(&pool, tick + 1, None).await.unwrap();
                }
            }
            close_segment(&pool, 4, None).await.unwrap();
            observe(&pool, 4, false).await.unwrap();
            seal(&pool, cutoff).await.unwrap();
            let rows = read_range(&pool, 0, 5).await.unwrap();
            for tick in 0..5 {
                let occupying: Vec<_> = rows
                    .iter()
                    .filter(|r| r.start_time <= tick && tick < r.end_time.unwrap())
                    .map(|r| r.is_web)
                    .collect();
                let expected = (tick < cutoff)
                    .then(|| (1..=3).contains(&tick) && mask & (1 << (tick - 1)) != 0);
                assert_eq!(
                    occupying,
                    expected.as_slice(),
                    "mask={mask} cutoff={cutoff} tick={tick}"
                );
            }
            assert_eq!(live_count(&pool).await, 0);
        }
    }
}

#[tokio::test]
async fn anonymous_live_set_grows_per_split_and_is_disposed_at_named_start() {
    let pool = tests::setup().await;
    let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "EXPLAIN QUERY PLAN {CLIP_LIVE_SEGMENTS_SQL}"
    )))
    .bind(200)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        plan.iter().any(
            |step| step.3.contains("SEARCH anonymous_activity USING INDEX")
                && step.3.contains("(id=?)")
        ),
        "{plan:?}"
    );
    for tick in 0..100 {
        observe(&pool, tick, false).await.unwrap();
    }
    assert_eq!(live_count(&pool).await, 1);
    for tick in 100..200 {
        observe(&pool, tick, tick % 2 == 0).await.unwrap();
    }
    assert_eq!(live_count(&pool).await, 101);
    super::super::sessions::start_session(&pool, "Editor", "editor.exe", "", 200, 200)
        .await
        .unwrap();
    assert_eq!(live_count(&pool).await, 0);
    let closed = read_range(&pool, 0, 210).await.unwrap();
    assert_eq!(
        closed
            .iter()
            .map(|r| r.end_time.unwrap() - r.start_time)
            .sum::<i64>(),
        200
    );
    observe(&pool, 210, true).await.unwrap();
    seal(&pool, 5).await.unwrap();
    assert_eq!(read_range(&pool, 0, 210).await.unwrap(), closed);
    let end: i64 = sqlx::query_scalar("SELECT end_time FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(end, 210);
}

#[tokio::test]
async fn browser_page_end_only_seals_web_and_preserves_pending_native_cutoff() {
    use crate::data::web_activity_store::SqliteWebActivityStore;
    use crate::engine::web_activity::WebActivityStore;
    let pool = tests::setup().await;
    let web = SqliteWebActivityStore::new(pool.clone());
    observe(&pool, 0, false).await.unwrap();
    assert!(!web.seal_anonymous(2).await.unwrap());
    assert_eq!(
        web.record_anonymous(5).await.unwrap(),
        AnonymousObservation::Started
    );
    assert!(web.seal_anonymous(7).await.unwrap());
    assert!(!web.seal_anonymous(8).await.unwrap());
    observe(&pool, 9, false).await.unwrap();
    seal(&pool, 3).await.unwrap();
    let rows = read_range(&pool, 0, 10).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].start_time, rows[0].end_time, rows[0].is_web),
        (0, Some(3), false)
    );
    assert_eq!(live_count(&pool).await, 0);
}

#[tokio::test]
async fn reopened_recording_finishes_its_interrupted_anonymous_episode() {
    use crate::data::sqlite_pool::{open_single_connection_sqlite_pool, prepare_pool_schema};
    use crate::data::tracking_runtime::TrackingRuntimeDataStore;
    use crate::engine::tracking::ports::TrackingDataStore;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.db");
    let first = open_single_connection_sqlite_pool(&path, true)
        .await
        .unwrap();
    prepare_pool_schema(&first, &path).await.unwrap();
    observe(&first, 0, false).await.unwrap();
    observe(&first, 5, true).await.unwrap();
    observe(&first, 7, true).await.unwrap();
    first.close().await;

    let reopened = open_single_connection_sqlite_pool(&path, false)
        .await
        .unwrap();
    prepare_pool_schema(&reopened, &path).await.unwrap();
    assert_eq!(live_count(&reopened).await, 2);
    let data = TrackingRuntimeDataStore::new(reopened.clone());
    assert!(data.seal_interrupted_web_activity(100).await.unwrap());
    assert_eq!(live_count(&reopened).await, 0);
    observe(&reopened, 100, false).await.unwrap();
    data.end_active_sessions(2).await.unwrap();
    let rows = read_range(&reopened, 0, 101).await.unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.start_time, r.end_time))
            .collect::<Vec<_>>(),
        [(0, Some(5)), (5, Some(7))]
    );
    reopened.close().await;
}

#[tokio::test]
async fn anonymous_retraction_rolls_back_with_ownership_and_retries() {
    let pool = tests::setup().await;
    observe(&pool, 0, false).await.unwrap();
    observe(&pool, 5, true).await.unwrap();
    pool.execute("CREATE TRIGGER fail_finish BEFORE DELETE ON anonymous_activity_live_segments BEGIN SELECT RAISE(ABORT, 'retry'); END").await.unwrap();
    assert!(seal(&pool, 3).await.is_err());
    assert_eq!(live_count(&pool).await, 2);
    let rows: Vec<(i64, Option<i64>)> =
        sqlx::query_as("SELECT start_time,end_time FROM anonymous_activity ORDER BY start_time")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows, [(0, Some(5)), (5, None)]);
    pool.execute("DROP TRIGGER fail_finish").await.unwrap();
    assert!(seal(&pool, 3).await.unwrap());
    assert!(!seal(&pool, 3).await.unwrap());
    assert_eq!(live_count(&pool).await, 0);
    let rows = read_range(&pool, 0, 10).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].end_time, Some(3));
}

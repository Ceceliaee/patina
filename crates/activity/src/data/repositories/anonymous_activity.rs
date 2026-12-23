use crate::engine::tracking::ports::AnonymousObservation;
use sqlx::{Pool, Row, Sqlite};

#[cfg(test)]
pub use patina_storage::schema::ANONYMOUS_ACTIVITY_SCHEMA_SQL as SCHEMA_SQL;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnonymousActivityRecord {
    pub id: String,
    pub start_time: i64,
    pub end_time: Option<i64>,
    pub observed_until: i64,
    pub is_web: bool,
}

pub async fn observe(
    pool: &Pool<Sqlite>,
    now_ms: i64,
    is_web: bool,
) -> Result<AnonymousObservation, sqlx::Error> {
    let mut tx = pool.begin().await?;
    super::sessions::end_active_sessions_tx(&mut tx, now_ms).await?;
    let active: Option<(String, i64, bool)> = sqlx::query_as(
        "SELECT id, observed_until, is_web FROM anonymous_activity WHERE end_time IS NULL",
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((id, observed_until, previous_web)) = active {
        if now_ms < observed_until {
            return Ok(AnonymousObservation::Stale);
        }
        if previous_web == is_web {
            sqlx::query("UPDATE anonymous_activity SET observed_until = ? WHERE id = ?")
                .bind(now_ms)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            return Ok(AnonymousObservation::Renewed);
        }
        sqlx::query("UPDATE anonymous_activity SET end_time = ?, observed_until = ? WHERE id = ?")
            .bind(now_ms)
            .bind(now_ms)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO anonymous_activity (id, start_time, observed_until, is_web) VALUES (?, ?, ?, ?)")
        .bind(&id).bind(now_ms).bind(now_ms).bind(is_web)
        .execute(&mut *tx).await?;
    sqlx::query("INSERT INTO anonymous_activity_live_segments(id) VALUES(?)")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(AnonymousObservation::Started)
}

pub async fn close_segment(
    pool: &Pool<Sqlite>,
    segment_end: i64,
    native_end: Option<i64>,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let changed = close_open_tx(&mut tx, segment_end).await?;
    let corrected = match native_end {
        Some(cutoff) => finish_live_segments_tx(&mut tx, cutoff).await?,
        None => false,
    };
    tx.commit().await?;
    Ok(changed || corrected)
}

async fn close_open_tx(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    cutoff_ms: i64,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE anonymous_activity SET end_time = MAX(start_time, ?),
         observed_until = MAX(start_time, ?) WHERE end_time IS NULL",
    )
    .bind(cutoff_ms)
    .bind(cutoff_ms)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() != 0)
}

const CLIP_LIVE_SEGMENTS_SQL: &str = "UPDATE anonymous_activity
        SET end_time = MAX(start_time, ?1), observed_until = MAX(start_time, ?1)
        WHERE id IN (SELECT id FROM anonymous_activity_live_segments)
          AND end_time > MAX(start_time, ?1)";

async fn finish_live_segments_tx(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    cutoff_ms: i64,
) -> Result<bool, sqlx::Error> {
    let corrected = sqlx::query(CLIP_LIVE_SEGMENTS_SQL)
        .bind(cutoff_ms)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM anonymous_activity_live_segments")
        .execute(&mut **tx)
        .await?;
    Ok(corrected.rows_affected() > 0)
}

pub async fn seal_tx(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    cutoff_ms: i64,
) -> Result<bool, sqlx::Error> {
    let closed = close_open_tx(tx, cutoff_ms).await?;
    let corrected = finish_live_segments_tx(tx, cutoff_ms).await?;
    Ok(closed || corrected)
}

#[cfg(test)]
pub async fn seal(pool: &Pool<Sqlite>, cutoff_ms: i64) -> Result<bool, sqlx::Error> {
    close_segment(pool, cutoff_ms, Some(cutoff_ms)).await
}

pub async fn seal_web_tx(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    cutoff_ms: i64,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE anonymous_activity SET end_time = MAX(start_time, ?),
         observed_until = MAX(start_time, ?) WHERE end_time IS NULL AND is_web = 1",
    )
    .bind(cutoff_ms)
    .bind(cutoff_ms)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() != 0)
}

pub async fn seal_interrupted(pool: &Pool<Sqlite>, cutoff_ms: i64) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let result = sqlx::query(
        "UPDATE anonymous_activity SET end_time = CASE WHEN observed_until BETWEEN start_time AND ? THEN observed_until ELSE start_time END WHERE end_time IS NULL",
    )
    .bind(cutoff_ms)
    .execute(&mut *tx)
    .await?;
    // Restart and restore have an upper bound for the open row, but no native idle
    // decision about already closed segments in the previous recording.
    sqlx::query("DELETE FROM anonymous_activity_live_segments")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(result.rows_affected() != 0)
}

pub async fn is_available(pool: &Pool<Sqlite>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'anonymous_activity')")
        .fetch_one(pool).await
}

pub async fn read_range(
    pool: &Pool<Sqlite>,
    start_ms: i64,
    end_ms: i64,
) -> Result<Vec<AnonymousActivityRecord>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let rows = read_range_tx(&mut tx, start_ms, end_ms).await?;
    tx.commit().await?;
    Ok(rows)
}

const RANGE_SQL: &str =
    "SELECT id, start_time, end_time, observed_until, is_web FROM anonymous_activity
         WHERE start_time < ? AND COALESCE(end_time, observed_until) > ?
           AND COALESCE(end_time, observed_until) > start_time
         ORDER BY start_time, id";

pub async fn read_range_tx(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    start_ms: i64,
    end_ms: i64,
) -> Result<Vec<AnonymousActivityRecord>, sqlx::Error> {
    let rows = sqlx::query(RANGE_SQL)
        .bind(end_ms)
        .bind(start_ms)
        .fetch_all(&mut **tx)
        .await?;
    Ok(rows.into_iter().map(anonymous_row).collect())
}

// Statistics need positive intervals only. A portable export also accounts
// for candidates with no confirmed duration, including a first observation.
pub(crate) async fn export_candidates(
    pool: &Pool<Sqlite>,
    start_ms: i64,
    end_ms: i64,
    now_ms: i64,
) -> Result<Vec<AnonymousActivityRecord>, sqlx::Error> {
    sqlx::query(
        "SELECT id, start_time, end_time, observed_until, is_web FROM anonymous_activity
         WHERE start_time < ? AND COALESCE(end_time, ?) > ? ORDER BY start_time, id",
    )
    .bind(end_ms)
    .bind(now_ms)
    .bind(start_ms)
    .map(anonymous_row)
    .fetch_all(pool)
    .await
}

fn anonymous_row(row: sqlx::sqlite::SqliteRow) -> AnonymousActivityRecord {
    AnonymousActivityRecord {
        id: row.get("id"),
        start_time: row.get("start_time"),
        end_time: row.get("end_time"),
        observed_until: row.get("observed_until"),
        is_web: row.get("is_web"),
    }
}

pub async fn merge_for_restore(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    rows: &[AnonymousActivityRecord],
) -> Result<(), sqlx::Error> {
    for row in rows {
        // UUID is independent of identity. Existing records win when the same snapshot is merged again.
        sqlx::query(
            "INSERT INTO anonymous_activity(id, start_time, end_time, observed_until, is_web)
            VALUES (?, ?, ?, ?, ?) ON CONFLICT(id) DO NOTHING",
        )
        .bind(&row.id)
        .bind(row.start_time)
        .bind(row.end_time.unwrap_or(row.observed_until))
        .bind(row.observed_until)
        .bind(row.is_web)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Executor;

    pub(super) async fn setup() -> Pool<Sqlite> {
        let pool = Pool::<Sqlite>::connect("sqlite::memory:").await.unwrap();
        pool.execute(crate::data::schema::CURRENT_BASELINE_SCHEMA_SQL)
            .await
            .unwrap();
        pool.execute(crate::data::schema::IMPORT_DATA_SCHEMA_SQL)
            .await
            .unwrap();
        pool.execute(crate::data::schema::IMPORT_DATA_ISOLATION_SCHEMA_SQL)
            .await
            .unwrap();
        pool.execute(crate::data::schema::ACTIVITY_READ_MODELS_SCHEMA_SQL)
            .await
            .unwrap();
        pool.execute(crate::data::schema::WEB_ACTIVITY_SCHEMA_SQL)
            .await
            .unwrap();
        pool.execute(crate::data::schema::WEB_ACTIVITY_SESSION_SCHEMA_SQL)
            .await
            .unwrap();
        pool.execute(SCHEMA_SQL).await.unwrap();
        pool.execute(crate::data::schema::ANONYMOUS_LIVE_SEGMENTS_SQL)
            .await
            .unwrap();
        pool
    }

    #[tokio::test]
    async fn anonymous_heartbeats_do_not_accumulate_projection_dirty_ranges() {
        let pool = setup().await;
        observe(&pool, 0, false).await.unwrap();
        for now in 1..100 {
            observe(&pool, now * 1000, false).await.unwrap();
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM activity_summary_dirty_ranges")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 1);
        seal(&pool, 100_000).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM activity_summary_dirty_ranges")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 2);
    }

    #[tokio::test]
    async fn settings_stop_anonymous_activity_without_erasing_or_disabling_other_app_time() {
        use super::super::app_settings::{commit_app_setting_mutations, AppSettingMutation};
        let pool = setup().await;
        observe(&pool, 1000, true).await.unwrap();
        commit_app_setting_mutations(
            &pool,
            &[AppSettingMutation {
                key: "web_activity_enabled".into(),
                value: "false".into(),
            }],
        )
        .await
        .unwrap();
        let active: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM anonymous_activity WHERE end_time IS NULL")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(active, 0);
        observe(&pool, 2000, false).await.unwrap();
        commit_app_setting_mutations(
            &pool,
            &[AppSettingMutation {
                key: "web_activity_enabled".into(),
                value: "false".into(),
            }],
        )
        .await
        .unwrap();
        let active: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM anonymous_activity WHERE end_time IS NULL")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            active, 1,
            "web settings do not stop native anonymous app activity"
        );
        commit_app_setting_mutations(
            &pool,
            &[AppSettingMutation {
                key: "tracking_paused".into(),
                value: "true".into(),
            }],
        )
        .await
        .unwrap();
        let counts: (i64, i64) =
            sqlx::query_as("SELECT COUNT(*), SUM(end_time IS NULL) FROM anonymous_activity")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(counts, (2, 0));
    }

    #[tokio::test]
    async fn anonymous_backup_merge_is_idempotent_and_keeps_current_conflicts() {
        let pool = setup().await;
        observe(&pool, 1_000, true).await.unwrap();
        seal(&pool, 5_000).await.unwrap();
        let mut saved = read_range(&pool, 0, 10_000).await.unwrap();
        saved[0].end_time = Some(9_000);
        for _ in 0..2 {
            let mut tx = pool.begin().await.unwrap();
            merge_for_restore(&mut tx, &saved).await.unwrap();
            tx.commit().await.unwrap();
        }
        let rows = read_range(&pool, 0, 10_000).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].end_time, Some(5_000));
        let mut second = saved[0].clone();
        second.id = uuid::Uuid::new_v4().to_string();
        let mut tx = pool.begin().await.unwrap();
        merge_for_restore(&mut tx, &[second]).await.unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(read_range(&pool, 0, 10_000).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn failed_anonymous_projection_signal_rolls_back_the_named_boundary() {
        let pool = setup().await;
        super::super::sessions::start_session(&pool, "Editor", "editor.exe", "Public", 0, 0)
            .await
            .unwrap();
        pool.execute(
            "CREATE TRIGGER reject_anonymous_dirty BEFORE INSERT ON activity_summary_dirty_ranges
            WHEN NEW.reason='native_insert' BEGIN SELECT RAISE(ABORT, 'fixture'); END",
        )
        .await
        .unwrap();
        assert!(observe(&pool, 1_000, false).await.is_err());
        let end: Option<i64> = sqlx::query_scalar("SELECT end_time FROM sessions LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(end, None);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM anonymous_activity")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn anonymous_sources_share_one_interval_without_retaining_identity() {
        let pool = setup().await;
        for (at, expected) in [
            (1_000, AnonymousObservation::Started),
            (5_000, AnonymousObservation::Renewed),
            (4_000, AnonymousObservation::Stale),
        ] {
            assert_eq!(observe(&pool, at, false).await.unwrap(), expected);
        }
        seal(&pool, 10_000).await.unwrap();
        let records = read_range(&pool, 0, 20_000).await.unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].end_time, Some(10_000));
        assert_eq!(records[0].start_time, 1_000);
    }

    #[tokio::test]
    async fn web_subset_and_idle_boundaries_preserve_total_time() {
        let pool = setup().await;
        observe(&pool, 0, false).await.unwrap();
        observe(&pool, 5_000, true).await.unwrap();
        observe(&pool, 8_000, true).await.unwrap();
        seal(&pool, 10_000).await.unwrap();
        observe(&pool, 20_000, false).await.unwrap();
        observe(&pool, 25_000, false).await.unwrap();
        seal_interrupted(&pool, 30_000).await.unwrap();
        let rows = read_range(&pool, 0, 40_000).await.unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.iter()
                .map(|row| row.end_time.unwrap() - row.start_time)
                .sum::<i64>(),
            15_000
        );
        assert_eq!(
            rows.iter()
                .filter(|row| row.is_web)
                .map(|row| row.end_time.unwrap() - row.start_time)
                .sum::<i64>(),
            5_000
        );
        assert_eq!(rows[2].end_time, Some(25_000));
    }

    #[tokio::test]
    async fn anonymous_observation_sequences_preserve_each_occupied_tick() {
        #[derive(Copy, Clone, Debug)]
        enum Event {
            NoReport,
            Desktop,
            Web,
            RepeatWeb,
            WebThenDesktop,
            Stop,
        }
        use Event::*;
        let events = [NoReport, Desktop, Web, RepeatWeb, WebThenDesktop, Stop];
        let pool = setup().await;
        for first in events {
            for second in events {
                for third in events {
                    let sequence = [first, second, third];
                    pool.execute("DELETE FROM anonymous_activity")
                        .await
                        .unwrap();
                    observe(&pool, 0, false).await.unwrap();
                    let mut expected = [Some(false); 4];
                    for (index, event) in sequence.iter().enumerate() {
                        let tick = index as i64 + 1;
                        expected[index + 1] = match event {
                            NoReport => expected[index],
                            Desktop | WebThenDesktop => {
                                if matches!(event, WebThenDesktop) {
                                    observe(&pool, tick, true).await.unwrap();
                                }
                                observe(&pool, tick, false).await.unwrap();
                                Some(false)
                            }
                            Web | RepeatWeb => {
                                observe(&pool, tick, true).await.unwrap();
                                if matches!(event, RepeatWeb) {
                                    observe(&pool, tick, true).await.unwrap();
                                }
                                Some(true)
                            }
                            Stop => {
                                seal(&pool, tick).await.unwrap();
                                None
                            }
                        };
                    }
                    seal(&pool, 4).await.unwrap();
                    let rows = read_range(&pool, 0, 4).await.unwrap();
                    for (tick, expected_kind) in expected.iter().enumerate() {
                        let tick = tick as i64;
                        let occupying: Vec<_> = rows
                            .iter()
                            .filter(|r| r.start_time <= tick && tick < r.end_time.unwrap())
                            .map(|r| r.is_web)
                            .collect();
                        assert_eq!(
                            occupying,
                            expected_kind.as_slice(),
                            "{sequence:?} at {tick}"
                        );
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn anonymous_range_uses_its_effective_end_index() {
        let pool = setup().await;
        let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "EXPLAIN QUERY PLAN {RANGE_SQL}"
        )))
        .bind(20_000)
        .bind(10_000)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert!(
            plan.iter().any(|row| row
                .3
                .contains("SEARCH anonymous_activity USING INDEX idx_anonymous_activity_range")),
            "{plan:?}"
        );
        assert!(
            !plan
                .iter()
                .any(|row| row.3.contains("SCAN anonymous_activity")),
            "{plan:?}"
        );
    }

    #[tokio::test]
    async fn retroactive_idle_cutoff_never_creates_a_negative_interval() {
        let pool = setup().await;
        observe(&pool, 1_000, false).await.unwrap();
        seal(&pool, 0).await.unwrap();
        assert!(read_range(&pool, 0, 10_000).await.unwrap().is_empty());
    }
}

#[cfg(test)]
#[path = "anonymous_activity/live_tests.rs"]
mod live_tests;

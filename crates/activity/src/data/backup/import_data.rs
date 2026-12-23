use crate::data::import::desktop_csv::{ActivityKind, CsvActivity};
use crate::data::repositories::import_batches::csv_activity;
use sha2::{Digest, Sha256};
use sqlx::{Pool, Row, Sqlite, Transaction};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub(super) struct ExternalImportBackup {
    batches: Vec<ExternalImportBatch>,
}

#[derive(Clone, Debug)]
struct ExternalImportBatch {
    activity: Vec<(String, CsvActivity)>,
    id: String,
    imported_at: i64,
    source_name: String,
    source_kind: String,
    source_fingerprint: String,
    exact_sessions: Vec<ExternalExactSession>,
    time_buckets: Vec<ExternalTimeBucket>,
}

#[derive(Clone, Debug)]
struct ExternalExactSession {
    fingerprint: String,
    app_name: String,
    exe_name: String,
    window_title: String,
    start_time: i64,
    end_time: i64,
    duration: i64,
    source_category: Option<String>,
    source_path: Option<String>,
}

#[derive(Clone, Debug)]
struct ExternalTimeBucket {
    fingerprint: String,
    app_name: String,
    exe_name: String,
    bucket_start_time: i64,
    duration: i64,
    source_category: Option<String>,
    source_path: Option<String>,
}

pub(super) async fn load_external_import_backup_from_pool(
    pool: &Pool<Sqlite>,
) -> Result<ExternalImportBackup, String> {
    let batch_rows = sqlx::query(
        "SELECT id, imported_at, source_name, source_kind, source_fingerprint
         FROM import_batches
         ORDER BY imported_at ASC, id ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("failed to read backup import batches: {error}"))?;

    let mut exact_by_batch = HashMap::<String, Vec<ExternalExactSession>>::new();
    for record in sqlx::query(
        "SELECT batch_id, fingerprint, app_name, exe_name, window_title,
                start_time, end_time, duration, source_category, source_path
         FROM import_exact_sessions
         ORDER BY batch_id ASC, id ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("failed to read backup exact imports: {error}"))?
    {
        exact_by_batch
            .entry(record.get("batch_id"))
            .or_default()
            .push(ExternalExactSession {
                fingerprint: record.get("fingerprint"),
                app_name: record.get("app_name"),
                exe_name: record.get("exe_name"),
                window_title: record.get("window_title"),
                start_time: record.get("start_time"),
                end_time: record.get("end_time"),
                duration: record.get("duration"),
                source_category: record.get("source_category"),
                source_path: record.get("source_path"),
            });
    }
    let mut buckets_by_batch = HashMap::<String, Vec<ExternalTimeBucket>>::new();
    for record in sqlx::query(
        "SELECT batch_id, fingerprint, app_name, exe_name, bucket_start_time,
                duration, source_category, source_path
         FROM import_time_buckets
         ORDER BY batch_id ASC, id ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("failed to read backup hour imports: {error}"))?
    {
        buckets_by_batch
            .entry(record.get("batch_id"))
            .or_default()
            .push(ExternalTimeBucket {
                fingerprint: record.get("fingerprint"),
                app_name: record.get("app_name"),
                exe_name: record.get("exe_name"),
                bucket_start_time: record.get("bucket_start_time"),
                duration: record.get("duration"),
                source_category: record.get("source_category"),
                source_path: record.get("source_path"),
            });
    }

    let mut activity_by_batch = HashMap::<String, Vec<(String, CsvActivity)>>::new();
    for (batch, key, record) in csv_activity::for_backup(pool)
        .await
        .map_err(|e| e.to_string())?
    {
        activity_by_batch
            .entry(batch)
            .or_default()
            .push((key, record));
    }
    let mut batches = Vec::with_capacity(batch_rows.len());
    for row in batch_rows {
        let id: String = row.get("id");
        batches.push(ExternalImportBatch {
            activity: activity_by_batch.remove(&id).unwrap_or_default(),
            exact_sessions: exact_by_batch.remove(&id).unwrap_or_default(),
            time_buckets: buckets_by_batch.remove(&id).unwrap_or_default(),
            id,
            imported_at: row.get("imported_at"),
            source_name: row.get("source_name"),
            source_kind: row.get("source_kind"),
            source_fingerprint: row.get("source_fingerprint"),
        });
    }
    Ok(ExternalImportBackup { batches })
}

impl ExternalImportBackup {
    pub(super) fn owned_anonymous_ids(&self) -> HashSet<String> {
        self.batches
            .iter()
            .flat_map(|b| &b.activity)
            .filter(|(_, row)| matches!(row.kind, ActivityKind::Anonymous { .. }))
            .map(|(key, _)| format!("csv-{key}"))
            .collect()
    }
}

pub(super) async fn merge_external_import_backup_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    backup: &ExternalImportBackup,
) -> Result<(), String> {
    let mut known_exact_fingerprints = sqlx::query("SELECT fingerprint FROM import_exact_sessions")
        .fetch_all(&mut **tx)
        .await
        .map_err(|error| format!("failed to read current external exact identities: {error}"))?
        .into_iter()
        .map(|row| row.get::<String, _>("fingerprint"))
        .collect::<HashSet<_>>();
    let mut known_bucket_fingerprints = sqlx::query("SELECT fingerprint FROM import_time_buckets")
        .fetch_all(&mut **tx)
        .await
        .map_err(|error| format!("failed to read current external hour identities: {error}"))?
        .into_iter()
        .map(|row| row.get::<String, _>("fingerprint"))
        .collect::<HashSet<_>>();
    let mut known_batch_ids = sqlx::query("SELECT id FROM import_batches")
        .fetch_all(&mut **tx)
        .await
        .map_err(|error| format!("failed to read current import batch ids: {error}"))?
        .into_iter()
        .map(|row| row.get::<String, _>("id"))
        .collect::<HashSet<_>>();

    for batch in &backup.batches {
        let mut new_exact_sessions = Vec::new();
        for record in &batch.exact_sessions {
            if known_exact_fingerprints.contains(&record.fingerprint) {
                continue;
            }
            // Archives do not preserve the CSV timestamp precision. Only an exact
            // stored boundary is safe here, never the legacy one-second tolerance.
            if batch.source_kind == "patina-export"
                && csv_activity::native_exact_exists(
                    tx,
                    record.start_time,
                    record.duration,
                    &record.exe_name,
                    &record.window_title,
                    false,
                )
                .await
                .map_err(|error| error.to_string())?
            {
                continue;
            }
            known_exact_fingerprints.insert(record.fingerprint.clone());
            new_exact_sessions.push(record);
        }
        let new_time_buckets = batch
            .time_buckets
            .iter()
            .filter(|record| known_bucket_fingerprints.insert(record.fingerprint.clone()))
            .collect::<Vec<_>>();
        let mut new_activity = Vec::new();
        for (fingerprint, record) in &batch.activity {
            let already_owned: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM import_csv_activity WHERE fingerprint=?)",
            )
            .bind(fingerprint)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| e.to_string())?;
            if !already_owned
                && !csv_activity::exists(tx, record, batch.source_kind == "patina-export")
                    .await
                    .map_err(|e| e.to_string())?
            {
                new_activity.push((fingerprint, record));
            }
        }
        if new_exact_sessions.is_empty() && new_time_buckets.is_empty() && new_activity.is_empty() {
            continue;
        }

        let target_batch_id = available_batch_id(batch, &known_batch_ids);
        known_batch_ids.insert(target_batch_id.clone());
        sqlx::query(
            "INSERT INTO import_batches (
                id, imported_at, source_name, source_kind, source_fingerprint,
                exact_session_count, hour_bucket_count
             ) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&target_batch_id)
        .bind(batch.imported_at)
        .bind(&batch.source_name)
        .bind(&batch.source_kind)
        .bind(&batch.source_fingerprint)
        .bind(new_exact_sessions.len() as i64)
        .bind(new_time_buckets.len() as i64)
        .execute(&mut **tx)
        .await
        .map_err(|error| format!("failed to restore external import batch: {error}"))?;

        for (fingerprint, record) in new_activity {
            csv_activity::insert(
                tx,
                &target_batch_id,
                record,
                fingerprint,
                csv_activity::FaviconPolicy::KeepDestination,
            )
            .await
            .map_err(|e| e.to_string())?;
        }
        for record in new_exact_sessions {
            sqlx::query(
                "INSERT INTO import_exact_sessions (
                    batch_id, fingerprint, app_name, exe_name, window_title,
                    start_time, end_time, duration, source_category, source_path
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&target_batch_id)
            .bind(&record.fingerprint)
            .bind(&record.app_name)
            .bind(&record.exe_name)
            .bind(&record.window_title)
            .bind(record.start_time)
            .bind(record.end_time)
            .bind(record.duration)
            .bind(&record.source_category)
            .bind(&record.source_path)
            .execute(&mut **tx)
            .await
            .map_err(|error| format!("failed to restore external exact session: {error}"))?;
        }
        for record in new_time_buckets {
            sqlx::query(
                "INSERT INTO import_time_buckets (
                    batch_id, fingerprint, app_name, exe_name, bucket_start_time,
                    duration, source_category, source_path
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&target_batch_id)
            .bind(&record.fingerprint)
            .bind(&record.app_name)
            .bind(&record.exe_name)
            .bind(record.bucket_start_time)
            .bind(record.duration)
            .bind(&record.source_category)
            .bind(&record.source_path)
            .execute(&mut **tx)
            .await
            .map_err(|error| format!("failed to restore external hour bucket: {error}"))?;
        }
    }
    Ok(())
}

fn available_batch_id(batch: &ExternalImportBatch, known: &HashSet<String>) -> String {
    if !known.contains(&batch.id) {
        return batch.id.clone();
    }
    for attempt in 0_u64.. {
        let mut digest = Sha256::new();
        digest.update(b"patina-external-restore-batch");
        digest.update(batch.id.as_bytes());
        digest.update(batch.source_fingerprint.as_bytes());
        digest.update(attempt.to_le_bytes());
        let candidate = format!("restore-{:x}", digest.finalize());
        if !known.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!("unbounded restore batch id search exhausted")
}

#[cfg(test)]
mod tests {
    use super::{load_external_import_backup_from_pool, merge_external_import_backup_in_tx};
    use crate::data::backup::merge::merge_backup_records_in_tx;
    use crate::data::schema::{
        ACTIVITY_REMINDER_RULES_SCHEMA_SQL, CURRENT_BASELINE_SCHEMA_SQL,
        IMPORT_DATA_ISOLATION_SCHEMA_SQL, IMPORT_DATA_SCHEMA_SQL,
        SOFTWARE_REMINDER_RULES_SCHEMA_SQL, TOOLS_TABLES_SCHEMA_SQL, WEB_ACTIVITY_SCHEMA_SQL,
        WEB_FAVICON_CACHE_SCHEMA_SQL,
    };
    use crate::domain::backup::BackupRecords;
    use sqlx::{Executor, Pool, Row, Sqlite};

    async fn setup_pool() -> Pool<Sqlite> {
        let pool = crate::data::test_pool(&[
            CURRENT_BASELINE_SCHEMA_SQL,
            TOOLS_TABLES_SCHEMA_SQL,
            SOFTWARE_REMINDER_RULES_SCHEMA_SQL,
            ACTIVITY_REMINDER_RULES_SCHEMA_SQL,
            crate::data::schema::ACTIVITY_REMINDER_EXTENSION_SQL,
            crate::data::schema::ACTIVITY_REMINDER_ENABLED_SQL,
            crate::data::schema::REMINDER_RECURRENCE_SQL,
            crate::data::schema::REMINDER_IDENTITY_SQL,
            crate::data::schema::ACTIVITY_REMINDER_UNIQUE_TARGET_SQL,
            WEB_ACTIVITY_SCHEMA_SQL,
            WEB_FAVICON_CACHE_SCHEMA_SQL,
            IMPORT_DATA_SCHEMA_SQL,
            IMPORT_DATA_ISOLATION_SCHEMA_SQL,
            crate::data::schema::ACTIVITY_READ_MODELS_SCHEMA_SQL,
            crate::data::schema::ANONYMOUS_ACTIVITY_SCHEMA_SQL,
            crate::data::schema::CSV_ACTIVITY_SQL,
        ])
        .await;
        for schema in [
            crate::data::schema::SCHEDULED_BACKUP_SCHEMA_SQL,
            crate::data::schema::SCHEDULED_BACKUP_TARGETS_SCHEMA_SQL,
            crate::data::schema::SCHEDULED_EXPORT_SCHEMA_SQL,
        ] {
            pool.execute(schema).await.unwrap();
        }
        pool
    }

    async fn insert_batch(
        pool: &Pool<Sqlite>,
        id: &str,
        fingerprint_suffix: &str,
        exact_fingerprint: &str,
        bucket_fingerprint: &str,
    ) {
        sqlx::query(
            "INSERT INTO import_batches (
                id, imported_at, source_name, source_kind, source_fingerprint,
                exact_session_count, hour_bucket_count
             ) VALUES (?, 100, 'external.csv', 'patina-csv', ?, 1, 1)",
        )
        .bind(id)
        .bind(format!("source-{fingerprint_suffix}"))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO import_exact_sessions (
                batch_id, fingerprint, app_name, exe_name, window_title,
                start_time, end_time, duration, source_category
             ) VALUES (?, ?, 'External', 'external.exe', 'Window', 1000, 2000, 1000, 'Work')",
        )
        .bind(id)
        .bind(exact_fingerprint)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO import_time_buckets (
                batch_id, fingerprint, app_name, exe_name,
                bucket_start_time, duration, source_category
             ) VALUES (?, ?, 'External', 'external.exe', 0, 1000, 'Work')",
        )
        .bind(id)
        .bind(bucket_fingerprint)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn native_source(exe_name: &str) -> Pool<Sqlite> {
        let source = setup_pool().await;
        sqlx::query("INSERT INTO sessions(id, app_name, exe_name, window_title, start_time, end_time,
            duration, continuity_group_start_time) VALUES(100, 'Backup Native', ?, 'Backup Window', 3000, 4000, 1000, 3000)")
            .bind(exe_name).execute(&source).await.unwrap();
        source
    }

    #[tokio::test]
    async fn native_dedup_only_matches_exact_patina_exports() {
        let source = setup_pool().await;
        insert_batch(&source, "batch", "one", "exact", "bucket").await;
        let mut backup = load_external_import_backup_from_pool(&source)
            .await
            .unwrap();
        for (kind, start, title, sample, count) in [
            ("patina-export", 1000, "Window", None, 0_i64),
            ("patina-export", 1001, "Window", None, 1),
            ("patina-export", 1000, "Other", None, 1),
            ("patina-csv", 1000, "Window", None, 1),
            ("patina-export", 1000, "Window", Some(2000), 0),
            ("patina-export", 1000, "Window", Some(2001), 1),
            ("patina-csv", 1000, "Window", Some(2000), 1),
        ] {
            backup.batches[0].source_kind = kind.into();
            backup.batches[0].time_buckets.clear();
            let target = setup_pool().await;
            sqlx::query("INSERT INTO sessions(app_name, exe_name, window_title, start_time, end_time, duration)
                         VALUES('External','External.exe',?,?,?,?)")
                .bind(title).bind(start).bind(sample.is_none().then_some(start + 1000))
                .bind(sample.is_none().then_some(1000)).execute(&target).await.unwrap();
            if let Some(ms) = sample {
                sqlx::query("INSERT INTO settings(key,value) VALUES('__tracker_last_successful_sample_ms',?)")
                    .bind(ms.to_string()).execute(&target).await.unwrap();
            }
            let mut tx = target.begin().await.unwrap();
            merge_external_import_backup_in_tx(&mut tx, &backup)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let found: (i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*) FROM sessions), (SELECT count(*) FROM import_batches),
                        (SELECT count(*) FROM import_exact_sessions)",
            )
            .fetch_one(&target)
            .await
            .unwrap();
            assert_eq!(found, (1, count, count), "{kind} {start} {title}");
        }
    }

    #[tokio::test]
    async fn merge_keeps_native_sessions_and_is_idempotent() {
        let source = setup_pool().await;
        insert_batch(&source, "source-batch", "one", "exact-one", "bucket-one").await;
        let target = setup_pool().await;
        sqlx::query(
            "INSERT INTO sessions (
                app_name, exe_name, window_title, start_time, end_time, duration,
                continuity_group_start_time
             ) VALUES ('Native', 'native.exe', 'Native', 10, 20, 10, 10)",
        )
        .execute(&target)
        .await
        .unwrap();

        let backup = load_external_import_backup_from_pool(&source)
            .await
            .unwrap();
        for _ in 0..2 {
            let mut tx = target.begin().await.unwrap();
            merge_external_import_backup_in_tx(&mut tx, &backup)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        let native_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
            .fetch_one(&target)
            .await
            .unwrap();
        let external_counts: (i64, i64, i64) = sqlx::query(
            "SELECT
                (SELECT COUNT(*) FROM import_batches) AS batches,
                (SELECT COUNT(*) FROM import_exact_sessions) AS exacts,
                (SELECT COUNT(*) FROM import_time_buckets) AS buckets",
        )
        .fetch_one(&target)
        .await
        .map(|row| (row.get("batches"), row.get("exacts"), row.get("buckets")))
        .unwrap();
        assert_eq!(native_count, 1);
        assert_eq!(external_counts, (1, 1, 1));
    }

    #[tokio::test]
    async fn merge_remaps_a_conflicting_batch_id_without_overwriting() {
        let source = setup_pool().await;
        insert_batch(
            &source,
            "shared-id",
            "source",
            "exact-source",
            "bucket-source",
        )
        .await;
        let target = setup_pool().await;
        insert_batch(
            &target,
            "shared-id",
            "target",
            "exact-target",
            "bucket-target",
        )
        .await;

        let backup = load_external_import_backup_from_pool(&source)
            .await
            .unwrap();
        let mut tx = target.begin().await.unwrap();
        merge_external_import_backup_in_tx(&mut tx, &backup)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let batch_ids: Vec<String> =
            sqlx::query_scalar("SELECT id FROM import_batches ORDER BY id")
                .fetch_all(&target)
                .await
                .unwrap();
        assert_eq!(batch_ids.len(), 2);
        assert!(batch_ids.iter().any(|id| id == "shared-id"));
        assert!(batch_ids.iter().any(|id| id.starts_with("restore-")));
    }

    #[tokio::test]
    async fn merge_keeps_equal_fingerprints_when_record_types_differ() {
        let source = setup_pool().await;
        insert_batch(&source, "source", "source", "shared", "shared").await;
        let target = setup_pool().await;

        let backup = load_external_import_backup_from_pool(&source)
            .await
            .unwrap();
        let mut tx = target.begin().await.unwrap();
        merge_external_import_backup_in_tx(&mut tx, &backup)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let external_counts: (i64, i64) = sqlx::query(
            "SELECT
                (SELECT COUNT(*) FROM import_exact_sessions) AS exacts,
                (SELECT COUNT(*) FROM import_time_buckets) AS buckets",
        )
        .fetch_one(&target)
        .await
        .map(|row| (row.get("exacts"), row.get("buckets")))
        .unwrap();
        assert_eq!(external_counts, (1, 1));
    }

    #[tokio::test]
    async fn native_merge_preserves_current_external_data() {
        let pool = setup_pool().await;
        insert_batch(
            &pool,
            "current",
            "current",
            "exact-current",
            "bucket-current",
        )
        .await;

        let mut tx = pool.begin().await.unwrap();
        merge_backup_records_in_tx(
            &mut tx,
            &native_source("backup.exe").await,
            &BackupRecords::default(),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let native_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
        let external_counts: (i64, i64, i64) = sqlx::query(
            "SELECT
                (SELECT COUNT(*) FROM import_batches) AS batches,
                (SELECT COUNT(*) FROM import_exact_sessions) AS exacts,
                (SELECT COUNT(*) FROM import_time_buckets) AS buckets",
        )
        .fetch_one(&pool)
        .await
        .map(|row| (row.get("batches"), row.get("exacts"), row.get("buckets")))
        .unwrap();
        assert_eq!(native_count, 1);
        assert_eq!(external_counts, (1, 1, 1));
    }

    #[tokio::test]
    async fn combined_restore_rolls_back_native_when_external_merge_fails() {
        let source = setup_pool().await;
        insert_batch(&source, "source", "source", "exact-source", "bucket-source").await;
        let mut backup = load_external_import_backup_from_pool(&source)
            .await
            .unwrap();
        backup.batches[0].time_buckets[0].duration = 0;

        let target = setup_pool().await;
        let mut tx = target.begin().await.unwrap();
        merge_backup_records_in_tx(
            &mut tx,
            &native_source("rolled-back.exe").await,
            &BackupRecords::default(),
        )
        .await
        .unwrap();
        let error = merge_external_import_backup_in_tx(&mut tx, &backup)
            .await
            .unwrap_err();
        assert!(error.contains("failed to restore external hour bucket"));
        tx.rollback().await.unwrap();

        let native_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
            .fetch_one(&target)
            .await
            .unwrap();
        let external_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM import_batches")
            .fetch_one(&target)
            .await
            .unwrap();
        assert_eq!(native_count, 0);
        assert_eq!(external_count, 0);
    }
}

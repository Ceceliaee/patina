mod categories;
pub(crate) mod csv_activity;
use crate::data::import::desktop_csv::CsvActivity;
use crate::data::import::model::{record_fingerprint, ParsedCanonicalCsv};
use crate::data::import::model::{
    CanonicalImportRecord, ImportBatchDto, ImportCommitReportDto, ImportDeleteReportDto,
    ImportRecordType,
};
use crate::data::repositories::classification_settings::{
    apply_classification_setting_mutations_in_tx, ClassificationSettingMutation,
};
use sha2::{Digest, Sha256};
use sqlx::{Pool, Row, Sqlite, Transaction};
use std::collections::HashSet;

pub async fn list(pool: &Pool<Sqlite>) -> Result<Vec<ImportBatchDto>, String> {
    let rows = sqlx::query(
        "SELECT b.id, b.imported_at, b.source_name, b.source_kind,
                (SELECT COUNT(*) FROM import_exact_sessions e WHERE e.batch_id = b.id)
                    AS exact_session_count,
                (SELECT COUNT(*) FROM import_time_buckets h WHERE h.batch_id = b.id)
                    AS hour_bucket_count,
                (SELECT COUNT(*) FROM import_csv_activity c WHERE c.batch_id = b.id) AS activity_count
         FROM import_batches b
         ORDER BY b.rowid ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("failed to list import batches: {error}"))?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let exact_sessions = row.get::<i64, _>("exact_session_count");
            let hour_buckets = row.get::<i64, _>("hour_bucket_count");
            ImportBatchDto {
                id: row.get("id"),
                imported_at: row.get("imported_at"),
                source_name: row.get("source_name"),
                source_kind: row.get("source_kind"),
                exact_sessions,
                hour_buckets,
                total_records: exact_sessions + hour_buckets + row.get::<i64, _>("activity_count"),
            }
        })
        .collect())
}

pub async fn delete(pool: &Pool<Sqlite>, batch_id: &str) -> Result<ImportDeleteReportDto, String> {
    if batch_id.trim().is_empty() {
        return Err("import batch id cannot be empty".to_string());
    }
    let _guard = super::icon_cache::acquire_icon_cache_maintenance(pool).await;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("failed to begin import batch deletion: {error}"))?;
    let row = sqlx::query(
        "SELECT
            (SELECT COUNT(*) FROM import_exact_sessions WHERE batch_id = b.id)
                AS exact_session_count,
            (SELECT COUNT(*) FROM import_time_buckets WHERE batch_id = b.id)
                AS hour_bucket_count,
            (SELECT COUNT(*) FROM import_csv_activity WHERE batch_id = b.id) AS activity_count
         FROM import_batches b
         WHERE b.id = ?",
    )
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| format!("failed to inspect import batch: {error}"))?
    .ok_or_else(|| "import batch no longer exists".to_string())?;
    let deleted_exact_sessions = row.get::<i64, _>("exact_session_count");
    let deleted_hour_buckets = row.get::<i64, _>("hour_bucket_count");
    let named = super::icon_retention::named_reminder_apps(&mut tx)
        .await
        .map_err(|e| e.to_string())?;
    let affected_executables: Vec<String> = sqlx::query_scalar(
        "SELECT exe_name FROM import_exact_sessions WHERE batch_id = ?
         UNION
         SELECT exe_name FROM import_time_buckets WHERE batch_id = ?",
    )
    .bind(batch_id)
    .bind(batch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| format!("failed to inspect imported applications: {error}"))?;

    let domains: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT w.normalized_domain FROM import_csv_activity c
        JOIN web_activity_segments w ON w.id=c.web_id WHERE c.batch_id=?",
    )
    .bind(batch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| format!("failed to inspect imported websites: {error}"))?;
    let deleted = sqlx::query("DELETE FROM import_batches WHERE id = ?")
        .bind(batch_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("failed to delete import batch: {error}"))?;
    if deleted.rows_affected() != 1 {
        return Err("import batch changed during deletion".to_string());
    }

    super::icon_retention::prune_apps(&mut tx, &affected_executables, &named)
        .await
        .map_err(|e| format!("clean imported app icons: {e}"))?;
    super::icon_retention::prune_domains(&mut tx, &domains)
        .await
        .map_err(|e| format!("clean imported website icons: {e}"))?;
    tx.commit()
        .await
        .map_err(|error| format!("failed to commit import batch deletion: {error}"))?;

    Ok(ImportDeleteReportDto {
        deleted_activity_records: row.get("activity_count"),
        deleted_exact_sessions,
        deleted_hour_buckets,
    })
}

#[cfg(test)]
pub async fn commit_records(
    pool: &Pool<Sqlite>,
    source_name: &str,
    source_kind: &str,
    source_fingerprint: &str,
    records: &[CanonicalImportRecord],
    error_records: usize,
    classification_mutations: &[ClassificationSettingMutation],
) -> Result<ImportCommitReportDto, String> {
    let parsed = ParsedCanonicalCsv {
        records: records.to_vec(),
        ..Default::default()
    };
    commit(
        pool,
        source_name,
        source_kind,
        source_fingerprint,
        &parsed,
        error_records,
        Some(classification_mutations),
    )
    .await
}

pub async fn commit(
    pool: &Pool<Sqlite>,
    source_name: &str,
    source_kind: &str,
    source_fingerprint: &str,
    parsed: &ParsedCanonicalCsv,
    error_records: usize,
    classification_mutations: Option<&[ClassificationSettingMutation]>,
) -> Result<ImportCommitReportDto, String> {
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|error| format!("failed to begin canonical import: {error}"))?;
    let (new_records, activity) = unique_records(&mut tx, parsed).await?;
    let imported_records = new_records.len() + activity.len();
    let duplicate_records = parsed.records.len() + parsed.activity.len() - imported_records;
    if imported_records == 0 {
        tx.rollback()
            .await
            .map_err(|error| format!("failed to close empty import transaction: {error}"))?;
        return Ok(ImportCommitReportDto {
            batch_id: None,
            imported_records: 0,
            duplicate_records,
            error_records,
            exact_sessions: 0,
            hour_buckets: 0,
        });
    }

    let planned;
    let classification_mutations = if let Some(explicit) = classification_mutations {
        explicit
    } else {
        let candidates =
            crate::data::import::preview::collect_category_candidates(new_records.iter().copied());
        planned = categories::import_categories(&mut tx, candidates, &activity).await?;
        &planned
    };
    let imported_at = now_ms();
    let batch_id = build_batch_id(source_fingerprint, imported_at);
    let exact_sessions = new_records
        .iter()
        .filter(|record| record.record_type == ImportRecordType::ExactSession)
        .count();
    let hour_buckets = new_records.len() - exact_sessions;
    sqlx::query(
        "INSERT INTO import_batches (
            id, imported_at, source_name, source_kind, source_fingerprint,
            exact_session_count, hour_bucket_count
         ) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&batch_id)
    .bind(imported_at)
    .bind(source_name)
    .bind(source_kind)
    .bind(source_fingerprint)
    .bind(exact_sessions as i64)
    .bind(hour_buckets as i64)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("failed to create import batch: {error}"))?;

    for record in new_records {
        match record.record_type {
            ImportRecordType::ExactSession => {
                insert_exact_record(&mut tx, &batch_id, record).await?
            }
            ImportRecordType::HourBucket => insert_hour_bucket(&mut tx, &batch_id, record).await?,
        }
    }
    for (record, fingerprint) in activity {
        csv_activity::insert(
            &mut tx,
            &batch_id,
            record,
            &fingerprint,
            csv_activity::FaviconPolicy::LatestObservation,
        )
        .await
        .map_err(|e| e.to_string())?;
    }

    apply_classification_setting_mutations_in_tx(&mut tx, classification_mutations)
        .await
        .map_err(|error| format!("failed to apply imported classifications: {error}"))?;

    tx.commit()
        .await
        .map_err(|error| format!("failed to commit canonical import: {error}"))?;
    Ok(ImportCommitReportDto {
        batch_id: Some(batch_id),
        imported_records,
        duplicate_records,
        error_records,
        exact_sessions,
        hour_buckets,
    })
}

pub(crate) async fn unique_records<'a>(
    db: &mut sqlx::SqliteConnection,
    parsed: &'a ParsedCanonicalCsv,
) -> Result<
    (
        Vec<&'a CanonicalImportRecord>,
        Vec<(&'a CsvActivity, String)>,
    ),
    String,
> {
    let mut known: HashSet<String> = sqlx::query_scalar(
        "SELECT fingerprint FROM import_exact_sessions
         UNION ALL
         SELECT fingerprint FROM import_time_buckets UNION ALL SELECT fingerprint FROM import_csv_activity",
    )
    .fetch_all(&mut *db)
    .await
    .map_err(|error| format!("failed to load imported record identities: {error}"))?.into_iter().collect();
    let mut apps = Vec::new();
    for record in &parsed.records {
        if known.insert(record_fingerprint(record))
            && !(parsed.desktop_export
                && csv_activity::native_session_exists(
                    db,
                    record,
                    parsed.legacy_app_lines.contains(&record.source_line),
                )
                .await
                .map_err(|e| e.to_string())?)
        {
            apps.push(record);
        }
    }
    let mut activity = Vec::new();
    for record in &parsed.activity {
        let fingerprint = record.fingerprint();
        if known.insert(fingerprint.clone())
            && !csv_activity::exists(db, record, parsed.desktop_export)
                .await
                .map_err(|e| e.to_string())?
        {
            activity.push((record, fingerprint));
        }
    }
    Ok((apps, activity))
}

async fn insert_exact_record(
    tx: &mut Transaction<'_, Sqlite>,
    batch_id: &str,
    record: &CanonicalImportRecord,
) -> Result<(), String> {
    let end_time = record
        .end_time_ms
        .ok_or_else(|| "exact import record is missing end_time".to_string())?;
    let app_name = record.app_name.as_deref().unwrap_or(&record.exe_name);
    sqlx::query(
        "INSERT INTO import_exact_sessions (
            batch_id, fingerprint, app_name, exe_name, window_title,
            start_time, end_time, duration, source_category
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(batch_id)
    .bind(record_fingerprint(record))
    .bind(app_name)
    .bind(&record.exe_name)
    .bind(record.title.as_deref().unwrap_or(""))
    .bind(record.start_time_ms)
    .bind(end_time)
    .bind(record.duration_ms)
    .bind(&record.category)
    .execute(&mut **tx)
    .await
    .map_err(|error| format!("failed to insert exact imported session: {error}"))?;
    Ok(())
}

async fn insert_hour_bucket(
    tx: &mut Transaction<'_, Sqlite>,
    batch_id: &str,
    record: &CanonicalImportRecord,
) -> Result<(), String> {
    let app_name = record.app_name.as_deref().unwrap_or(&record.exe_name);
    sqlx::query(
        "INSERT INTO import_time_buckets (
            batch_id, fingerprint, app_name, exe_name, bucket_start_time,
            duration, source_category
         ) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(batch_id)
    .bind(record_fingerprint(record))
    .bind(app_name)
    .bind(&record.exe_name)
    .bind(record.start_time_ms)
    .bind(record.duration_ms)
    .bind(&record.category)
    .execute(&mut **tx)
    .await
    .map_err(|error| format!("failed to insert imported hour bucket: {error}"))?;
    Ok(())
}

fn build_batch_id(source_fingerprint: &str, imported_at: i64) -> String {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default();
    let mut digest = Sha256::new();
    digest.update(source_fingerprint.as_bytes());
    digest.update(imported_at.to_le_bytes());
    digest.update(nonce.to_le_bytes());
    format!("import-{:x}", digest.finalize())
}

fn now_ms() -> i64 {
    crate::platform::clock::unix_timestamp_millis_i64()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::schema::{
        CURRENT_BASELINE_SCHEMA_SQL, IMPORT_DATA_ISOLATION_SCHEMA_SQL, IMPORT_DATA_SCHEMA_SQL,
    };
    use sqlx::Executor;

    async fn setup_pool() -> Pool<Sqlite> {
        crate::data::test_pool(&[
            CURRENT_BASELINE_SCHEMA_SQL,
            crate::data::schema::WEB_ACTIVITY_SCHEMA_SQL,
            crate::data::schema::WEB_FAVICON_CACHE_SCHEMA_SQL,
            crate::data::schema::ACTIVITY_REMINDER_RULES_SCHEMA_SQL,
            IMPORT_DATA_SCHEMA_SQL,
            IMPORT_DATA_ISOLATION_SCHEMA_SQL,
            crate::data::schema::ACTIVITY_READ_MODELS_SCHEMA_SQL,
            crate::data::schema::ANONYMOUS_ACTIVITY_SCHEMA_SQL,
            crate::data::schema::CSV_ACTIVITY_SQL,
        ])
        .await
    }

    fn record(record_type: ImportRecordType, start: i64) -> CanonicalImportRecord {
        CanonicalImportRecord {
            source_line: 2,
            record_type,
            start_time_ms: start,
            end_time_ms: (record_type == ImportRecordType::ExactSession).then_some(start + 1_000),
            duration_ms: 1_000,
            exe_name: "code.exe".to_string(),
            app_name: Some("Code".to_string()),
            title: (record_type == ImportRecordType::ExactSession).then(|| "Editor".to_string()),
            category: Some("Development".to_string()),
        }
    }

    #[tokio::test]
    async fn commit_is_idempotent_and_delete_only_removes_selected_batch() {
        let pool = setup_pool().await;
        let mut exact_record = record(ImportRecordType::ExactSession, 1_000);
        exact_record.title = None;
        let first_records = vec![
            exact_record.clone(),
            exact_record,
            record(ImportRecordType::HourBucket, 2_000),
        ];
        let first = commit_records(
            &pool,
            "one.csv",
            "patina-csv",
            "one",
            &first_records,
            0,
            &[],
        )
        .await
        .unwrap();
        assert_eq!(first.imported_records, 2);
        assert_eq!(first.duplicate_records, 1);
        let native_session_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(native_session_count, 0);
        let imported_title: String = sqlx::query_scalar(
            "SELECT window_title FROM import_exact_sessions WHERE exe_name = 'code.exe'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(imported_title.is_empty());
        let imported_source_path_count: i64 = sqlx::query_scalar(
            "SELECT
                (SELECT COUNT(*) FROM import_exact_sessions WHERE source_path IS NOT NULL) +
                (SELECT COUNT(*) FROM import_time_buckets WHERE source_path IS NOT NULL)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(imported_source_path_count, 0);
        let duplicate = commit_records(
            &pool,
            "one.csv",
            "patina-csv",
            "one",
            &first_records,
            0,
            &[],
        )
        .await
        .unwrap();
        assert_eq!(duplicate.imported_records, 0);
        assert_eq!(duplicate.duplicate_records, 3);
        assert_eq!(list(&pool).await.unwrap().len(), 1);

        sqlx::query(
            "INSERT INTO sessions (
                app_name, exe_name, window_title, start_time, end_time, duration,
                continuity_group_start_time
             ) VALUES ('Native', 'code.exe', 'Native editor', 1000, 2000, 1000, 1000)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let report = delete(&pool, first.batch_id.as_deref().unwrap())
            .await
            .unwrap();
        assert_eq!(report.deleted_exact_sessions, 1);
        assert_eq!(report.deleted_hour_buckets, 1);
        let native: (String, String, String, i64, i64, i64) = sqlx::query_as(
            "SELECT app_name, exe_name, window_title, start_time, end_time, duration
             FROM sessions",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            native,
            (
                "Native".to_string(),
                "code.exe".to_string(),
                "Native editor".to_string(),
                1_000,
                2_000,
                1_000,
            )
        );
        let exact_import_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM import_exact_sessions")
                .fetch_one(&pool)
                .await
                .unwrap();
        let bucket_import_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM import_time_buckets")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((exact_import_count, bucket_import_count), (0, 0));
        assert!(list(&pool).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn failed_delete_rolls_back_without_touching_native_data() {
        let pool = setup_pool().await;
        let error = delete(&pool, "missing").await.unwrap_err();
        assert!(error.contains("no longer exists"));
        assert!(list(&pool).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn deleting_one_import_batch_preserves_other_external_batches() {
        let pool = setup_pool().await;
        let override_key = "__app_override::code.exe";
        let first = commit_records(
            &pool,
            "one.csv",
            "patina-csv",
            "source-one",
            &[record(ImportRecordType::ExactSession, 1_000)],
            0,
            &[ClassificationSettingMutation {
                key: override_key.to_string(),
                value: Some(r#"{"category":"development","enabled":true}"#.to_string()),
            }],
        )
        .await
        .unwrap();
        let second = commit_records(
            &pool,
            "two.csv",
            "patina-csv",
            "source-two",
            &[record(ImportRecordType::ExactSession, 3_000)],
            0,
            &[],
        )
        .await
        .unwrap();

        delete(&pool, first.batch_id.as_deref().unwrap())
            .await
            .unwrap();

        let batches = list(&pool).await.unwrap();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].id, second.batch_id.unwrap());
        let remaining_starts: Vec<i64> =
            sqlx::query_scalar("SELECT start_time FROM import_exact_sessions ORDER BY start_time")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(remaining_starts, vec![3_000]);
        let native_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(native_count, 0);
        let override_value: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
                .bind(override_key)
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert!(override_value.is_some());
    }

    #[tokio::test]
    async fn import_only_icon_is_removed_with_the_last_batch() {
        let pool = setup_pool().await;
        let first = commit_records(
            &pool,
            "one.csv",
            "patina-csv",
            "one",
            &[record(ImportRecordType::ExactSession, 1000)],
            0,
            &[],
        )
        .await
        .unwrap();
        let last = commit_records(
            &pool,
            "two.csv",
            "patina-csv",
            "two",
            &[record(ImportRecordType::HourBucket, 3000)],
            0,
            &[],
        )
        .await
        .unwrap();
        pool.execute("INSERT INTO icon_cache(exe_name,icon_base64,last_updated) VALUES ('code.exe','icon',0)").await.unwrap();
        for (batch, expected) in [(first, 1_i64), (last, 0)] {
            delete(&pool, batch.batch_id.as_deref().unwrap())
                .await
                .unwrap();
            let count: i64 = sqlx::query_scalar("SELECT count(*) FROM icon_cache")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(count, expected);
        }
    }

    #[tokio::test]
    async fn deleting_the_last_external_records_keeps_configured_app_icons() {
        let pool = setup_pool().await;
        let override_key = "__app_override::code.exe";
        let category_key = "__custom_category::custom:category_focus";
        let report = commit_records(
            &pool,
            "one.csv",
            "patina-csv",
            "import-only-source",
            &[record(ImportRecordType::ExactSession, 1_000)],
            0,
            &[
                ClassificationSettingMutation {
                    key: override_key.to_string(),
                    value: Some(
                        r#"{"category":"custom:category_focus","enabled":true}"#.to_string(),
                    ),
                },
                ClassificationSettingMutation {
                    key: category_key.to_string(),
                    value: Some("1".to_string()),
                },
            ],
        )
        .await
        .unwrap();

        pool.execute("INSERT INTO icon_cache(exe_name,icon_base64,last_updated) VALUES (\'code.exe\',\'icon\',0)").await.unwrap();
        delete(&pool, report.batch_id.as_deref().unwrap())
            .await
            .unwrap();

        let remaining_external_records: i64 = sqlx::query_scalar(
            "SELECT
                (SELECT COUNT(*) FROM import_exact_sessions) +
                (SELECT COUNT(*) FROM import_time_buckets)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let override_value: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
                .bind(override_key)
                .fetch_optional(&pool)
                .await
                .unwrap();
        let category_value: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
                .bind(category_key)
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert_eq!(remaining_external_records, 0);
        assert_eq!(
            override_value.as_deref(),
            Some(r#"{"category":"custom:category_focus","enabled":true}"#)
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM icon_cache WHERE exe_name=\'code.exe\'"
            )
            .fetch_one(&pool)
            .await
            .unwrap(),
            1
        );
        assert_eq!(category_value.as_deref(), Some("1"));
    }

    #[tokio::test]
    async fn deleting_external_records_preserves_the_override_for_a_native_app() {
        let pool = setup_pool().await;
        let override_key = "__app_override::code.exe";
        let report = commit_records(
            &pool,
            "one.csv",
            "patina-csv",
            "mixed-source",
            &[record(ImportRecordType::ExactSession, 1_000)],
            0,
            &[ClassificationSettingMutation {
                key: override_key.to_string(),
                value: Some(r#"{"category":"development","enabled":true}"#.to_string()),
            }],
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sessions (
                app_name, exe_name, window_title, start_time, end_time, duration,
                continuity_group_start_time
             ) VALUES ('Native Code', 'code.exe', '', 3000, 4000, 1000, 3000)",
        )
        .execute(&pool)
        .await
        .unwrap();

        delete(&pool, report.batch_id.as_deref().unwrap())
            .await
            .unwrap();

        let override_value: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
                .bind(override_key)
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert!(override_value.is_some());
    }

    #[tokio::test]
    async fn classification_validation_failure_rolls_back_the_entire_import_transaction() {
        let pool = setup_pool().await;
        let valid_key = "__custom_category::custom:category_focus";
        let result = commit_records(
            &pool,
            "one.csv",
            "patina-csv",
            "atomic-source",
            &[record(ImportRecordType::ExactSession, 1_000)],
            0,
            &[
                ClassificationSettingMutation {
                    key: valid_key.to_string(),
                    value: Some("1".to_string()),
                },
                ClassificationSettingMutation {
                    key: "tracking_paused".to_string(),
                    value: Some("1".to_string()),
                },
            ],
        )
        .await;

        assert!(result.is_err());
        assert!(list(&pool).await.unwrap().is_empty());
        let exact_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM import_exact_sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
        let category_value: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
                .bind(valid_key)
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert_eq!(exact_count, 0);
        assert_eq!(category_value, None);
    }

    #[tokio::test]
    async fn deleting_an_import_batch_preserves_categories_created_during_import() {
        let pool = setup_pool().await;
        let category_key = "__custom_category::custom:category_focus";
        let report = commit_records(
            &pool,
            "one.csv",
            "patina-csv",
            "category-source",
            &[record(ImportRecordType::ExactSession, 1_000)],
            0,
            &[ClassificationSettingMutation {
                key: category_key.to_string(),
                value: Some("1".to_string()),
            }],
        )
        .await
        .unwrap();

        delete(&pool, report.batch_id.as_deref().unwrap())
            .await
            .unwrap();

        let category_value: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
                .bind(category_key)
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert_eq!(category_value.as_deref(), Some("1"));
        assert!(list(&pool).await.unwrap().is_empty());
    }
}

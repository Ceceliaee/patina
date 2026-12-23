use super::common::{
    current_time_ms, load_export_classification, load_sessions, load_web_activity,
    ms_to_datetime_str, ms_to_local_date, ms_to_local_hour, ms_to_local_month, ms_to_local_week,
    ms_to_local_weekday, replace_output_file, resolve_export_fields, unique_temp_path,
    AnonymousExportRow, ExportClassification, ExportTimeFilter, SessionRow, WebRow,
};
use arrow::array::{Float64Array, Int64Array, StringBuilder};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use parquet::arrow::ArrowWriter;
use parquet::file::properties::WriterProperties;
use sqlx::{Pool, Sqlite};
use std::sync::Arc;

// Keep Arrow's i32 UTF-8 offsets local to a batch, including when the same
// cached favicon is projected onto many thousands of web rows.
const BATCH_ROWS: usize = 4096;

pub async fn export_to_parquet(
    pool: &Pool<Sqlite>,
    output_path: &str,
    visible_only: bool,
    selected_fields: Option<&[String]>,
    start_time: Option<i64>,
    end_time: Option<i64>,
) -> Result<u64, String> {
    let fields = resolve_export_fields(selected_fields)?;
    let classification = load_export_classification(pool).await?;
    let schema = Arc::new(parquet_schema(&fields));
    let filter = ExportTimeFilter {
        visible_only,
        start_time,
        end_time,
        effective_now_ms: current_time_ms(),
    };

    let sessions = load_sessions(pool, filter, &classification, &fields).await?;
    let web = load_web_activity(pool, filter, &classification, &fields).await?;
    let anonymous = super::common::load_anonymous_activity(pool, filter).await?;
    let total_rows = (sessions.len() + web.len() + anonymous.len()) as u64;
    let temp_path = unique_temp_path(output_path, "parquet")?;
    {
        let file = std::fs::File::create(&temp_path)
            .map_err(|e| format!("failed to create output file: {e}"))?;
        let props = WriterProperties::builder()
            .set_max_row_group_row_count(Some(BATCH_ROWS))
            .build();
        let mut writer = ArrowWriter::try_new(file, schema.clone(), Some(props))
            .map_err(|e| format!("failed to create parquet writer: {e}"))?;
        let mut write = |s: &[SessionRow], w: &[WebRow], a: &[AnonymousExportRow]| {
            let batch = build_record_batch(&fields, schema.clone(), s, w, a, &classification)?;
            writer
                .write(&batch)
                .map_err(|e| format!("failed to write parquet: {e}"))
        };
        for rows in sessions.chunks(BATCH_ROWS) {
            write(rows, &[], &[])?;
            tokio::task::yield_now().await;
        }
        for rows in web.chunks(BATCH_ROWS) {
            write(&[], rows, &[])?;
            tokio::task::yield_now().await;
        }
        for rows in anonymous.chunks(BATCH_ROWS) {
            write(&[], &[], rows)?;
            tokio::task::yield_now().await;
        }
        writer
            .close()
            .map_err(|e| format!("failed to close parquet writer: {e}"))?;
    }

    replace_output_file(&temp_path, output_path)?;
    Ok(total_rows)
}

fn field_data_type(name: &str) -> DataType {
    match name {
        "duration_ms" | "weekday" | "start_hour" | "session_id" | "web_segment_id" => {
            DataType::Int64
        }
        "duration_minutes" => DataType::Float64,
        "record_type"
        | "category"
        | "start_time"
        | "end_time"
        | "app_name"
        | "exe_name"
        | "window_title"
        | "domain"
        | "normalized_domain"
        | "url"
        | "page_title"
        | "category_id"
        | "local_date"
        | "local_week"
        | "local_month"
        | "source_key"
        | "source_name"
        | "continuity_group_start_time"
        | "browser_client_id"
        | "browser_kind"
        | "browser_exe_name"
        | "favicon_url"
        | "web_source"
        | "created_at"
        | "updated_at"
        | "category_color" => DataType::Utf8,
        _ => unreachable!("export fields are validated before schema creation"),
    }
}

fn field_is_always_not_null(name: &str) -> bool {
    matches!(
        name,
        "record_type"
            | "category"
            | "category_id"
            | "category_color"
            | "start_time"
            | "local_date"
            | "local_week"
            | "local_month"
            | "weekday"
            | "start_hour"
            | "source_key"
            | "source_name"
    )
}

pub(crate) fn resolved_parquet_schema(selected_fields: &[String]) -> Result<Schema, String> {
    let fields = resolve_export_fields(Some(selected_fields))?;
    Ok(parquet_schema(&fields))
}

fn parquet_schema(fields: &[&str]) -> Schema {
    Schema::new(
        fields
            .iter()
            .map(|name| {
                Field::new(
                    *name,
                    field_data_type(name),
                    !field_is_always_not_null(name),
                )
            })
            .collect::<Vec<_>>(),
    )
}

fn check_utf8_offset(current: usize, next: usize) -> Result<(), String> {
    if current.saturating_add(next) > i32::MAX as usize {
        return Err("Parquet text column exceeds the Arrow UTF-8 offset limit".into());
    }
    Ok(())
}

fn build_record_batch(
    fields: &[&str],
    schema: Arc<Schema>,
    sessions: &[SessionRow],
    web: &[WebRow],
    anonymous: &[AnonymousExportRow],
    classification: &ExportClassification,
) -> Result<RecordBatch, String> {
    let mut columns: Vec<Arc<dyn arrow::array::Array>> = Vec::with_capacity(fields.len());

    for &name in fields {
        let array: Arc<dyn arrow::array::Array> = match field_data_type(name) {
            DataType::Utf8 => {
                let values = sessions
                    .iter()
                    .map(|row| session_string_value(name, row, classification))
                    .chain(
                        web.iter()
                            .map(|row| web_string_value(name, row, classification)),
                    )
                    .chain(anonymous.iter().map(|row| {
                        super::common::anonymous_field_value(name, row, classification)
                    }));
                let mut text = StringBuilder::new();
                for value in values {
                    if let Some(s) = &value {
                        check_utf8_offset(text.values_slice().len(), s.len())?;
                    }
                    text.append_option(value);
                }
                Arc::new(text.finish())
            }
            DataType::Int64 => {
                let values: Vec<Option<i64>> = sessions
                    .iter()
                    .map(|row| session_i64_value(name, row))
                    .chain(web.iter().map(|row| web_i64_value(name, row)))
                    .chain(anonymous.iter().map(|row| {
                        super::common::anonymous_field_value(name, row, classification)
                            .and_then(|value| value.parse().ok())
                    }))
                    .collect();
                Arc::new(Int64Array::from(values))
            }
            DataType::Float64 => {
                let values: Vec<Option<f64>> = sessions
                    .iter()
                    .map(|row| duration_minutes(row.duration))
                    .chain(web.iter().map(|row| duration_minutes(row.duration)))
                    .chain(anonymous.iter().map(|row| {
                        Some(
                            (row.end_time.unwrap_or(row.observed_until) - row.start_time) as f64
                                / 60_000.0,
                        )
                    }))
                    .collect();
                Arc::new(Float64Array::from(values))
            }
            _ => unreachable!("export field data type should be supported"),
        };
        columns.push(array);
    }

    RecordBatch::try_new(schema, columns).map_err(|e| format!("failed to create record batch: {e}"))
}

fn session_string_value(
    name: &str,
    row: &SessionRow,
    classification: &ExportClassification,
) -> Option<String> {
    let category = || classification.resolve_session_category(&row.exe_name);
    match name {
        "record_type" => Some("session".to_string()),
        "category" => Some(category().label),
        "category_id" => Some(category().id),
        "category_color" => Some(category().color),
        "app_name" => Some(row.app_name.clone()),
        "exe_name" => Some(row.exe_name.clone()),
        "window_title" => row.window_title.clone(),
        "start_time" => Some(ms_to_datetime_str(row.start_time)),
        "end_time" => row.end_time.map(ms_to_datetime_str),
        "continuity_group_start_time" => Some(ms_to_datetime_str(row.continuity_group_start_time)),
        "local_date" => Some(ms_to_local_date(row.start_time)),
        "local_week" => Some(ms_to_local_week(row.start_time)),
        "local_month" => Some(ms_to_local_month(row.start_time)),
        "source_key" => Some(row.exe_name.to_ascii_lowercase()),
        "source_name" => Some(row.app_name.clone()),
        _ => None,
    }
}

fn web_string_value(
    name: &str,
    row: &WebRow,
    classification: &ExportClassification,
) -> Option<String> {
    let category = || classification.resolve_web_category(&row.normalized_domain);
    match name {
        "record_type" => Some("web".to_string()),
        "category" => Some(category().label),
        "category_id" => Some(category().id),
        "category_color" => Some(category().color),
        "domain" => Some(row.domain.clone()),
        "normalized_domain" => Some(row.normalized_domain.clone()),
        "url" => row.url.clone(),
        "page_title" => row.title.clone(),
        "browser_client_id" => Some(row.browser_client_id.clone()),
        "browser_kind" => Some(row.browser_kind.clone()),
        "browser_exe_name" => Some(row.browser_exe_name.clone()),
        "favicon_url" => row.favicon_url.clone(),
        "web_source" => Some(row.source.clone()),
        "start_time" => Some(ms_to_datetime_str(row.start_time)),
        "end_time" => row.end_time.map(ms_to_datetime_str),
        "created_at" => Some(ms_to_datetime_str(row.created_at)),
        "updated_at" => Some(ms_to_datetime_str(row.updated_at)),
        "local_date" => Some(ms_to_local_date(row.start_time)),
        "local_week" => Some(ms_to_local_week(row.start_time)),
        "local_month" => Some(ms_to_local_month(row.start_time)),
        "source_key" => Some(row.normalized_domain.to_ascii_lowercase()),
        "source_name" => Some(row.domain.clone()),
        _ => None,
    }
}

fn session_i64_value(name: &str, row: &SessionRow) -> Option<i64> {
    match name {
        "session_id" => Some(row.id),
        "duration_ms" => row.duration,
        "weekday" => Some(ms_to_local_weekday(row.start_time)),
        "start_hour" => Some(ms_to_local_hour(row.start_time)),
        _ => None,
    }
}

fn web_i64_value(name: &str, row: &WebRow) -> Option<i64> {
    match name {
        "web_segment_id" => Some(row.id),
        "duration_ms" => row.duration,
        "weekday" => Some(ms_to_local_weekday(row.start_time)),
        "start_hour" => Some(ms_to_local_hour(row.start_time)),
        _ => None,
    }
}

fn duration_minutes(duration: Option<i64>) -> Option<f64> {
    duration.map(|duration| duration as f64 / 60_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow::array::{Array, StringArray};
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

    #[test]
    fn parquet_utf8_offsets_fail_before_arrow_overflow() {
        let max = i32::MAX as usize;
        assert!(check_utf8_offset(max - 8192, 8192).is_ok());
        assert!(check_utf8_offset(max - 8191, 8192).is_err());
        assert!(check_utf8_offset(0, max + 1).is_err());
    }

    #[tokio::test]
    async fn parquet_batches_keep_source_order_and_schema() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::open_database(&dir.path().join("records.db"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration)
            VALUES('App','app.exe',1,2,1)",
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < ?)
            INSERT INTO web_activity_segments(id,browser_client_id,browser_kind,browser_exe_name,
                domain,normalized_domain,start_time,end_time,duration,created_at,updated_at)
            SELECT i,'edge','edge','edge.exe','example.org','example.org',i,i+1,1,i,i+1 FROM n",
        )
        .bind((BATCH_ROWS + 1) as i64)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO web_favicon_cache(normalized_domain,favicon_url,updated_at)
            VALUES('example.org','icon',1)",
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO anonymous_activity VALUES('anon',4,5,5,0)")
            .execute(&db)
            .await
            .unwrap();
        let output = dir.path().join("report.parquet");
        let fields = ["record_type", "web_segment_id", "favicon_url"].map(String::from);
        let count = export_to_parquet(
            &db,
            output.to_str().unwrap(),
            false,
            Some(&fields),
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(count as usize, BATCH_ROWS + 3);
        let reader =
            ParquetRecordBatchReaderBuilder::try_new(std::fs::File::open(output).unwrap()).unwrap();
        assert_eq!(reader.metadata().num_row_groups(), 2);
        assert_eq!(
            reader.schema().as_ref(),
            &resolved_parquet_schema(&fields).unwrap()
        );
        let mut index = 0;
        for batch in reader.build().unwrap() {
            let batch = batch.unwrap();
            let kinds = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            let ids = batch
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            let icons = batch
                .column(2)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            for row in 0..batch.num_rows() {
                if index == 0 || index == BATCH_ROWS + 2 {
                    assert_eq!(
                        kinds.value(row),
                        if index == 0 { "session" } else { "anonymous" }
                    );
                    assert!(ids.is_null(row) && icons.is_null(row));
                } else {
                    assert_eq!(kinds.value(row), "web");
                    assert_eq!(ids.value(row), index as i64);
                    assert_eq!(icons.value(row), "icon");
                }
                index += 1;
            }
        }
        assert_eq!(index, BATCH_ROWS + 3);
        db.close().await;
    }
}

use super::{common, csv_exporter, markdown_exporter, parquet_exporter, sqlite_exporter};
pub use patina_activity_model::views::storage::{ExportCounts, ExportDataRequest};

pub async fn write_export(
    pool: &sqlx::SqlitePool,
    database_path: &std::path::Path,
    request: ExportDataRequest,
) -> Result<u64, String> {
    Ok(write_scoped(pool, database_path, request, false)
        .await?
        .written)
}

pub(crate) async fn write_scoped(
    pool: &sqlx::SqlitePool,
    database_path: &std::path::Path,
    request: ExportDataRequest,
    visible_only: bool,
) -> Result<ExportCounts, String> {
    common::validate_time_range(request.start_time, request.end_time)?;
    if common::paths_refer_to_same_file(std::path::Path::new(&request.output_path), database_path) {
        return Err("export path cannot overwrite the Patina database".into());
    }
    let selected_fields = request.selected_fields.as_deref();

    match request.format.as_str() {
        "csv" => {
            csv_exporter::export_to_csv(
                pool,
                &request.output_path,
                visible_only,
                request.start_time,
                request.end_time,
                selected_fields,
            )
            .await
        }
        "sqlite" => sqlite_exporter::export_to_sqlite(
            pool,
            &request.output_path,
            visible_only,
            request.start_time,
            request.end_time,
            selected_fields,
        )
        .await
        .map(|written| ExportCounts {
            written,
            excluded: 0,
        }),
        "parquet" => parquet_exporter::export_to_parquet(
            pool,
            &request.output_path,
            visible_only,
            selected_fields,
            request.start_time,
            request.end_time,
        )
        .await
        .map(|written| ExportCounts {
            written,
            excluded: 0,
        }),
        "markdown" => {
            markdown_exporter::export_to_markdown(
                pool,
                &request.output_path,
                visible_only,
                request.start_time,
                request.end_time,
                selected_fields,
            )
            .await
        }
        _ => Err(format!("unsupported export format: {}", request.format)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::sqlite_pool::open_single_connection_sqlite_pool;
    use sqlx::Executor;

    #[tokio::test]
    async fn repeated_sqlite_exports_replace_rows_and_keep_exactly_the_overlapping_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("records.db");
        let pool = crate::open_database(&database).await.unwrap();
        let output = dir.path().join("export.db");
        let intervals = [(0, 10), (0, 11), (10, 20), (19, 21), (20, 30), (0, 30)];
        for (index, (start, end)) in intervals.iter().enumerate() {
            sqlx::query("INSERT INTO sessions(app_name, exe_name,start_time,end_time,duration) VALUES('App',?,?,?,?)")
                .bind(format!("app{index}.exe")).bind(start).bind(end).bind(end-start).execute(&pool).await.unwrap();
        }
        for (start, end) in [(10, 20), (20, 30), (31, 32), (9, 10)] {
            let count = write_export(
                &pool,
                &database,
                ExportDataRequest {
                    format: "sqlite".into(),
                    output_path: output.to_string_lossy().into_owned(),
                    start_time: Some(start),
                    end_time: Some(end),
                    selected_fields: Some(vec!["exe_name".into()]),
                },
            )
            .await
            .unwrap();
            let written = open_single_connection_sqlite_pool(&output, false)
                .await
                .unwrap();
            let actual: Vec<String> =
                sqlx::query_scalar("SELECT exe_name FROM sessions ORDER BY exe_name")
                    .fetch_all(&written)
                    .await
                    .unwrap();
            let expected: Vec<String> = intervals
                .iter()
                .enumerate()
                .filter(|(_, (s, e))| *s < end && start < *e)
                .map(|(i, _)| format!("app{i}.exe"))
                .collect();
            assert_eq!(count, expected.len() as u64);
            assert_eq!(actual, expected);
            written
                .execute("CREATE TABLE sentinel(value TEXT)")
                .await
                .unwrap();
            written.close().await;
        }
        pool.close().await;
    }
}

use super::common::{
    current_time_ms, load_export_classification, ms_to_local_date, ms_to_local_hour,
    ms_to_local_month, ms_to_local_week, ms_to_local_weekday, portable_rows, replace_output_file,
    resolve_export_fields, sanitize_csv_text_for_excel, unique_temp_path, ExportClassification,
    ExportTimeFilter, PortableRows, SessionRow, WebRow,
};
use sqlx::{Pool, Sqlite};
use std::io::Write;

#[cfg(all(test, windows))]
pub(crate) static FIRST_ROW: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

pub async fn export_to_csv(
    pool: &Pool<Sqlite>,
    output_path: &str,
    visible_only: bool,
    start_time: Option<i64>,
    end_time: Option<i64>,
    selected_fields: Option<&[String]>,
) -> Result<super::write::ExportCounts, String> {
    let fields = resolve_export_fields(selected_fields)?;
    let classification = load_export_classification(pool).await?;
    let filter = ExportTimeFilter {
        visible_only,
        start_time,
        end_time,
        effective_now_ms: current_time_ms(),
    };

    let PortableRows {
        sessions,
        web,
        anonymous,
        counts,
    } = portable_rows(pool, filter, &classification, &fields).await?;

    let temp_path = unique_temp_path(output_path, "csv")?;
    {
        let mut file = std::fs::File::create(&temp_path)
            .map_err(|e| format!("failed to create output file: {e}"))?;
        file.write_all(&[0xEF, 0xBB, 0xBF])
            .map_err(|e| format!("failed to write BOM: {e}"))?;

        let mut writer = csv::Writer::from_writer(file);
        writer
            .write_record(&fields)
            .map_err(|e| format!("failed to write csv header: {e}"))?;

        let total = sessions.len() + web.len();
        for index in 0..total {
            if index > 0 && index.is_multiple_of(256) {
                tokio::task::yield_now().await;
            }
            let record: Vec<String> = fields
                .iter()
                .map(|field| get_csv_value(field, &sessions, &web, index, &classification))
                .collect();
            writer
                .write_record(&record)
                .map_err(|e| format!("failed to write csv row: {e}"))?;
            #[cfg(all(test, windows))]
            if index == 0 {
                FIRST_ROW.get_or_init(std::time::Instant::now);
            }
        }

        for (index, row) in anonymous.iter().enumerate() {
            if index > 0 && index.is_multiple_of(256) {
                tokio::task::yield_now().await;
            }
            let values = fields.iter().map(|field| match *field {
                "start_time" => csv_timestamp(row.start_time),
                "end_time" => csv_timestamp(row.end_time.unwrap_or(row.observed_until)),
                _ => super::common::anonymous_field_value(field, row, &classification)
                    .unwrap_or_default(),
            });
            writer
                .write_record(values)
                .map_err(|error| format!("failed to write anonymous csv row: {error}"))?;
        }
        writer
            .flush()
            .map_err(|e| format!("failed to flush csv writer: {e}"))?;
    }

    replace_output_file(&temp_path, output_path)?;
    Ok(counts)
}

fn csv_text(value: &str) -> String {
    let safe = sanitize_csv_text_for_excel(value);
    if value.starts_with('\'')
        && value
            .trim_start_matches('\'')
            .trim_start()
            .starts_with(['=', '+', '-', '@'])
    {
        format!("'{value}")
    } else {
        safe
    }
}

fn csv_timestamp(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, false)
        })
        .unwrap_or_default()
}

fn duration_minutes_text(duration: Option<i64>) -> String {
    duration
        .map(|duration| format!("{:.3}", duration as f64 / 60_000.0))
        .unwrap_or_default()
}

fn get_csv_value(
    name: &str,
    sessions: &[SessionRow],
    web: &[WebRow],
    index: usize,
    classification: &ExportClassification,
) -> String {
    if index < sessions.len() {
        let row = &sessions[index];
        let category = || classification.resolve_session_category(&row.exe_name);
        match name {
            "record_type" => "session".to_string(),
            "category" => csv_text(&category().label),
            "category_id" => csv_text(&category().id),
            "category_color" => csv_text(&category().color),
            "session_id" if row.id > 0 => row.id.to_string(),
            "web_segment_id" => String::new(),
            "app_name" => csv_text(&row.app_name),
            "exe_name" => csv_text(&row.exe_name),
            "window_title" => csv_text(row.window_title.as_deref().unwrap_or_default()),
            "domain" | "normalized_domain" | "url" | "page_title" | "browser_client_id"
            | "browser_kind" | "browser_exe_name" | "favicon_url" | "web_source" => String::new(),
            "start_time" => csv_timestamp(row.start_time),
            "end_time" => row.end_time.map(csv_timestamp).unwrap_or_default(),
            "continuity_group_start_time" => csv_timestamp(row.continuity_group_start_time),
            "created_at" | "updated_at" => String::new(),
            "duration_ms" => row
                .duration
                .map(|duration| duration.to_string())
                .unwrap_or_default(),
            "duration_minutes" => duration_minutes_text(row.duration),
            "local_date" => ms_to_local_date(row.start_time),
            "local_week" => ms_to_local_week(row.start_time),
            "local_month" => ms_to_local_month(row.start_time),
            "weekday" => ms_to_local_weekday(row.start_time).to_string(),
            "start_hour" => ms_to_local_hour(row.start_time).to_string(),
            "source_key" => csv_text(&row.exe_name.to_ascii_lowercase()),
            "source_name" => csv_text(&row.app_name),
            _ => String::new(),
        }
    } else {
        let row = &web[index - sessions.len()];
        let category = || classification.resolve_web_category(&row.normalized_domain);
        match name {
            "record_type" => "web".to_string(),
            "category" => csv_text(&category().label),
            "category_id" => csv_text(&category().id),
            "category_color" => csv_text(&category().color),
            "session_id" => String::new(),
            "web_segment_id" => row.id.to_string(),
            "app_name" | "exe_name" | "window_title" | "continuity_group_start_time" => {
                String::new()
            }
            "domain" => csv_text(&row.domain),
            "normalized_domain" => csv_text(&row.normalized_domain),
            "url" => csv_text(row.url.as_deref().unwrap_or_default()),
            "page_title" => csv_text(row.title.as_deref().unwrap_or_default()),
            "browser_client_id" => csv_text(&row.browser_client_id),
            "browser_kind" => csv_text(&row.browser_kind),
            "browser_exe_name" => csv_text(&row.browser_exe_name),
            "favicon_url" => csv_text(row.favicon_url.as_deref().unwrap_or_default()),
            "web_source" => csv_text(&row.source),
            "start_time" => csv_timestamp(row.start_time),
            "end_time" => row.end_time.map(csv_timestamp).unwrap_or_default(),
            "created_at" => csv_timestamp(row.created_at),
            "updated_at" => csv_timestamp(row.updated_at),
            "duration_ms" => row
                .duration
                .map(|duration| duration.to_string())
                .unwrap_or_default(),
            "duration_minutes" => duration_minutes_text(row.duration),
            "local_date" => ms_to_local_date(row.start_time),
            "local_week" => ms_to_local_week(row.start_time),
            "local_month" => ms_to_local_month(row.start_time),
            "weekday" => ms_to_local_weekday(row.start_time).to_string(),
            "start_hour" => ms_to_local_hour(row.start_time).to_string(),
            "source_key" => csv_text(&row.normalized_domain.to_ascii_lowercase()),
            "source_name" => csv_text(&row.domain),
            _ => String::new(),
        }
    }
}

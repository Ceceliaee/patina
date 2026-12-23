use super::common::{
    current_time_ms, load_export_classification, ms_to_datetime_str, ms_to_local_date,
    ms_to_local_hour, ms_to_local_month, ms_to_local_week, ms_to_local_weekday, portable_rows,
    replace_output_file, resolve_export_fields, unique_temp_path, ExportClassification,
    ExportTimeFilter, SessionRow, WebRow,
};
use crate::domain::localization::{self, Locale};
use sqlx::{Pool, Sqlite};
use std::io::{BufWriter, Write};

enum ActivityRow {
    Anonymous(super::common::AnonymousExportRow),
    Session(SessionRow),
    Web(WebRow),
}

impl ActivityRow {
    fn start_time(&self) -> i64 {
        match self {
            Self::Anonymous(row) => row.start_time,
            Self::Session(row) => row.start_time,
            Self::Web(row) => row.start_time,
        }
    }

    fn duration(&self) -> Option<i64> {
        match self {
            Self::Anonymous(row) => {
                Some(row.end_time.unwrap_or(row.observed_until) - row.start_time)
            }
            Self::Session(row) => row.duration,
            Self::Web(row) => row.duration,
        }
    }
}

pub async fn export_to_markdown(
    pool: &Pool<Sqlite>,
    output_path: &str,
    visible_only: bool,
    start_time: Option<i64>,
    end_time: Option<i64>,
    selected_fields: Option<&[String]>,
) -> Result<super::write::ExportCounts, String> {
    let fields = resolve_export_fields(selected_fields)?;
    let classification = load_export_classification(pool).await?;
    let effective_now_ms = current_time_ms();
    let filter = ExportTimeFilter {
        visible_only,
        start_time,
        end_time,
        effective_now_ms,
    };
    let source = portable_rows(pool, filter, &classification, &fields).await?;
    let mut rows = source
        .sessions
        .into_iter()
        .map(ActivityRow::Session)
        .chain(source.web.into_iter().map(ActivityRow::Web))
        .chain(source.anonymous.into_iter().map(ActivityRow::Anonymous))
        .collect::<Vec<_>>();
    rows.sort_by_key(ActivityRow::start_time);

    let temp_path = unique_temp_path(output_path, "md")?;
    {
        let file = std::fs::File::create(&temp_path)
            .map_err(|error| format!("failed to create Markdown export: {error}"))?;
        let mut output = BufWriter::new(file);
        write_document(
            &mut output,
            &rows,
            &fields,
            &classification,
            start_time,
            end_time,
            effective_now_ms,
        )
        .await
        .and_then(|_| output.flush())
        .map_err(|error| format!("failed to write Markdown export: {error}"))?;
    }
    replace_output_file(&temp_path, output_path)?;
    Ok(source.counts)
}

// The detail table keeps raw overlapping records. For its summary, sweep the
// same sorted rows once, charging each instant inside the selected range once.
fn covered_duration(rows: &[ActivityRow], start: Option<i64>, end: Option<i64>) -> i64 {
    let mut cursor = start.unwrap_or(i64::MIN);
    let mut total = 0_i64;
    for row in rows {
        let left = row.start_time().max(cursor);
        let right = row
            .start_time()
            .saturating_add(row.duration().unwrap_or_default())
            .min(end.unwrap_or(i64::MAX));
        if right > left {
            total = total.saturating_add(right - left);
            cursor = right;
        }
    }
    total
}

async fn write_document(
    output: &mut impl Write,
    rows: &[ActivityRow],
    fields: &[&str],
    classification: &ExportClassification,
    start_time: Option<i64>,
    end_time: Option<i64>,
    exported_at: i64,
) -> std::io::Result<()> {
    let locale = Locale::from_tag(Some(classification.language()));
    let total_duration = covered_duration(rows, start_time, end_time);
    let range_start = start_time
        .map(ms_to_local_date)
        .unwrap_or_else(|| localization::text(locale, "native.export.rangeAll"));
    let range_end = end_time
        .map(|value| ms_to_local_date(value.saturating_sub(1)))
        .unwrap_or_else(|| localization::text(locale, "native.export.rangeCurrent"));
    let title = localization::text(locale, "native.export.title");
    writeln!(output, "# {title}\n")?;
    let range = localization::format_text(
        locale,
        "native.export.range",
        &[("start", range_start), ("end", range_end)],
    );
    let exported = localization::format_text(
        locale,
        "native.export.exportedAt",
        &[("value", ms_to_datetime_str(exported_at))],
    );
    let records = localization::format_text(
        locale,
        "native.export.records",
        &[("count", rows.len().to_string())],
    );
    let duration = readable_duration(total_duration, locale);
    let total = localization::format_text(
        locale,
        "native.export.totalDuration",
        &[("value", duration)],
    );
    writeln!(output, "- {range}")?;
    writeln!(output, "- {exported}")?;
    writeln!(output, "- {records}")?;
    writeln!(output, "- {total}\n")?;

    if rows.is_empty() {
        let message = localization::text(locale, "native.export.empty");
        writeln!(output, "{message}")?;
        return Ok(());
    }

    let mut current_date = String::new();
    for (index, row) in rows.iter().enumerate() {
        if index > 0 && index.is_multiple_of(256) {
            tokio::task::yield_now().await;
        }
        let date = ms_to_local_date(row.start_time());
        if date != current_date {
            current_date = date;
            writeln!(output, "## {current_date}\n")?;
            let labels = fields
                .iter()
                .map(|field| escape_markdown_header(&field_label(field, locale)))
                .collect::<Vec<_>>();
            writeln!(output, "| {} |", labels.join(" | "))?;
            writeln!(output, "| {} |", vec!["---"; fields.len()].join(" | "))?;
        }
        let values = fields
            .iter()
            .map(|field| escape_markdown_cell(&field_value(field, row, classification)))
            .collect::<Vec<_>>();
        writeln!(output, "| {} |", values.join(" | "))?;
    }
    Ok(())
}

fn field_value(field: &str, row: &ActivityRow, classification: &ExportClassification) -> String {
    match row {
        ActivityRow::Anonymous(row) => {
            super::common::anonymous_field_value(field, row, classification)
                .unwrap_or_else(empty_value)
        }
        ActivityRow::Session(row) => {
            let category = || classification.resolve_session_category(&row.exe_name);
            match field {
                "record_type" => "session".into(),
                "category" => category().label,
                "category_id" => category().id,
                "category_color" => category().color,
                "session_id" => row.id.to_string(),
                "web_segment_id" => empty_value(),
                "app_name" => present(&row.app_name),
                "exe_name" => present(&row.exe_name),
                "window_title" => optional(row.window_title.as_deref()),
                "domain" | "normalized_domain" | "url" | "page_title" | "browser_client_id"
                | "browser_kind" | "browser_exe_name" | "favicon_url" | "web_source"
                | "created_at" | "updated_at" => empty_value(),
                "start_time" => ms_to_datetime_str(row.start_time),
                "end_time" => row
                    .end_time
                    .map(ms_to_datetime_str)
                    .unwrap_or_else(empty_value),
                "continuity_group_start_time" => {
                    ms_to_datetime_str(row.continuity_group_start_time)
                }
                "duration_ms" => row
                    .duration
                    .map(|v| v.to_string())
                    .unwrap_or_else(empty_value),
                "duration_minutes" => duration_minutes(row.duration),
                "local_date" => ms_to_local_date(row.start_time),
                "local_week" => ms_to_local_week(row.start_time),
                "local_month" => ms_to_local_month(row.start_time),
                "weekday" => ms_to_local_weekday(row.start_time).to_string(),
                "start_hour" => ms_to_local_hour(row.start_time).to_string(),
                "source_key" => present(&row.exe_name.to_ascii_lowercase()),
                "source_name" => present(&row.app_name),
                _ => empty_value(),
            }
        }
        ActivityRow::Web(row) => {
            let category = || classification.resolve_web_category(&row.normalized_domain);
            match field {
                "record_type" => "web".into(),
                "category" => category().label,
                "category_id" => category().id,
                "category_color" => category().color,
                "session_id" => empty_value(),
                "web_segment_id" => row.id.to_string(),
                "app_name" | "exe_name" | "window_title" | "continuity_group_start_time" => {
                    empty_value()
                }
                "domain" => present(&row.domain),
                "normalized_domain" => present(&row.normalized_domain),
                "url" => optional(row.url.as_deref()),
                "page_title" => optional(row.title.as_deref()),
                "browser_client_id" => present(&row.browser_client_id),
                "browser_kind" => present(&row.browser_kind),
                "browser_exe_name" => present(&row.browser_exe_name),
                "favicon_url" => optional(row.favicon_url.as_deref()),
                "web_source" => present(&row.source),
                "start_time" => ms_to_datetime_str(row.start_time),
                "end_time" => row
                    .end_time
                    .map(ms_to_datetime_str)
                    .unwrap_or_else(empty_value),
                "created_at" => ms_to_datetime_str(row.created_at),
                "updated_at" => ms_to_datetime_str(row.updated_at),
                "duration_ms" => row
                    .duration
                    .map(|v| v.to_string())
                    .unwrap_or_else(empty_value),
                "duration_minutes" => duration_minutes(row.duration),
                "local_date" => ms_to_local_date(row.start_time),
                "local_week" => ms_to_local_week(row.start_time),
                "local_month" => ms_to_local_month(row.start_time),
                "weekday" => ms_to_local_weekday(row.start_time).to_string(),
                "start_hour" => ms_to_local_hour(row.start_time).to_string(),
                "source_key" => present(&row.normalized_domain.to_ascii_lowercase()),
                "source_name" => present(&row.domain),
                _ => empty_value(),
            }
        }
    }
}

fn empty_value() -> String {
    "—".into()
}
fn present(value: &str) -> String {
    if value.trim().is_empty() {
        empty_value()
    } else {
        value.to_string()
    }
}
fn optional(value: Option<&str>) -> String {
    value.map(present).unwrap_or_else(empty_value)
}
fn duration_minutes(value: Option<i64>) -> String {
    value
        .map(|v| format!("{:.3}", v as f64 / 60_000.0))
        .unwrap_or_else(empty_value)
}

fn escape_markdown_cell(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\r' | '\n' => escaped.push(' '),
            '\\' | '|' | '`' | '*' | '_' | '~' | '[' | ']' | '(' | ')' | '<' | '>' | '#' | '!' => {
                escaped.push('\\');
                escaped.push(character);
            }
            _ => escaped.push(character),
        }
    }
    escaped
}

fn escape_markdown_header(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace(['\r', '\n'], " ")
}

fn readable_duration(milliseconds: i64, locale: Locale) -> String {
    let total_minutes = milliseconds.max(0) / 60_000;
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    localization::format_text(
        locale,
        "native.export.duration",
        &[
            ("hours", hours.to_string()),
            ("minutes", minutes.to_string()),
        ],
    )
}

fn field_label(field: &str, locale: Locale) -> String {
    localization::text(locale, &format!("native.export.field.{field}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_cells_escape_table_breakers_and_newlines() {
        assert_eq!(
            escape_markdown_cell("a|b\\c\n[next](url) #tag"),
            "a\\|b\\\\c \\[next\\]\\(url\\) \\#tag"
        );
    }

    #[test]
    fn markdown_headers_escape_column_breakers_without_changing_normal_labels() {
        assert_eq!(escape_markdown_header("Duration (ms)"), "Duration (ms)");
        assert_eq!(escape_markdown_header("A|B\nC"), "A\\|B C");
    }

    #[test]
    fn every_export_field_has_a_localized_label() {
        for field in super::super::common::ALL_EXPORT_FIELDS {
            let key = format!("native.export.field.{field}");
            assert!(
                localization::has_message(Locale::ZhCn, &key),
                "missing zh-CN {key}"
            );
            assert!(
                localization::has_message(Locale::EnUs, &key),
                "missing en-US {key}"
            );
        }
    }
}

use crate::data::repositories::classification_settings::load_classification_snapshot;
use crate::domain::classification::ClassificationSnapshot;
use chrono::{DateTime, Datelike, Timelike};
use sqlx::{Pool, Row, Sqlite};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use patina_activity_model::views::storage::{ALL_EXPORT_FIELDS, DEFAULT_EXPORT_FIELDS};

pub fn resolve_export_fields(
    selected_fields: Option<&[String]>,
) -> Result<Vec<&'static str>, String> {
    let Some(selected_fields) = selected_fields else {
        return Ok(DEFAULT_EXPORT_FIELDS.to_vec());
    };

    if selected_fields.is_empty() {
        return Err("select at least one export field".to_string());
    }

    let allowed: HashSet<&str> = ALL_EXPORT_FIELDS.iter().copied().collect();
    let mut seen = HashSet::new();
    let mut ordered = Vec::new();

    for field in selected_fields {
        if !allowed.contains(field.as_str()) {
            return Err(format!("unknown export field: {field}"));
        }

        if seen.insert(field.as_str()) {
            ordered.push(
                ALL_EXPORT_FIELDS
                    .iter()
                    .find(|candidate| **candidate == field.as_str())
                    .copied()
                    .expect("validated export field should exist"),
            );
        }
    }

    Ok(ordered)
}

pub fn paths_refer_to_same_file(left: &Path, right: &Path) -> bool {
    fn normalized(path: &Path) -> Option<PathBuf> {
        if let Ok(canonical) = std::fs::canonicalize(path) {
            return Some(canonical);
        }
        let file_name = path.file_name()?;
        let parent = path
            .parent()
            .filter(|value| !value.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::canonicalize(parent)
            .ok()
            .map(|value| value.join(file_name))
    }

    let (Some(left), Some(right)) = (normalized(left), normalized(right)) else {
        return false;
    };
    #[cfg(windows)]
    {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

pub type ExportClassification = ClassificationSnapshot;

pub type AnonymousExportRow =
    crate::data::repositories::anonymous_activity::AnonymousActivityRecord;

pub async fn load_anonymous_activity(
    pool: &Pool<Sqlite>,
    filter: ExportTimeFilter,
) -> Result<Vec<AnonymousExportRow>, String> {
    let mut rows = crate::data::repositories::anonymous_activity::read_range(
        pool,
        filter.start_time.unwrap_or(i64::MIN),
        filter.end_time.unwrap_or(i64::MAX),
    )
    .await
    .map_err(|error| format!("failed to read anonymous export activity: {error}"))?;
    for row in &mut rows {
        row.end_time = Some(
            row.end_time
                .unwrap_or(row.observed_until)
                .min(filter.effective_now_ms)
                .max(row.start_time),
        );
    }
    Ok(rows)
}

pub fn anonymous_field_value(
    field: &str,
    row: &AnonymousExportRow,
    classification: &ExportClassification,
) -> Option<String> {
    let end = row.end_time.unwrap_or(row.observed_until);
    let duration = (end - row.start_time).max(0);
    Some(match field {
        "record_type" => if row.is_web {
            "anonymous_web"
        } else {
            "anonymous"
        }
        .into(),
        "category_id" | "source_key" => "anonymous".into(),
        "category" | "source_name" => crate::domain::localization::text(
            crate::domain::localization::Locale::from_tag(Some(classification.language())),
            "native.export.anonymousActivity",
        ),
        "category_color" => "#8F98A8".into(),
        "start_time" => ms_to_datetime_str(row.start_time),
        "end_time" => ms_to_datetime_str(end),
        "duration_ms" => duration.to_string(),
        "duration_minutes" => (duration as f64 / 60_000.0).to_string(),
        "local_date" => ms_to_local_date(row.start_time),
        "local_week" => ms_to_local_week(row.start_time),
        "local_month" => ms_to_local_month(row.start_time),
        "weekday" => ms_to_local_weekday(row.start_time).to_string(),
        "start_hour" => ms_to_local_hour(row.start_time).to_string(),
        _ => return None,
    })
}

pub async fn load_export_classification(
    pool: &Pool<Sqlite>,
) -> Result<ExportClassification, String> {
    load_classification_snapshot(pool).await
}

pub fn validate_time_range(start_time: Option<i64>, end_time: Option<i64>) -> Result<(), String> {
    if let (Some(start_time), Some(end_time)) = (start_time, end_time) {
        if start_time >= end_time {
            return Err("export start time must be before end time".to_string());
        }
    }

    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct ExportTimeFilter {
    pub visible_only: bool,
    pub start_time: Option<i64>,
    pub end_time: Option<i64>,
    pub effective_now_ms: i64,
}

pub fn build_overlap_where_clause(filter: ExportTimeFilter) -> (String, Vec<i64>) {
    match (filter.start_time, filter.end_time) {
        (Some(start_time), Some(end_time)) => (
            "WHERE start_time < ? AND COALESCE(end_time, ?) > ?".to_string(),
            vec![end_time, filter.effective_now_ms, start_time],
        ),
        (Some(start_time), None) => (
            "WHERE COALESCE(end_time, ?) > ?".to_string(),
            vec![filter.effective_now_ms, start_time],
        ),
        (None, Some(end_time)) => ("WHERE start_time < ?".to_string(), vec![end_time]),
        (None, None) => (String::new(), Vec::new()),
    }
}

pub fn current_time_ms() -> i64 {
    crate::platform::clock::unix_timestamp_millis_i64()
}

pub fn ms_to_datetime_str(ms: i64) -> String {
    let secs = ms / 1000;
    let millis = ms.rem_euclid(1000);
    let nanos = (millis * 1_000_000) as u32;
    let odt = DateTime::from_timestamp(secs, nanos)
        .unwrap_or_default()
        .with_timezone(&chrono::Local);
    odt.format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn ms_to_local_date(ms: i64) -> String {
    let datetime = local_datetime(ms);
    format!(
        "{:04}-{:02}-{:02}",
        datetime.year(),
        datetime.month(),
        datetime.day()
    )
}

pub fn ms_to_local_week(ms: i64) -> String {
    let iso_week = local_datetime(ms).iso_week();
    format!("{}-W{:02}", iso_week.year(), iso_week.week())
}

pub fn ms_to_local_month(ms: i64) -> String {
    let datetime = local_datetime(ms);
    format!("{:04}-{:02}", datetime.year(), datetime.month())
}

pub fn ms_to_local_weekday(ms: i64) -> i64 {
    i64::from(local_datetime(ms).weekday().number_from_monday())
}

pub fn ms_to_local_hour(ms: i64) -> i64 {
    i64::from(local_datetime(ms).hour())
}

fn local_datetime(ms: i64) -> DateTime<chrono::Local> {
    let secs = ms / 1000;
    let millis = ms.rem_euclid(1000);
    let nanos = (millis * 1_000_000) as u32;
    DateTime::from_timestamp(secs, nanos)
        .unwrap_or_default()
        .with_timezone(&chrono::Local)
}

pub fn sanitize_csv_text_for_excel(value: &str) -> String {
    let first_non_whitespace = value.chars().find(|ch| !ch.is_whitespace());
    if matches!(
        first_non_whitespace,
        Some('=') | Some('+') | Some('-') | Some('@')
    ) {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

pub fn unique_temp_path(output_path: &str, extension: &str) -> Result<PathBuf, String> {
    let output = Path::new(output_path);
    let directory = output.parent().unwrap_or_else(|| Path::new("."));
    let file_name = output
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "output path must include a file name".to_string())?;
    let extension = extension.trim_start_matches('.');
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();

    Ok(directory.join(format!(
        ".{file_name}.tmp-{}-{suffix}.{extension}",
        std::process::id()
    )))
}

pub fn replace_output_file(temp_path: &Path, output_path: &str) -> Result<(), String> {
    std::fs::rename(temp_path, output_path)
        .map_err(|e| format!("failed to move export into place: {e}"))
}

#[derive(Clone, Debug)]
pub(super) struct SessionRow {
    pub(super) id: i64,
    pub(super) app_name: String,
    pub(super) exe_name: String,
    pub(super) window_title: Option<String>,
    pub(super) start_time: i64,
    pub(super) end_time: Option<i64>,
    pub(super) duration: Option<i64>,
    pub(super) continuity_group_start_time: i64,
}

#[derive(Clone, Debug)]
pub(super) struct WebRow {
    pub(super) id: i64,
    pub(super) browser_client_id: String,
    pub(super) browser_kind: String,
    pub(super) browser_exe_name: String,
    pub(super) domain: String,
    pub(super) normalized_domain: String,
    pub(super) url: Option<String>,
    pub(super) title: Option<String>,
    pub(super) favicon_url: Option<String>,
    pub(super) start_time: i64,
    pub(super) end_time: Option<i64>,
    pub(super) duration: Option<i64>,
    pub(super) source: String,
    pub(super) created_at: i64,
    pub(super) updated_at: i64,
}

pub(super) async fn load_sessions(
    pool: &Pool<Sqlite>,
    filter: ExportTimeFilter,
    classification: &ExportClassification,
) -> Result<Vec<SessionRow>, String> {
    let (clause, params) = build_overlap_where_clause(filter);
    let sql = format!(
        "SELECT * FROM (
            SELECT id, app_name, exe_name, window_title, start_time, end_time, duration,
                   COALESCE(continuity_group_start_time, start_time) AS continuity_group_start_time
            FROM sessions
            UNION ALL
            SELECT -e.id, e.app_name, e.exe_name, e.window_title, e.start_time, e.end_time,
                   e.duration, e.start_time
            FROM import_exact_sessions e JOIN import_batches b ON b.id = e.batch_id
            WHERE b.source_kind = 'patina-export'
        ) {clause} ORDER BY id ASC"
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for param in params {
        query = query.bind(param);
    }
    let rows = query
        .fetch_all(pool)
        .await
        .map_err(|e| format!("failed to read sessions: {e}"))?;

    let mut sessions = rows
        .into_iter()
        .map(|row| SessionRow {
            id: row.get("id"),
            app_name: row.get("app_name"),
            exe_name: row.get("exe_name"),
            window_title: row.get("window_title"),
            start_time: row.get("start_time"),
            end_time: row.get("end_time"),
            duration: row.get("duration"),
            continuity_group_start_time: row.get("continuity_group_start_time"),
        })
        .collect::<Vec<_>>();
    if filter.visible_only {
        let blocked: Vec<(String, String)> =
            sqlx::query_as("SELECT app,title FROM blocked_window_titles")
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
        let blocked = blocked.into_iter().collect::<HashSet<_>>();
        sessions.retain_mut(|session| {
            let Some(owner) = classification.tracked_app_owner(&session.exe_name) else {
                return false;
            };
            if session.window_title.as_deref().is_some_and(|raw| {
                classification
                    .title_rule_owners(&session.exe_name, &owner)
                    .any(|app| {
                        crate::domain::window_titles::title_prefixes(raw)
                            .any(|t| blocked.contains(&(app.to_owned(), t.to_owned())))
                    })
            }) {
                session.window_title = None;
            }
            true
        });
    }
    Ok(sessions)
}

pub(super) async fn load_web_activity(
    pool: &Pool<Sqlite>,
    filter: ExportTimeFilter,
    classification: &ExportClassification,
) -> Result<Vec<WebRow>, String> {
    let (clause, params) = build_overlap_where_clause(filter);
    let sql = format!(
        "SELECT id, browser_client_id, browser_kind, browser_exe_name, domain,
                normalized_domain, url, title, favicon_url, start_time, end_time,
                duration, source, created_at, updated_at
         FROM web_activity_with_favicons {} ORDER BY id ASC",
        clause
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for param in params {
        query = query.bind(param);
    }
    let rows = query
        .fetch_all(pool)
        .await
        .map_err(|e| format!("failed to read web activity: {e}"))?;

    Ok(rows
        .into_iter()
        .filter(|row| {
            !filter.visible_only
                || classification.is_web_domain_enabled(row.get::<&str, _>("normalized_domain"))
        })
        .map(|row| WebRow {
            id: row.get("id"),
            browser_client_id: row.get("browser_client_id"),
            browser_kind: row.get("browser_kind"),
            browser_exe_name: row.get("browser_exe_name"),
            domain: row.get("domain"),
            normalized_domain: row.get("normalized_domain"),
            url: row.get("url"),
            title: row.get("title"),
            favicon_url: row.get("favicon_url"),
            start_time: row.get("start_time"),
            end_time: row.get("end_time"),
            duration: row.get("duration"),
            source: row.get("source"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_user_field_selection_is_rejected() {
        let fields: Vec<String> = Vec::new();
        assert!(resolve_export_fields(Some(&fields)).is_err());
        assert_eq!(
            resolve_export_fields(None).unwrap(),
            DEFAULT_EXPORT_FIELDS.to_vec()
        );
    }

    #[test]
    fn duplicate_export_fields_are_deduped_in_user_order() {
        for &first in ALL_EXPORT_FIELDS {
            for &second in ALL_EXPORT_FIELDS {
                let fields = [first, first, second, first, second].map(str::to_owned);
                let mut expected = vec![first];
                if first != second {
                    expected.push(second);
                }
                assert_eq!(resolve_export_fields(Some(&fields)).unwrap(), expected);
            }
        }
    }

    #[test]
    fn output_path_guard_recognizes_the_same_existing_file() {
        let path =
            std::env::temp_dir().join(format!("patina-export-source-{}.db", std::process::id()));
        std::fs::write(&path, b"source").unwrap();
        assert!(paths_refer_to_same_file(&path, &path));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn overlap_clause_matches_existing_read_model_shape() {
        let filter = ExportTimeFilter {
            visible_only: false,
            start_time: Some(100),
            end_time: Some(200),
            effective_now_ms: 180,
        };

        assert_eq!(
            build_overlap_where_clause(filter),
            (
                "WHERE start_time < ? AND COALESCE(end_time, ?) > ?".to_string(),
                vec![200, 180, 100]
            )
        );
    }

    #[test]
    fn csv_excel_formula_prefixes_are_escaped_after_whitespace() {
        assert_eq!(sanitize_csv_text_for_excel("=1+1"), "'=1+1");
        assert_eq!(sanitize_csv_text_for_excel("  @cmd"), "'  @cmd");
        assert_eq!(sanitize_csv_text_for_excel("plain"), "plain");
    }

    #[test]
    fn manual_export_publish_failure_preserves_the_previous_output() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("export.db");
        let missing = dir.path().join("unavailable-stage.db");
        std::fs::write(&target, b"previous export").unwrap();
        assert!(replace_output_file(&missing, target.to_str().unwrap()).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"previous export");
    }

    #[cfg(windows)]
    #[test]
    fn manual_export_retries_sharing_violation_without_losing_the_previous_output() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("validated.tmp");
        let target = dir.path().join("report.db");
        std::fs::write(&staged, b"new export").unwrap();
        std::fs::write(&target, b"existing export").unwrap();
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&staged)
            .unwrap();
        assert!(replace_output_file(&staged, target.to_str().unwrap()).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"existing export");
        drop(reader);
        replace_output_file(&staged, target.to_str().unwrap()).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new export");
        assert!(!staged.exists());
    }

    #[test]
    fn invalid_time_range_is_rejected() {
        assert!(validate_time_range(Some(10), Some(10)).is_err());
        assert!(validate_time_range(Some(10), Some(11)).is_ok());
    }
}

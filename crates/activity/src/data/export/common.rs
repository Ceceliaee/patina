use crate::data::repositories::classification_settings::load_classification_snapshot;
use crate::domain::classification::ClassificationSnapshot;
use chrono::{DateTime, Datelike, Timelike};
use sqlx::{Pool, Row, Sqlite};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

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
        let end = row.end_time.unwrap_or_else(|| {
            crate::domain::tracking::resolve_interrupted_session_end(
                row.start_time,
                Some(row.observed_until),
                filter.effective_now_ms,
            )
        });
        row.end_time = Some(end.min(filter.effective_now_ms).max(row.start_time));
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

pub(super) fn unique_temp_path(
    output_path: &str,
    extension: &str,
) -> Result<tempfile::TempPath, String> {
    let output = Path::new(output_path);
    let directory = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if output.file_name().is_none() {
        return Err("output path must include a file name".into());
    }
    // The stage is private to this attempt. Dropping a cancelled future must clean it up too.
    tempfile::Builder::new()
        .prefix(".patina-export-")
        .suffix(&format!(".{extension}"))
        .tempfile_in(directory)
        .map(|file| file.into_temp_path())
        .map_err(|e| format!("failed to create export stage: {e}"))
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

pub(super) struct PortableRows {
    pub(super) sessions: Vec<SessionRow>,
    pub(super) web: Vec<WebRow>,
    pub(super) anonymous: Vec<AnonymousExportRow>,
    pub(super) counts: super::write::ExportCounts,
}

// A portable interval must stand on its own after recording has stopped.
// Never extend an unfinished row to the export clock or update the live source.
pub(super) async fn portable_rows(
    pool: &Pool<Sqlite>,
    filter: ExportTimeFilter,
    classification: &ExportClassification,
    fields: &[&str],
) -> Result<PortableRows, String> {
    let sample = crate::data::repositories::tracker_settings::load_tracker_timestamp(
        pool,
        crate::engine::tracking::ports::TRACKER_LAST_SUCCESSFUL_SAMPLE_KEY,
    )
    .await
    .map_err(|e| e.to_string())?;
    let mut sessions = load_sessions(pool, filter, classification, fields).await?;
    let mut web = load_web_activity(pool, filter, classification, fields).await?;
    let mut anonymous = crate::data::repositories::anonymous_activity::export_candidates(
        pool,
        filter.start_time.unwrap_or(i64::MIN),
        filter.end_time.unwrap_or(i64::MAX),
        filter.effective_now_ms,
    )
    .await
    .map_err(|error| format!("failed to read anonymous export activity: {error}"))?;
    let candidates = sessions.len() + web.len() + anonymous.len();
    let resolve = |start: i64, end: Option<i64>, observed| {
        let finish = end.unwrap_or_else(|| {
            crate::domain::tracking::resolve_interrupted_session_end(
                start,
                observed,
                filter.effective_now_ms,
            )
        });
        if finish <= start || filter.start_time.is_some_and(|from| finish <= from) {
            return None;
        }
        Some((finish, finish.checked_sub(start)?))
    };
    sessions.retain_mut(|r| {
        let Some((end, duration)) = resolve(r.start_time, r.end_time, sample) else {
            return false;
        };
        r.end_time = Some(end);
        r.duration = Some(duration);
        true
    });
    web.retain_mut(|r| {
        let Some((end, duration)) = resolve(r.start_time, r.end_time, Some(r.updated_at)) else {
            return false;
        };
        r.end_time = Some(end);
        r.duration = Some(duration);
        true
    });
    anonymous.retain_mut(|r| {
        let finish = r.end_time.map(|end| end.min(filter.effective_now_ms));
        let Some((end, _)) = resolve(r.start_time, finish, Some(r.observed_until)) else {
            return false;
        };
        r.end_time = Some(end);
        true
    });
    let written = (sessions.len() + web.len() + anonymous.len()) as u64;
    let excluded = candidates as u64 - written;
    Ok(PortableRows {
        sessions,
        web,
        anonymous,
        counts: super::write::ExportCounts { written, excluded },
    })
}

pub(super) async fn load_sessions(
    pool: &Pool<Sqlite>,
    filter: ExportTimeFilter,
    classification: &ExportClassification,
    fields: &[&str],
) -> Result<Vec<SessionRow>, String> {
    let (clause, params) = build_overlap_where_clause(filter);
    let titles = fields.contains(&"window_title");
    let title = if titles { "window_title" } else { "NULL" };
    let app_name = if fields.contains(&"app_name") || fields.contains(&"source_name") {
        "app_name"
    } else {
        "''"
    };
    let sql = format!(
        "SELECT * FROM (
            SELECT id, {app_name} AS app_name, exe_name, {title} AS window_title, start_time, end_time, duration,
                   COALESCE(continuity_group_start_time, start_time) AS continuity_group_start_time
            FROM sessions
            UNION ALL
            SELECT -e.id, {app_name}, e.exe_name, {title}, e.start_time, e.end_time,
                   e.duration, e.start_time
            FROM import_exact_sessions e JOIN import_batches b ON b.id = e.batch_id
            WHERE b.source_kind = 'patina-export'
        ) {clause} ORDER BY id ASC"
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for param in params {
        query = query.bind(param);
    }
    let mut sessions = query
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
        .fetch_all(pool)
        .await
        .map_err(|e| format!("failed to read sessions: {e}"))?;
    if filter.visible_only {
        let blocked: Vec<(String, String)> = if titles {
            sqlx::query_as("SELECT app,title FROM blocked_window_titles")
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?
        } else {
            Vec::new()
        };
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
    fields: &[&str],
) -> Result<Vec<WebRow>, String> {
    let (clause, params) = build_overlap_where_clause(filter);
    let source = if fields.contains(&"favicon_url") {
        "web_activity_with_favicons"
    } else {
        "web_activity_segments"
    };
    // Field names below are literal projections. External column names never enter SQL.
    let optional = |field, column| {
        if fields.contains(&field) {
            column
        } else {
            "NULL"
        }
    };
    let url = optional("url", "url");
    let title = optional("page_title", "title");
    let icon = optional("favicon_url", "favicon_url");
    let sql = format!(
        "SELECT id, browser_client_id, browser_kind, browser_exe_name, domain,
                normalized_domain, {url} AS url, {title} AS title, {icon} AS favicon_url, start_time, end_time,
                duration, source, created_at, updated_at
         FROM {source} {clause} ORDER BY id ASC"
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for param in params {
        query = query.bind(param);
    }
    // Decode while SQLx advances the cursor. Keeping both SqliteRows and
    // owned records until the end duplicates all selected image payloads.
    let mut rows = query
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
        .fetch_all(pool)
        .await
        .map_err(|e| format!("failed to read web activity: {e}"))?;
    if filter.visible_only {
        rows.retain(|row| classification.is_web_domain_enabled(&row.normalized_domain));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn narrow_rows_leave_wide_columns_unread_and_keep_order() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::open_database(&dir.path().join("data.db"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO sessions(app_name,exe_name,window_title,start_time,end_time,duration)
            VALUES('App','app.exe','Title',100,200,100)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,
            domain,normalized_domain,start_time,end_time,duration,created_at,updated_at,title,url)
            VALUES('id','edge','browser.exe','example.org','example.org',100,150,50,100,150,'Page','url'),
                  ('id','edge','browser.exe','example.org','example.org',150,200,50,150,200,'Page','url')")
            .execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO web_favicon_cache(normalized_domain, favicon_url, updated_at)
            VALUES('example.org',hex(zeroblob(2048)),200)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let filter = ExportTimeFilter {
            start_time: None,
            end_time: None,
            effective_now_ms: 500,
            visible_only: false,
        };
        let classification = load_export_classification(&pool).await.unwrap();
        let narrow = portable_rows(&pool, filter, &classification, &["duration_ms"])
            .await
            .unwrap();
        let full = portable_rows(&pool, filter, &classification, ALL_EXPORT_FIELDS)
            .await
            .unwrap();
        assert_eq!((narrow.counts.written, full.counts.written), (3, 3));
        assert!(narrow.sessions[0].window_title.is_none());
        assert_eq!(full.sessions[0].window_title.as_deref(), Some("Title"));
        for (row, reference) in narrow.web.iter().zip(&full.web) {
            assert_eq!((row.id, row.duration), (reference.id, reference.duration));
            assert!(row.title.is_none() && row.url.is_none() && row.favicon_url.is_none());
            assert_eq!(reference.favicon_url.as_ref().unwrap().len(), 4096);
            assert_eq!(reference.title.as_deref(), Some("Page"));
            assert_eq!(reference.url.as_deref(), Some("url"));
        }
        pool.close().await;
    }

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
    fn unpublished_stage_is_removed_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("report.csv");
        std::fs::write(&target, b"original").unwrap();
        let stage = unique_temp_path(target.to_str().unwrap(), "csv").unwrap();
        let path = stage.to_path_buf();
        std::fs::write(&stage, b"incomplete").unwrap();
        drop(stage);
        assert!(!path.exists());
        assert_eq!(std::fs::read(&target).unwrap(), b"original");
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

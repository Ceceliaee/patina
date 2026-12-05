use super::model::{
    CanonicalImportRecord, ImportRecordType, ImportRowError, ParsedCanonicalCsv, MAX_IMPORT_RECORDS,
};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use csv::StringRecord;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub(crate) struct CsvWeb {
    pub domain: String,
    pub normalized_domain: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub favicon: Option<String>,
    pub client: String,
    pub browser: String,
    pub exe: String,
    pub source: String,
    pub created: i64,
    pub updated: i64,
    pub category: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum ActivityKind {
    Web(Box<CsvWeb>),
    Anonymous { is_web: bool },
}

#[derive(Clone, Debug)]
pub(crate) struct CsvActivity {
    pub start: i64,
    pub end: i64,
    pub legacy_seconds: bool,
    pub kind: ActivityKind,
}

impl CsvActivity {
    pub(crate) fn fingerprint(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(self.start.to_le_bytes());
        hash.update(self.end.to_le_bytes());
        match &self.kind {
            ActivityKind::Anonymous { is_web } => hash.update([0, u8::from(*is_web)]),
            ActivityKind::Web(w) => {
                hash.update([1]);
                for field in [
                    w.client.as_str(),
                    w.browser.as_str(),
                    w.exe.as_str(),
                    w.normalized_domain.as_str(),
                    w.url.as_deref().unwrap_or(""),
                    w.title.as_deref().unwrap_or(""),
                ] {
                    hash.update((field.len() as u64).to_le_bytes());
                    hash.update(field.as_bytes());
                }
            }
        }
        format!("{:x}", hash.finalize())
    }
}

pub(super) fn parse(
    reader: csv::Reader<&[u8]>,
    headers: &StringRecord,
) -> Result<ParsedCanonicalCsv, String> {
    let columns: HashMap<_, _> = headers.iter().enumerate().map(|(i, h)| (h, i)).collect();
    if columns.len() != headers.len() {
        return Err("duplicate Patina export columns".into());
    }
    for field in ["record_type", "start_time"] {
        if !columns.contains_key(field) {
            return Err(format!("missing Patina export column: {field}"));
        }
    }
    if !columns.contains_key("duration_ms") && !columns.contains_key("end_time") {
        return Err("missing Patina export column: duration_ms or end_time".into());
    }
    let mut result = ParsedCanonicalCsv {
        desktop_export: true,
        ..Default::default()
    };
    for (index, row) in reader.into_records().enumerate() {
        if index >= MAX_IMPORT_RECORDS {
            return Err(format!(
                "Patina CSV exceeds the {MAX_IMPORT_RECORDS} record safety limit"
            ));
        }
        let line = index + 2;
        let record = row
            .map_err(|e| e.to_string())
            .and_then(|row| parse_record(&columns, &row, line, &mut result));
        if let Err(message) = record {
            result.errors.push(ImportRowError { line, message });
        }
    }
    Ok(result)
}

fn parse_record(
    columns: &HashMap<&str, usize>,
    row: &StringRecord,
    line: usize,
    result: &mut ParsedCanonicalCsv,
) -> Result<(), String> {
    let field = |key: &str| columns.get(key).and_then(|i| row.get(*i)).unwrap_or("");
    let (original_start, legacy) = timestamp(field("start_time"), "start_time")?;
    let text = |key: &str| {
        let raw = field(key);
        let value = raw
            .strip_prefix('\'')
            .filter(|v| {
                let unquoted = if legacy {
                    *v
                } else {
                    v.trim_start_matches('\'')
                };
                unquoted.trim_start().starts_with(['=', '+', '-', '@'])
            })
            .unwrap_or(raw);
        (!value.is_empty()).then(|| value.to_owned())
    };
    let (start, finish, duration) = interval(
        original_start,
        legacy,
        field("end_time"),
        field("duration_ms"),
    )?;
    let kind = match field("record_type") {
        "session" => {
            if legacy {
                result.legacy_app_lines.insert(line);
            }
            let exe_name = text("exe_name")
                .or_else(|| text("source_key"))
                .filter(|s| !s.trim().is_empty())
                .ok_or("session requires exe_name")?;
            result.records.push(CanonicalImportRecord {
                source_line: line,
                record_type: ImportRecordType::ExactSession,
                start_time_ms: start,
                end_time_ms: Some(finish),
                duration_ms: duration,
                exe_name: exe_name.trim().to_ascii_lowercase(),
                app_name: text("app_name").or_else(|| text("source_name")),
                title: text("window_title"),
                category: text("category"),
            });
            return Ok(());
        }
        "anonymous" | "anonymous_web" => ActivityKind::Anonymous {
            is_web: field("record_type") == "anonymous_web",
        },
        "web" => {
            let domain = text("domain")
                .or_else(|| text("normalized_domain"))
                .or_else(|| text("source_key"))
                .ok_or("web record requires domain or normalized_domain")?;
            let normalized_domain =
                text("normalized_domain").unwrap_or_else(|| domain.trim().to_ascii_lowercase());
            if normalized_domain.trim().is_empty() {
                return Err("empty web domain".into());
            }
            let time = |key: &str, fallback| {
                text(key)
                    .map(|s| timestamp(&s, key).map(|v| v.0))
                    .transpose()
                    .map(|v| v.unwrap_or(fallback))
            };
            ActivityKind::Web(Box::new(CsvWeb {
                domain,
                normalized_domain,
                url: text("url"),
                title: text("page_title"),
                favicon: text("favicon_url"),
                client: text("browser_client_id").unwrap_or_default(),
                browser: text("browser_kind").unwrap_or_default(),
                exe: text("browser_exe_name").unwrap_or_default(),
                source: text("web_source").unwrap_or_else(|| "patina-csv".into()),
                created: time("created_at", start)?,
                updated: time("updated_at", finish)?,
                category: text("category"),
            }))
        }
        _ => return Err("unsupported Patina export record_type".into()),
    };
    result.activity.push(CsvActivity {
        start,
        end: finish,
        legacy_seconds: legacy,
        kind,
    });
    Ok(())
}

fn interval(
    original_start: i64,
    legacy: bool,
    end_time: &str,
    duration_ms: &str,
) -> Result<(i64, i64, i64), String> {
    let end = Some(end_time)
        .filter(|value| !value.is_empty())
        .map(|s| timestamp(s, "end_time"))
        .transpose()?;
    let duration = Some(duration_ms)
        .filter(|value| !value.is_empty())
        .map(|s| s.parse::<i64>().map_err(|_| "invalid duration_ms"))
        .transpose()?;
    let duration = duration
        .or_else(|| end.map(|(end, _)| end - original_start))
        .ok_or("missing end_time or duration_ms")?;
    if duration <= 0 {
        return Err("duration_ms must be positive".into());
    }
    let start = match end {
        Some((end, true)) if legacy => original_start.max(end.saturating_sub(duration)),
        _ => original_start,
    };
    let finish = start
        .checked_add(duration)
        .filter(|t| DateTime::from_timestamp_millis(*t).is_some())
        .ok_or("time range exceeds supported dates")?;
    if let Some((end, rounded)) = end {
        if start - original_start >= 1000
            || (rounded && finish.div_euclid(1000) != end.div_euclid(1000))
            || (!rounded && finish != end)
        {
            return Err("duration_ms does not match start_time and end_time".into());
        }
    }
    Ok((start, finish, duration))
}

fn timestamp(value: &str, field: &str) -> Result<(i64, bool), String> {
    if let Ok(date) = DateTime::parse_from_rfc3339(value) {
        return Ok((date.timestamp_millis(), false));
    }
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S")
        .ok()
        .and_then(|t| Local.from_local_datetime(&t).single())
        .map(|t| (t.timestamp_millis(), true))
        .ok_or_else(|| {
            format!("invalid or ambiguous {field}; use an RFC 3339 timestamp with an offset")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::import::canonical_csv::parse_canonical_csv;

    #[test]
    fn legacy_exports_preserve_subsecond_durations_and_isolate_bad_rows() {
        let csv = concat!("\u{feff}page_title,record_type,start_time,duration_ms,exe_name,end_time,domain\r\n",
            ",session,2025-01-10 12:00:00,225,editor.exe,2025-01-10 12:00:01,\r\n",
            "'=formula,web,2025-01-10 12:00:01,75,,2025-01-10 12:00:01,example.org\r\n",
            "ignored,anonymous_web,2025-01-10 12:00:02,300,ignored.exe,2025-01-10 12:00:02,ignored.example\r\n",
            ",session,2025-01-10 12:00:03,,editor.exe,,\r\n",
            ",web,2025-01-10 12:00:03,4000,,2025-01-10 12:00:03,example.org\r\n");
        let parsed = parse_canonical_csv(csv.as_bytes()).unwrap();
        assert_eq!(
            parsed.errors.iter().map(|e| e.line).collect::<Vec<_>>(),
            [5, 6]
        );
        let app = &parsed.records[0];
        assert_eq!(app.start_time_ms.rem_euclid(1000), 775);
        assert_eq!(app.end_time_ms.unwrap() - app.start_time_ms, 225);
        assert_eq!(parsed.activity.len(), 2);
        let ActivityKind::Web(web) = &parsed.activity[0].kind else {
            panic!("expected web record")
        };
        assert_eq!(web.title.as_deref(), Some("=formula"));
        assert!(matches!(
            parsed.activity[1].kind,
            ActivityKind::Anonymous { is_web: true }
        ));
        assert_eq!(parsed.activity[1].end - parsed.activity[1].start, 300);
    }
}

use crate::data::import::model::{
    CanonicalImportRecord, ImportRecordType, ImportRowError, ParsedCanonicalCsv, MAX_IMPORT_RECORDS,
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
const REQUIRED_HEADERS: &[&str] = &[
    "record_type",
    "start_time",
    "end_time",
    "duration_ms",
    "exe_name",
    "app_name",
    "title",
    "category",
];

#[derive(Debug, Deserialize, Serialize)]
struct CanonicalCsvRow {
    record_type: ImportRecordType,
    start_time: String,
    end_time: String,
    duration_ms: String,
    exe_name: String,
    app_name: String,
    title: String,
    category: String,
}

pub fn parse_canonical_csv(bytes: &[u8]) -> Result<ParsedCanonicalCsv, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| "Patina CSV must be UTF-8 encoded".to_string())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(false)
        .from_reader(text.as_bytes());
    let headers = reader
        .headers()
        .map_err(|error| format!("failed to read Patina CSV header: {error}"))?
        .clone();
    if headers
        .iter()
        .all(|field| patina_activity_model::views::storage::ALL_EXPORT_FIELDS.contains(&field))
    {
        return super::desktop_csv::parse(reader, &headers);
    }
    validate_headers(&headers)?;

    let mut parsed = ParsedCanonicalCsv::default();
    for (index, result) in reader.deserialize::<CanonicalCsvRow>().enumerate() {
        let line = index + 2;
        if parsed.records.len() + parsed.errors.len() >= MAX_IMPORT_RECORDS {
            return Err(format!(
                "Patina CSV exceeds the {MAX_IMPORT_RECORDS} record safety limit"
            ));
        }
        match result {
            Ok(row) => match validate_row(line, row) {
                Ok(record) => parsed.records.push(record),
                Err(message) => parsed.errors.push(ImportRowError { line, message }),
            },
            Err(error) => parsed.errors.push(ImportRowError {
                line,
                message: format!("CSV row could not be parsed: {error}"),
            }),
        }
    }
    Ok(parsed)
}

pub fn encode_canonical_csv(records: &[CanonicalImportRecord]) -> Result<Vec<u8>, String> {
    let mut writer = csv::WriterBuilder::new()
        .has_headers(true)
        .from_writer(Vec::new());
    for record in records {
        writer
            .serialize(to_csv_row(record)?)
            .map_err(|error| format!("failed to encode Patina CSV row: {error}"))?;
    }
    let csv_bytes = writer
        .into_inner()
        .map_err(|error| format!("failed to finish Patina CSV: {error}"))?;
    let mut bytes = Vec::with_capacity(UTF8_BOM.len() + csv_bytes.len());
    bytes.extend_from_slice(UTF8_BOM);
    bytes.extend_from_slice(&csv_bytes);
    Ok(bytes)
}

pub fn write_canonical_csv_atomic(
    source_path: &Path,
    records: &[CanonicalImportRecord],
) -> Result<std::path::PathBuf, String> {
    let output_path = sibling_output_path(source_path)?;
    if output_path.exists() {
        return Err(format!(
            "output file already exists: {}",
            output_path.display()
        ));
    }
    let bytes = encode_canonical_csv(records)?;
    let parent = output_path
        .parent()
        .ok_or_else(|| "source file has no parent directory".to_string())?;
    let staged = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("failed to create temporary output: {error}"))?;
    write_staged_csv(staged, &output_path, &bytes)?;
    Ok(output_path)
}

fn write_staged_csv(
    mut staged: tempfile::NamedTempFile,
    output: &Path,
    bytes: &[u8],
) -> Result<(), String> {
    use std::io::{ErrorKind, Write};
    staged
        .write_all(bytes)
        .map_err(|error| format!("failed to write temporary output: {error}"))?;
    staged
        .as_file()
        .sync_all()
        .map_err(|error| format!("failed to flush temporary output: {error}"))?;
    staged.persist_noclobber(output).map_err(|error| {
        if error.error.kind() == ErrorKind::AlreadyExists {
            format!("output file already exists: {}", output.display())
        } else {
            format!("failed to publish Patina CSV: {}", error.error)
        }
    })?;
    Ok(())
}

fn validate_headers(headers: &csv::StringRecord) -> Result<(), String> {
    let actual = headers.iter().map(str::trim).collect::<Vec<_>>();
    if actual == REQUIRED_HEADERS {
        return Ok(());
    }
    Err(format!(
        "invalid Patina CSV columns; expected {}",
        REQUIRED_HEADERS.join(",")
    ))
}

fn validate_row(line: usize, row: CanonicalCsvRow) -> Result<CanonicalImportRecord, String> {
    let start_time_ms = parse_rfc3339(&row.start_time, "start_time")?;
    let duration_ms = row
        .duration_ms
        .trim()
        .parse::<i64>()
        .map_err(|_| "duration_ms must be an integer".to_string())?;
    if duration_ms <= 0 {
        return Err("duration_ms must be positive".to_string());
    }
    let end_time_ms = optional_text(&row.end_time)
        .map(|value| parse_rfc3339(&value, "end_time"))
        .transpose()?;

    match row.record_type {
        ImportRecordType::ExactSession => {
            let end = end_time_ms.ok_or_else(|| "exact_session requires end_time".to_string())?;
            if end <= start_time_ms {
                return Err("exact_session end_time must be after start_time".to_string());
            }
            let elapsed = end - start_time_ms;
            if elapsed.abs_diff(duration_ms) > 1_000 {
                return Err("exact_session duration_ms must match start_time/end_time".to_string());
            }
        }
        ImportRecordType::HourBucket => {
            if end_time_ms.is_some() {
                return Err("hour_bucket end_time must be empty".to_string());
            }
            if duration_ms > 3_600_000 {
                return Err("hour_bucket duration_ms cannot exceed one hour".to_string());
            }
            if optional_unprotected_text(&row.title).is_some() {
                return Err("hour_bucket title must be empty".to_string());
            }
        }
    }

    let exe_name = unprotect_spreadsheet_text(&row.exe_name)
        .trim()
        .to_ascii_lowercase();
    if exe_name.is_empty() || !exe_name.ends_with(".exe") {
        return Err("exe_name is required and must end with .exe".to_string());
    }

    Ok(CanonicalImportRecord {
        source_line: line,
        record_type: row.record_type,
        start_time_ms,
        end_time_ms,
        duration_ms,
        exe_name,
        app_name: optional_unprotected_text(&row.app_name),
        title: optional_unprotected_text(&row.title),
        category: optional_unprotected_text(&row.category),
    })
}

fn to_csv_row(record: &CanonicalImportRecord) -> Result<CanonicalCsvRow, String> {
    validate_record_for_output(record)?;
    Ok(CanonicalCsvRow {
        record_type: record.record_type,
        start_time: format_rfc3339(record.start_time_ms)?,
        end_time: record
            .end_time_ms
            .map(format_rfc3339)
            .transpose()?
            .unwrap_or_default(),
        duration_ms: record.duration_ms.to_string(),
        exe_name: protect_spreadsheet_text(&record.exe_name),
        app_name: protect_optional_text(record.app_name.as_deref()),
        title: protect_optional_text(record.title.as_deref()),
        category: protect_optional_text(record.category.as_deref()),
    })
}

fn validate_record_for_output(record: &CanonicalImportRecord) -> Result<(), String> {
    if record.duration_ms <= 0 {
        return Err("duration_ms must be positive".to_string());
    }
    if record.exe_name.trim().is_empty()
        || !record
            .exe_name
            .trim()
            .to_ascii_lowercase()
            .ends_with(".exe")
    {
        return Err("exe_name is required and must end with .exe".to_string());
    }
    match record.record_type {
        ImportRecordType::ExactSession => {
            let end = record
                .end_time_ms
                .ok_or_else(|| "exact_session requires end_time".to_string())?;
            if end <= record.start_time_ms
                || (end - record.start_time_ms).abs_diff(record.duration_ms) > 1_000
            {
                return Err("exact_session duration must match its time range".to_string());
            }
        }
        ImportRecordType::HourBucket => {
            if record.end_time_ms.is_some() || record.duration_ms > 3_600_000 {
                return Err(
                    "hour_bucket must have no end_time and cannot exceed one hour".to_string(),
                );
            }
            if record
                .title
                .as_deref()
                .is_some_and(|title| !title.trim().is_empty())
            {
                return Err("hour_bucket title must be empty".to_string());
            }
        }
    }
    Ok(())
}

fn parse_rfc3339(value: &str, field: &str) -> Result<i64, String> {
    DateTime::parse_from_rfc3339(value.trim())
        .map(|timestamp| timestamp.timestamp_millis())
        .map_err(|_| format!("{field} must be an RFC 3339 timestamp with an offset"))
}

fn format_rfc3339(timestamp_ms: i64) -> Result<String, String> {
    DateTime::<Utc>::from_timestamp_millis(timestamp_ms)
        .map(|timestamp| timestamp.to_rfc3339_opts(SecondsFormat::Millis, true))
        .ok_or_else(|| "timestamp is outside the supported range".to_string())
}

fn optional_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn optional_unprotected_text(value: &str) -> Option<String> {
    optional_text(&unprotect_spreadsheet_text(value))
}

fn protect_optional_text(value: Option<&str>) -> String {
    value.map(protect_spreadsheet_text).unwrap_or_default()
}

fn protect_spreadsheet_text(value: &str) -> String {
    if has_spreadsheet_formula_prefix(value) {
        format!("'{value}")
    } else if value
        .strip_prefix('\'')
        .is_some_and(has_spreadsheet_formula_prefix)
    {
        // Readers remove a formula guard before trimming field whitespace. A space
        // keeps a user's literal apostrophe distinct from that guard in older readers too.
        format!(" {value}")
    } else {
        value.to_string()
    }
}

fn unprotect_spreadsheet_text(value: &str) -> String {
    if value.starts_with('\'') && has_spreadsheet_formula_prefix(&value[1..]) {
        value[1..].to_string()
    } else {
        value.to_string()
    }
}

fn has_spreadsheet_formula_prefix(value: &str) -> bool {
    matches!(
        value
            .trim_start_matches([' ', '\t', '\r', '\n'])
            .as_bytes()
            .first(),
        Some(b'=' | b'+' | b'-' | b'@')
    )
}

fn sibling_output_path(source_path: &Path) -> Result<std::path::PathBuf, String> {
    if !source_path.is_file() {
        return Err("source path must be a regular file".to_string());
    }
    let parent = source_path
        .parent()
        .ok_or_else(|| "source file has no parent directory".to_string())?;
    let stem = source_path
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "source file name is not valid UTF-8".to_string())?;
    Ok(parent.join(format!("{stem}.patina.csv")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact_record() -> CanonicalImportRecord {
        CanonicalImportRecord {
            source_line: 2,
            record_type: ImportRecordType::ExactSession,
            start_time_ms: 1_767_268_800_000,
            end_time_ms: Some(1_767_268_860_000),
            duration_ms: 60_000,
            exe_name: "code.exe".to_string(),
            app_name: Some("Visual Studio Code".to_string()),
            title: Some("  =SUM(A1:A2)".to_string()),
            category: Some("开发".to_string()),
        }
    }

    #[test]
    fn canonical_csv_round_trips_exact_and_hour_records() {
        let mut bucket = exact_record();
        bucket.record_type = ImportRecordType::HourBucket;
        bucket.end_time_ms = None;
        bucket.title = None;
        let bytes = encode_canonical_csv(&[exact_record(), bucket.clone()]).unwrap();
        assert!(bytes.starts_with(UTF8_BOM));
        let text = String::from_utf8(bytes.clone()).unwrap();
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        assert_eq!(
            text.lines().next(),
            Some("record_type,start_time,end_time,duration_ms,exe_name,app_name,title,category")
        );
        assert!(!text.contains("patina_version"));
        assert!(!text.lines().next().unwrap().contains("path"));
        assert!(!text.lines().next().unwrap().contains("source"));
        assert!(text.contains("'  =SUM(A1:A2)"));

        let parsed = parse_canonical_csv(&bytes).unwrap();
        assert!(parsed.errors.is_empty());
        assert_eq!(parsed.records.len(), 2);
        assert_eq!(parsed.records[0].title.as_deref(), Some("=SUM(A1:A2)"));
        assert_eq!(parsed.records[1].record_type, ImportRecordType::HourBucket);
        assert_eq!(parsed.records[1].end_time_ms, None);
    }

    #[test]
    fn rejects_missing_exact_end_and_hour_bucket_end() {
        let text = "record_type,start_time,end_time,duration_ms,exe_name,app_name,title,category\nexact_session,2026-01-01T00:00:00Z,,60000,a.exe,,,\nhour_bucket,2026-01-01T01:00:00Z,2026-01-01T01:01:00Z,60000,b.exe,,,";
        let parsed = parse_canonical_csv(text.as_bytes()).unwrap();
        assert!(parsed.records.is_empty());
        assert_eq!(parsed.errors.len(), 2);
    }

    #[test]
    fn csv_preserves_literal_apostrophes_and_spreadsheet_prefixes() {
        for prefix in ["=", "+", "-", "@"] {
            for leading in ["", "'", "''", "'  ", "  '"] {
                let text = format!("{leading}{prefix}项目, \"报价\"\n二");
                let mut exact = exact_record();
                exact.title = Some(text.clone());
                exact.app_name = Some(text.clone());
                exact.category = Some(text.clone());
                let bytes = encode_canonical_csv(&[exact]).unwrap();
                assert!(bytes.starts_with(UTF8_BOM));
                let mut csv = csv::Reader::from_reader(&bytes[UTF8_BOM.len()..]);
                let row = csv.records().next().unwrap().unwrap();
                for index in [5, 6, 7] {
                    assert!(!has_spreadsheet_formula_prefix(&row[index]));
                }
                let parsed = parse_canonical_csv(&bytes).unwrap();
                assert!(parsed.errors.is_empty());
                let [record] = parsed.records.as_slice() else {
                    panic!("one exact record expected")
                };
                for actual in [&record.title, &record.app_name, &record.category] {
                    assert_eq!(actual.as_deref(), Some(text.trim()));
                }
            }
        }
    }

    #[test]
    fn rejects_non_executable_identity() {
        let text = "record_type,start_time,end_time,duration_ms,exe_name,app_name,title,category\nhour_bucket,2026-01-01T00:00:00Z,,60000,Chrome,,,";
        let parsed = parse_canonical_csv(text.as_bytes()).unwrap();
        assert!(parsed.records.is_empty());
        assert!(parsed.errors[0].message.contains("must end with .exe"));
    }

    #[test]
    fn rejects_the_removed_per_row_version_column() {
        let text = "patina_version,record_type,start_time,end_time,duration_ms,exe_name,app_name,title,category\n1,hour_bucket,2026-01-01T00:00:00Z,,60000,code.exe,,,";
        let error = parse_canonical_csv(text.as_bytes()).unwrap_err();
        assert!(error.contains("invalid Patina CSV columns"));
        assert!(!error.contains("patina_version"));
    }

    #[test]
    fn rejects_the_removed_path_and_source_columns() {
        let text = "record_type,start_time,end_time,duration_ms,exe_name,app_name,title,path,category,source\nhour_bucket,2026-01-01T00:00:00Z,,60000,code.exe,,,,,";
        let error = parse_canonical_csv(text.as_bytes()).unwrap_err();
        assert!(error.contains("invalid Patina CSV columns"));
        assert!(error.contains("title,category"));
    }

    #[test]
    fn rejects_hour_bucket_title_when_parsing_and_encoding() {
        let mut bucket = exact_record();
        bucket.record_type = ImportRecordType::HourBucket;
        bucket.end_time_ms = None;
        for title in ["", "  ", "Project", "标题", "  =SUM(1)", "多行\n内容"] {
            for duration in [1, 60_000, 3_600_000] {
                bucket.title = Some(title.into());
                bucket.duration_ms = duration;
                let mut raw = csv::Writer::from_writer(Vec::new());
                raw.write_record(REQUIRED_HEADERS).unwrap();
                raw.write_record([
                    "hour_bucket",
                    "2026-01-01T00:00:00Z",
                    "",
                    &duration.to_string(),
                    "code.exe",
                    "Code",
                    title,
                    "Development",
                ])
                .unwrap();
                let parsed = parse_canonical_csv(&raw.into_inner().unwrap()).unwrap();
                let encoded = encode_canonical_csv(std::slice::from_ref(&bucket));
                if title.trim().is_empty() {
                    assert!(parsed.errors.is_empty());
                    assert_eq!(parsed.records.len(), 1);
                    assert!(parsed.records[0].title.is_none());
                    assert!(encoded.is_ok());
                } else {
                    assert!(parsed.records.is_empty());
                    assert_eq!(parsed.errors.len(), 1);
                    assert!(parsed.errors[0]
                        .message
                        .contains("hour_bucket title must be empty"));
                    assert!(encoded
                        .unwrap_err()
                        .contains("hour_bucket title must be empty"));
                }
            }
        }
    }

    #[test]
    fn concurrent_csv_publishers_preserve_one_complete_output() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("converted.patina.csv");
        let staged = [
            tempfile::NamedTempFile::new_in(dir.path()).unwrap(),
            tempfile::NamedTempFile::new_in(dir.path()).unwrap(),
        ];
        let start = std::sync::Barrier::new(2);
        let results = std::thread::scope(|threads| {
            let handles: Vec<_> = staged
                .into_iter()
                .zip([b"first", b"other"])
                .map(|(file, bytes)| {
                    let (start, target) = (&start, &target);
                    threads.spawn(move || {
                        start.wait();
                        write_staged_csv(file, target, bytes)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert!(results
            .iter()
            .find_map(|r| r.as_ref().err())
            .unwrap()
            .contains("already exists"));
        let expected = if results[0].is_ok() {
            b"first"
        } else {
            b"other"
        };
        assert_eq!(std::fs::read(target).unwrap(), expected);
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }

    #[tokio::test]
    async fn tai_and_taix_conversion_round_trip_and_keep_existing_output() {
        use crate::data::import::destructure::destructure_external_file;
        use sqlx::Executor;
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("hours.csv");
        let db = dir.path().join("hours.db");
        std::fs::write(
            &csv,
            "时段,应用,时长,描述,分类\n01/15/2026 09:00:00,Editor,60,Editor,办公\n",
        )
        .unwrap();
        let pool = crate::data::sqlite_pool::open_single_connection_sqlite_pool(&db, true)
            .await
            .unwrap();
        pool.execute(
            "CREATE TABLE AppModels(ID INTEGER PRIMARY KEY,Name TEXT);
            CREATE TABLE Hours(AppModelID INTEGER,DataTime TEXT,Duration INTEGER);
            INSERT INTO AppModels VALUES(1,'Music.exe');
            INSERT INTO Hours VALUES(1,'2026-01-15 10:00:00',30000);",
        )
        .await
        .unwrap();
        pool.close().await;
        let csv_before = std::fs::read(&csv).unwrap();
        let db_before = std::fs::read(&db).unwrap();
        for (first, second, exe, duration) in [
            (&csv, &db, "editor.exe", 60_000),
            (&db, &csv, "music.exe", 30_000),
        ] {
            let report = destructure_external_file(first.to_string_lossy().into_owned())
                .await
                .unwrap();
            assert_eq!(report.records_written, 1);
            let bytes = std::fs::read(&report.output_path).unwrap();
            let parsed = parse_canonical_csv(&bytes).unwrap();
            assert!(parsed.errors.is_empty());
            assert_eq!(parsed.records.len(), 1);
            assert_eq!(
                (
                    parsed.records[0].exe_name.as_str(),
                    parsed.records[0].duration_ms
                ),
                (exe, duration)
            );
            assert!(
                destructure_external_file(second.to_string_lossy().into_owned())
                    .await
                    .unwrap_err()
                    .contains("already exists")
            );
            assert_eq!(std::fs::read(&report.output_path).unwrap(), bytes);
            std::fs::remove_file(&report.output_path).unwrap();
        }
        assert_eq!(std::fs::read(csv).unwrap(), csv_before);
        assert_eq!(std::fs::read(db).unwrap(), db_before);
    }

    #[test]
    fn csv_write_failure_discards_only_its_own_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.csv");
        let other = dir.path().join("other.tmp");
        std::fs::write(&other, b"keep").unwrap();
        let staged = tempfile::NamedTempFile::new_in(dir.path())
            .unwrap()
            .into_temp_path();
        let read_only = std::fs::File::open(&staged).unwrap();
        let file = tempfile::NamedTempFile::from_parts(read_only, staged);
        assert!(write_staged_csv(file, &target, b"new")
            .unwrap_err()
            .contains("failed to write"));
        assert!(!target.exists());
        assert_eq!(std::fs::read(other).unwrap(), b"keep");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    fn atomic_writer_preserves_source_and_refuses_existing_output() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("patina-import-writer-{nonce}"));
        std::fs::create_dir(&directory).unwrap();
        let source_path = directory.join("tai.csv");
        let source_bytes = b"source data stays unchanged";
        std::fs::write(&source_path, source_bytes).unwrap();

        let output_path = write_canonical_csv_atomic(&source_path, &[exact_record()]).unwrap();
        assert_eq!(std::fs::read(&source_path).unwrap(), source_bytes);
        assert!(output_path.is_file());
        assert!(std::fs::read(&output_path).unwrap().starts_with(UTF8_BOM));
        let error = write_canonical_csv_atomic(&source_path, &[exact_record()]).unwrap_err();
        assert!(error.contains("already exists"));
        assert_eq!(std::fs::read(&source_path).unwrap(), source_bytes);

        std::fs::remove_file(output_path).unwrap();
        std::fs::remove_file(source_path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}

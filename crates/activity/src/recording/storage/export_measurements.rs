use super::{RecordingSignals, StorageOperations, StorageReply, StorageRequest};
use crate::{ExportDataRequest, ALL_EXPORT_FIELDS};
use patina_windows_integration::windows::resource::current_process_private_bytes;
use std::time::{Duration, Instant};

/// One scenario per process keeps allocator retention from skewing the next sample.
/// A database write probe uses the same pool but does not simulate foreground input.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "large synthetic export; run one scenario per process with PATINA_EXPORT_ROWS, PATINA_EXPORT_ICON_BYTES, PATINA_EXPORT_FIELDS and PATINA_EXPORT_FORMAT"]
async fn measure_export_contention() -> Result<(), Box<dyn std::error::Error>> {
    let option = |key, default: &str| std::env::var(key).unwrap_or_else(|_| default.into());
    let rows: i64 = option("PATINA_EXPORT_ROWS", "10000").parse()?;
    let icon_bytes: i64 = option("PATINA_EXPORT_ICON_BYTES", "0").parse()?;
    let format = option("PATINA_EXPORT_FORMAT", "csv");
    let fields = option("PATINA_EXPORT_FIELDS", "duration_ms");
    assert!(matches!(rows, 10_000 | 100_000));
    assert!((0..=8192).contains(&icon_bytes));
    assert!(matches!(
        format.as_str(),
        "csv" | "sqlite" | "parquet" | "markdown"
    ));
    let columns = match fields.as_str() {
        "duration_ms" => vec!["duration_ms".to_owned()],
        "all" => ALL_EXPORT_FIELDS.iter().map(|s| (*s).to_owned()).collect(),
        _ => panic!("choose duration_ms or all"),
    };

    let dir = tempfile::tempdir()?;
    let profile = dir.path().join("profile");
    let outputs = dir.path().join("exports");
    std::fs::create_dir(&profile)?;
    std::fs::create_dir(&outputs)?;
    let file = profile.join("patina.db");
    let pool = crate::open_database(&file).await?;
    sqlx::query(
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?)
        INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,
            domain,normalized_domain,start_time,end_time,duration,created_at,updated_at,title,url)
        SELECT 'browser','edge','browser.exe','example.org','example.org',1000*i,1000*i+900,
            900,1000*i,1000*i+900,'Page','https://example.org/' FROM n",
    )
    .bind(rows)
    .execute(&pool)
    .await?;
    if icon_bytes > 0 {
        sqlx::query(
            "INSERT INTO web_favicon_cache(normalized_domain,favicon_url,updated_at)
            VALUES('example.org',hex(zeroblob(?)),1)",
        )
        .bind(icon_bytes / 2)
        .execute(&pool)
        .await?;
    }
    let storage = StorageOperations::new(
        &profile,
        &file,
        pool.clone(),
        RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    );
    let request = StorageRequest::Export(ExportDataRequest {
        format: format.clone(),
        output_path: outputs.join("result").to_string_lossy().into_owned(),
        start_time: None,
        end_time: None,
        selected_fields: Some(columns),
    });
    let export = storage.clone();
    let begin = Instant::now();
    let task = tokio::spawn(async move {
        let result = export.request(request).await;
        (begin.elapsed(), result)
    });
    while storage.storage.operation.try_lock().is_ok() && !task.is_finished() {
        tokio::task::yield_now().await;
    }
    let queued = tokio::spawn(async move {
        let start = Instant::now();
        storage.request(StorageRequest::Batches).await.unwrap();
        start.elapsed()
    });
    let mut peak = 0;
    let mut samples = 0;
    let mut worst_gap = Duration::ZERO;
    let mut last = begin;
    let mut first_output = None;
    loop {
        if first_output.is_none() {
            for entry in std::fs::read_dir(&outputs)? {
                // First observed nonempty output buffer, not an unbuffered row time.
                if entry?.metadata().is_ok_and(|m| m.len() > 0) {
                    first_output = Some(begin.elapsed());
                }
            }
        }
        let current = current_process_private_bytes().ok_or("memory counters unavailable")?;
        peak = peak.max(current);
        if task.is_finished() {
            break;
        }
        sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES('sample_probe',?)")
            .bind(samples)
            .execute(&pool)
            .await?;
        samples += 1;
        worst_gap = worst_gap.max(last.elapsed());
        last = Instant::now();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (elapsed, result) = task.await?;
    assert!(matches!(result?,StorageReply::ExportCount(n) if n == rows as u64));
    let wait = queued.await?;
    let first_row = crate::data::export::csv_exporter::FIRST_ROW
        .get()
        .and_then(|at| at.checked_duration_since(begin));
    eprintln!("rows={rows} format={format} fields={fields} icon_bytes={icon_bytes} private_peak={peak} first_row={first_row:?} first_buffer={first_output:?} elapsed={elapsed:?} queued={wait:?} write_samples={samples} worst_gap={worst_gap:?}");
    pool.close().await;
    Ok(())
}

use crate::data::import::desktop_csv::{ActivityKind, CsvActivity, CsvWeb};
use crate::data::import::model::CanonicalImportRecord;
use sqlx::{Row, SqliteConnection};

fn time_bounds(start: i64, legacy: bool) -> (i64, i64) {
    if legacy {
        let floor = start.div_euclid(1000) * 1000;
        (floor, floor + 999)
    } else {
        (start, start)
    }
}

pub(crate) async fn native_session_exists(
    db: &mut SqliteConnection,
    app: &CanonicalImportRecord,
    legacy: bool,
) -> Result<bool, sqlx::Error> {
    native_exact_exists(
        db,
        app.start_time_ms,
        app.duration_ms,
        &app.exe_name,
        app.title.as_deref().unwrap_or(""),
        legacy,
    )
    .await
}

pub(crate) async fn native_exact_exists(
    db: &mut SqliteConnection,
    start: i64,
    duration: i64,
    exe: &str,
    title: &str,
    legacy: bool,
) -> Result<bool, sqlx::Error> {
    let (lo, hi) = time_bounds(start, legacy);
    // An active native row has no stored duration. Match a portable snapshot
    // only at its exact start and observed end, never a rounded/overlapping row.
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE start_time BETWEEN ?1 AND ?2
        AND lower(exe_name)=?4 AND coalesce(window_title,'')=?5
        AND (duration=?3 OR (?6 AND end_time IS NULL
            AND (SELECT value FROM settings WHERE key=?7)=CAST(start_time+?3 AS TEXT))))",
    )
    .bind(lo)
    .bind(hi)
    .bind(duration)
    .bind(exe)
    .bind(title)
    .bind(!legacy)
    .bind(crate::engine::tracking::ports::TRACKER_LAST_SUCCESSFUL_SAMPLE_KEY)
    .fetch_one(db)
    .await
}

pub(crate) async fn exists(
    db: &mut SqliteConnection,
    record: &CsvActivity,
    desktop_export: bool,
) -> Result<bool, sqlx::Error> {
    let (lo, hi) = time_bounds(record.start, record.legacy_seconds);
    let duration = record.end - record.start;
    let match_open = desktop_export && !record.legacy_seconds;
    match &record.kind {
        ActivityKind::Web(w) => sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM web_activity_segments WHERE
            normalized_domain=?1 AND start_time BETWEEN ?2 AND ?3
            AND (duration=?4 OR (?10 AND end_time IS NULL AND updated_at=start_time+?4))
            AND (?5 IS NULL OR url IS NULL OR url=?5) AND (?6 IS NULL OR title IS NULL OR title=?6)
            AND (?7='' OR browser_client_id='' OR browser_client_id=?7)
            AND (?8='' OR browser_kind='' OR browser_kind=?8)
            AND (?9='' OR browser_exe_name='' OR browser_exe_name=?9 COLLATE NOCASE))")
            .bind(&w.normalized_domain).bind(lo).bind(hi).bind(duration).bind(&w.url).bind(&w.title)
            .bind(&w.client).bind(&w.browser).bind(&w.exe).bind(match_open).fetch_one(db).await,
        ActivityKind::Anonymous { is_web } => sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM anonymous_activity WHERE
            coalesce(end_time,observed_until) BETWEEN ? AND ? AND coalesce(end_time,observed_until)-start_time=?
            AND is_web=? AND (end_time IS NOT NULL OR ?))")
            .bind(lo+duration).bind(hi+duration).bind(duration).bind(is_web).bind(match_open).fetch_one(db).await,
    }
}

pub(crate) enum FaviconPolicy {
    LatestObservation,
    KeepDestination,
}

pub(crate) async fn insert(
    db: &mut SqliteConnection,
    batch: &str,
    record: &CsvActivity,
    fingerprint: &str,
    icons: FaviconPolicy,
) -> Result<(), sqlx::Error> {
    let (web, anonymous) = match &record.kind {
        ActivityKind::Web(w) => {
            let id = sqlx::query("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,
                normalized_domain,url,title,favicon_url,start_time,end_time,duration,source,created_at,updated_at)
                VALUES(?,?,?,?,?,?,?,NULL,?,?,?,?,?,?)")
                .bind(&w.client).bind(&w.browser).bind(&w.exe).bind(&w.domain).bind(&w.normalized_domain)
                .bind(&w.url).bind(&w.title).bind(record.start).bind(record.end)
                .bind(record.end-record.start).bind(&w.source).bind(w.created).bind(w.updated)
                .execute(&mut *db).await?.last_insert_rowid();
            use super::super::web_activity::{
                insert_missing_favicon_cache_tx, upsert_favicon_cache_tx,
            };
            match icons {
                FaviconPolicy::LatestObservation => {
                    upsert_favicon_cache_tx(
                        db,
                        &w.normalized_domain,
                        w.favicon.as_deref(),
                        w.updated,
                    )
                    .await?
                }
                FaviconPolicy::KeepDestination => {
                    insert_missing_favicon_cache_tx(
                        db,
                        &w.normalized_domain,
                        w.favicon.as_deref(),
                        w.updated,
                    )
                    .await?
                }
            }
            (Some(id), None)
        }
        ActivityKind::Anonymous { is_web } => {
            let id = format!("csv-{fingerprint}");
            sqlx::query("INSERT INTO anonymous_activity(id,start_time,end_time,observed_until,is_web) VALUES(?,?,?,?,?)")
                .bind(&id).bind(record.start).bind(record.end).bind(record.end).bind(is_web).execute(&mut *db).await?;
            (None, Some(id))
        }
    };
    sqlx::query(
        "INSERT INTO import_csv_activity(fingerprint,batch_id,web_id,anonymous_id) VALUES(?,?,?,?)",
    )
    .bind(fingerprint)
    .bind(batch)
    .bind(web)
    .bind(anonymous)
    .execute(db)
    .await?;
    Ok(())
}

pub(crate) async fn for_backup(
    pool: &sqlx::SqlitePool,
) -> Result<Vec<(String, String, CsvActivity)>, sqlx::Error> {
    let rows = sqlx::query("SELECT m.batch_id,m.fingerprint,w.*,a.start_time AS anon_start,a.end_time AS anon_end,a.is_web
        FROM import_csv_activity m LEFT JOIN web_activity_segments w ON w.id=m.web_id
        LEFT JOIN anonymous_activity a ON a.id=m.anonymous_id ORDER BY m.batch_id,m.fingerprint").fetch_all(pool).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let (start, end, kind) = if let Some(is_web) = r.get::<Option<bool>, _>("is_web") {
                (
                    r.get("anon_start"),
                    r.get("anon_end"),
                    ActivityKind::Anonymous { is_web },
                )
            } else {
                (
                    r.get("start_time"),
                    r.get("end_time"),
                    ActivityKind::Web(Box::new(CsvWeb {
                        domain: r.get("domain"),
                        normalized_domain: r.get("normalized_domain"),
                        url: r.get("url"),
                        title: r.get("title"),
                        favicon: r.get("favicon_url"),
                        client: r.get("browser_client_id"),
                        browser: r.get("browser_kind"),
                        exe: r.get("browser_exe_name"),
                        source: r.get("source"),
                        created: r.get("created_at"),
                        updated: r.get("updated_at"),
                        category: None,
                    })),
                )
            };
            (
                r.get("batch_id"),
                r.get("fingerprint"),
                CsvActivity {
                    start,
                    end,
                    kind,
                    legacy_seconds: false,
                },
            )
        })
        .collect())
}

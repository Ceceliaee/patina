use super::*;
use patina_activity::{
    open_database, ActivityQueries, Locale, RecordingSignals, StorageOperations,
};
use sqlx::SqlitePool;
use std::path::Path;

const START: i64 = 1_704_085_200_000;
const MINUTE: i64 = 60_000;

pub(super) fn operations(profile: &Path, path: &Path, pool: &SqlitePool) -> StorageOperations {
    StorageOperations::new(
        profile,
        path,
        pool.clone(),
        RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    )
}

#[tokio::test]
async fn history_cleanup_removes_only_expired_sessions_and_their_title_samples() -> Result<(), Error>
{
    let now = chrono::Utc::now().timestamp_millis();
    let day = 86_400_000;
    for days in [7, 15, 30, 60, 90, 180] {
        let profile = tempfile::tempdir()?;
        let path = profile.path().join("patina.db");
        let pool = open_database(&path).await?;
        let cutoff = now - i64::from(days) * day;
        for (title, start) in [("expired", cutoff - day), ("retained", cutoff + day)] {
            let session = sqlx::query(
                "INSERT INTO sessions(app_name,exe_name,window_title,start_time,end_time,duration)
                 VALUES('Editor','editor.exe',?1,?2,?2+60000,60000)",
            )
            .bind(title)
            .bind(start)
            .execute(&pool)
            .await?
            .last_insert_rowid();
            sqlx::query(
                "INSERT INTO session_title_samples(session_id,title,start_time,end_time)
                 VALUES(?1,?2,?3,?3+60000)",
            )
            .bind(session)
            .bind(title)
            .bind(start)
            .execute(&pool)
            .await?;
        }
        let storage = operations(profile.path(), &path, &pool);
        for _ in 0..2 {
            storage.request(R::Cleanup(days)).await?;
        }
        pool.close().await;
        let reopened = open_database(&path).await?;
        for sql in [
            "SELECT window_title FROM sessions",
            "SELECT title FROM session_title_samples",
        ] {
            let titles: Vec<String> = sqlx::query_scalar(sql).fetch_all(&reopened).await?;
            assert_eq!(titles, ["retained"], "{days} days: {sql}");
        }
        let report = ActivityQueries::new(reopened.clone())
            .title_usage(Some((cutoff - day, cutoff + day)), Locale::EnUs, Some(now))
            .await?;
        let titles: Vec<_> = report
            .rows
            .iter()
            .map(|r| (r.title.as_str(), r.duration))
            .collect();
        assert_eq!(titles, [("retained", 60_000)], "{days} days");
        reopened.close().await;
    }
    Ok(())
}

async fn assert_title_evidence(pool: &SqlitePool) -> Result<(), Error> {
    let queries = ActivityQueries::new(pool.clone());
    let locale = Locale::EnUs;
    let ranking = queries
        .title_usage(Some((START, START)), locale, None)
        .await?;
    let mut ranked: Vec<_> = ranking
        .rows
        .iter()
        .map(|r| (r.title.as_str(), r.duration))
        .collect();
    ranked.sort_unstable();
    assert_eq!(
        ranked,
        [
            ("Explicit import", 10 * MINUTE),
            ("Full sample", 10 * MINUTE),
            ("Partial sample", 3 * MINUTE)
        ]
    );
    let history = queries
        .history_source(START, None, true, false, locale, None)
        .await?;
    assert_eq!(history.apps.len(), 4);
    assert!(history
        .apps
        .iter()
        .all(|(_, _, duration)| *duration == 10 * MINUTE));
    let mut details: Vec<_> = history
        .records
        .iter()
        .flat_map(|r| &r.titles)
        .map(|(start, end, title, _)| (title.as_str(), *start - START, *end - START))
        .collect();
    details.sort_unstable();
    let mut expanded = Vec::new();
    for row in &ranking.rows {
        let intervals = queries
            .title_intervals(Some((START, START)), &row.app, &row.title, locale, None)
            .await?;
        assert!(row.intervals_hash.is_some() && row.matches_intervals(&intervals));
        for interval in intervals {
            expanded.push((
                row.title.as_str(),
                interval.start - START,
                interval.end - START,
            ));
        }
    }
    expanded.sort_unstable();
    assert_eq!(expanded, details);
    assert_eq!(
        details,
        [
            ("Explicit import", 30 * MINUTE, 40 * MINUTE),
            ("Full sample", 20 * MINUTE, 30 * MINUTE),
            ("Partial sample", 12 * MINUTE, 15 * MINUTE),
        ]
    );
    let tail: (String, i64, i64) = sqlx::query_as(
        "SELECT window_title, duration, (SELECT COUNT(*) FROM session_title_samples WHERE session_id=sessions.id)
         FROM sessions WHERE exe_name='tail.exe'",
    ).fetch_one(pool).await?;
    assert_eq!(tail, ("Last observation".into(), 10 * MINUTE, 0));
    Ok(())
}

#[tokio::test]
async fn observed_title_intervals_survive_reopen_and_historical_snapshot_restore(
) -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let profile = root.path();
    let path = profile.join("patina.db");
    let historical = include_bytes!("../../../../test-support/fixtures/patina-1.10.0.zip");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(historical))?;
    let mut file = fs::File::create(&path)?;
    std::io::copy(&mut archive.by_name("database/patina.db")?, &mut file)?;
    drop(file);
    let db = patina_storage::sqlite_pool::open_single_connection_sqlite_pool(&path, false).await?;
    for (index, (exe, tail)) in [
        ("tail.exe", "Last observation"),
        ("partial.exe", "Last partial observation"),
        ("full.exe", "Full sample"),
    ]
    .into_iter()
    .enumerate()
    {
        let start = START + (index as i64) * 10 * MINUTE;
        sqlx::query("INSERT INTO sessions(exe_name,app_name,start_time,end_time,duration,window_title) VALUES(?1,?1,?2,?2+600000,600000,?3)")
            .bind(exe).bind(start).bind(tail).execute(&db).await?;
    }
    sqlx::query("INSERT INTO session_title_samples(session_id,title,start_time,end_time)
        SELECT id,'Partial sample',start_time+120000,start_time+300000 FROM sessions WHERE exe_name='partial.exe'
        UNION ALL SELECT id,window_title,start_time,end_time FROM sessions WHERE exe_name='full.exe'").execute(&db).await?;
    sqlx::query(
        "INSERT INTO import_batches(id,imported_at,source_name,source_kind,source_fingerprint)
        VALUES('old',0,'import','csv','old')",
    )
    .execute(&db)
    .await?;
    sqlx::query("INSERT INTO import_exact_sessions(batch_id,fingerprint,exe_name,app_name,window_title,start_time,end_time,duration)
        VALUES('old','interval','import.exe','Import','Explicit import',?1,?1+600000,600000)")
        .bind(START+30*MINUTE).execute(&db).await?;
    let backup = profile.join("old-schema.zip");
    let source = operations(profile, &path, &db);
    let StorageReply::Backup(saved) = source.request(R::Backup(backup.clone())).await? else {
        panic!("expected backup result")
    };
    assert_eq!(saved.schema_version, 27);
    db.close().await;

    for _ in 0..2 {
        let pool = open_database(&path).await?;
        assert_title_evidence(&pool).await?;
        pool.close().await;
    }
    let restored_path = profile.join("restored.db");
    let pool = open_database(&restored_path).await?;
    let target = operations(profile, &restored_path, &pool);
    let StorageReply::Restore(preview) = target
        .request(R::PreviewRestore(backup.to_string_lossy().into()))
        .await?
    else {
        panic!("expected restore preview")
    };
    target
        .request(R::Restore {
            hash: preview.preview.hash,
            replace: true,
        })
        .await?;
    assert_title_evidence(&pool).await?;
    pool.close().await;
    Ok(())
}

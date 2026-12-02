use super::title_evidence::operations;
use super::*;
use chrono::{Local, NaiveDate};
use patina_activity::{open_database, ActivityQueries, Locale};
use sqlx::SqlitePool;
use std::collections::BTreeMap;

const MINUTE: i64 = 60_000;
const APP: &str = "editor.exe";

#[derive(Clone, Copy, Debug)]
enum Evidence {
    Samples(u8),
    ExactImport,
}

#[derive(Debug)]
struct Case {
    midnight: i64,
    offset: i64,
    evidence: Evidence,
}

impl Case {
    fn start(&self) -> i64 {
        self.midnight + self.offset * MINUTE
    }

    async fn insert(&self, pool: &SqlitePool) -> Result<(), Error> {
        let start = self.start();
        let end = start + 3 * MINUTE;
        match self.evidence {
            Evidence::Samples(mask) => {
                let id = sqlx::query("INSERT INTO sessions(exe_name,app_name,start_time,end_time,duration,window_title)
                    VALUES(?,'Editor',?,?,?,'Final observation')")
                    .bind(APP).bind(start).bind(end).bind(end-start).execute(pool).await?.last_insert_rowid();
                for slot in (0..3).rev().filter(|slot| mask & (1 << slot) != 0) {
                    let t = start + slot * MINUTE;
                    sqlx::query("INSERT INTO session_title_samples(session_id,title,start_time,end_time) VALUES(?,?,?,?)")
                        .bind(id).bind(format!("Document {slot}")).bind(t).bind(t+MINUTE).execute(pool).await?;
                }
            }
            Evidence::ExactImport => {
                sqlx::query("INSERT INTO import_exact_sessions(batch_id,fingerprint,app_name,exe_name,window_title,start_time,end_time,duration)
                    VALUES('batch',?,'Editor',?,'Imported document',?,?,?)")
                    .bind(start.to_string()).bind(APP).bind(start).bind(end).bind(end-start).execute(pool).await?;
            }
        }
        Ok(())
    }

    async fn check_day(
        &self,
        queries: &ActivityQueries,
        after: bool,
        stage: &str,
    ) -> Result<(), Error> {
        let locale = Locale::EnUs;
        let day = self.midnight - i64::from(!after);
        let range = Some((day, day));
        let as_of = Some(self.midnight + 6 * MINUTE);
        let mut expected = BTreeMap::new();
        let mut activity = 0;
        // Count observed minute cells on this side of midnight. Exact imports are one run.
        for slot in 0..3 {
            if (self.offset + slot >= 0) != after {
                continue;
            }
            activity += MINUTE;
            let title = match self.evidence {
                Evidence::Samples(mask) if mask & (1 << slot) != 0 => format!("Document {slot}"),
                Evidence::Samples(_) => continue,
                Evidence::ExactImport => "Imported document".into(),
            };
            let t = self.start() + slot * MINUTE;
            expected.entry(title).or_insert((t, t)).1 = t + MINUTE;
        }
        let history = queries
            .history_source(day, None, true, false, locale, as_of)
            .await?;
        assert_eq!(
            history.apps.iter().map(|a| a.2).sum::<i64>(),
            activity,
            "{self:?} after={after} {stage}"
        );
        let mut titles = Vec::new();
        for record in history.records {
            for (start, end, title, _) in record.titles {
                titles.push((title, (start, end)));
            }
        }
        titles.sort();
        assert_eq!(
            titles,
            expected.clone().into_iter().collect::<Vec<_>>(),
            "{self:?} after={after} {stage}"
        );
        let report = queries.title_usage(range, locale, as_of).await?;
        assert_eq!(
            report.rows.len(),
            expected.len(),
            "{self:?} after={after} {stage}"
        );
        for row in report.rows {
            let (start, end) = expected.remove(&row.title).unwrap_or_else(|| {
                panic!(
                    "unexpected title {:?} for {self:?} after={after} {stage}",
                    row.title
                )
            });
            assert_eq!(
                (row.app.as_str(), row.duration, row.interval_count),
                (APP, end - start, 1),
                "{self:?} after={after} {stage}"
            );
            let detail = queries
                .title_intervals(range, APP, &row.title, locale, as_of)
                .await?;
            assert_eq!(
                detail
                    .iter()
                    .map(|d| (d.start, d.end, d.duration, d.source.as_str()))
                    .collect::<Vec<_>>(),
                [(start, end, end - start, APP)],
                "{self:?} after={after} {stage}"
            );
        }
        Ok(())
    }
}

async fn check(pool: &SqlitePool, cases: &[Case], stage: &str) -> Result<(), Error> {
    let queries = ActivityQueries::new(pool.clone());
    for case in cases {
        for after in [false, true] {
            case.check_day(&queries, after, stage).await?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn generated_title_evidence_survives_open_reopen_and_restore() -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let profile = root.path();
    let path = profile.join("original.db");
    let db = open_database(&path).await?;
    sqlx::query("INSERT INTO import_batches(id,imported_at,source_name,source_kind,source_fingerprint) VALUES('batch',0,'fixture','csv','fixture')")
        .execute(&db).await?;
    let mut cases = Vec::new();
    let start_date = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    for offset in -3..=0 {
        for evidence in (0..8).map(Evidence::Samples).chain([Evidence::ExactImport]) {
            let date = start_date + chrono::Days::new(3 * cases.len() as u64);
            let midnight = date
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_local_timezone(Local)
                .earliest()
                .unwrap()
                .timestamp_millis();
            let case = Case {
                midnight,
                offset,
                evidence,
            };
            case.insert(&db).await?;
            cases.push(case);
        }
    }
    check(&db, &cases, "after insertion").await?;
    let backup = profile.join("title-cases.zip");
    let source = operations(profile, &path, &db);
    assert!(matches!(
        source.request(R::Backup(backup.clone())).await?,
        StorageReply::Backup(_)
    ));
    db.close().await;
    let db = open_database(&path).await?;
    check(&db, &cases, "after reopen").await?;
    db.close().await;
    let restored_path = profile.join("restored.db");
    let db = open_database(&restored_path).await?;
    let target = operations(profile, &restored_path, &db);
    let StorageReply::Restore(preview) = target
        .request(R::PreviewRestore(backup.to_string_lossy().into()))
        .await?
    else {
        panic!("expected restore preview");
    };
    target
        .request(R::Restore {
            hash: preview.preview.hash,
            replace: true,
        })
        .await?;
    check(&db, &cases, "after restore").await?;
    db.close().await;
    Ok(())
}

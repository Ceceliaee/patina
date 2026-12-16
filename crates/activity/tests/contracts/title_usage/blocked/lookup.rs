use super::{open_database, resolved_rules, session, time, ActivityQueries, Error, Locale, MIN};
use patina_activity_model::window_titles::TitleRuleEdit::{ClearHistory, Unblock};

#[tokio::test]
async fn pending_alias_lookup_allows_listing_and_unblocking() -> Result<(), Error> {
    use std::{sync::Mutex, time::Duration};
    use tokio::sync::{oneshot, Notify};

    static STARTED: Notify = Notify::const_new();
    static RELEASE: Mutex<Option<oneshot::Receiver<()>>> = Mutex::new(None);

    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("aliases.db")).await?;
    session(&db, "editor.exe", "Editor", 1, MIN, "Draft - Alias").await?;
    sqlx::query(
        "INSERT INTO blocked_window_titles VALUES ('editor.exe','Draft'),('reader.exe','Other')",
    )
    .execute(&db)
    .await?;
    let (release, wait) = oneshot::channel();
    *RELEASE.lock().unwrap() = Some(wait);
    let q = ActivityQueries::new(db).with_title_aliases(|| {
        let wait = RELEASE.lock().unwrap().take().unwrap();
        STARTED.notify_one();
        wait.blocking_recv().map_err(|e| e.to_string())?;
        Ok([("editor.exe".into(), vec!["Alias".into()])].into())
    });
    let key = ("editor.exe".to_string(), "Draft".to_string());
    // Hold the probe open while both operations need the profile's only connection.
    let (hits, listed) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(q.blocked_title_history(vec![key.clone()]), async {
            STARTED.notified().await;
            let rows = q.blocked_titles(Locale::EnUs).await?;
            q.edit_title_rule("reader.exe", "Other", Unblock).await?;
            release.send(()).unwrap();
            Ok::<_, String>(rows)
        })
    })
    .await?;
    let rows = listed?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Draft");
    assert_eq!(rows[0].has_records, None);
    assert_eq!(hits?, [key].into());
    assert_eq!(q.blocked_titles(Locale::EnUs).await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn list_names_and_history_keep_distinct_sources_and_exclude_buckets() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("sources.db")).await?;
    sqlx::raw_sql(
        r#"INSERT INTO blocked_window_titles(app,title) VALUES
          ('tail.exe','Last'),('custom.exe','Missing'),('bucket.exe','Last'),
          ('archive.exe','Imported'),('editor.exe','Draft'),('editor.exe','Draft - Alias'),
          ('editor.exe','Note - Alias');
        INSERT INTO settings(key,value) VALUES ('__app_override::custom.exe','{"displayName":"Preferred"}');
        INSERT INTO sessions(id,exe_name,app_name,window_title,start_time,end_time,duration) VALUES
          (1,'Tail.EXE','Zulu','Last - Zulu',100,200,100),
          (2,'Tail.EXE','Alpha','',200,300,100),
          (3,'custom.exe','Recorded','',300,400,100),
          (4,'editor.exe','Editor','',400,600,200);
        INSERT INTO session_title_samples(session_id,title,start_time,end_time) VALUES
          (4,'Draft - Alias',400,500),(4,'Note - Alias',500,600);
        INSERT INTO import_batches(id,imported_at,source_name,source_kind,source_fingerprint)
          VALUES('batch',0,'test','csv','batch');
        INSERT INTO import_exact_sessions(batch_id,fingerprint,exe_name,app_name,window_title,start_time,end_time,duration)
          VALUES('batch','1','archive.exe','Archive','Imported - Archive',600,700,100),
                ('batch','2','editor.exe','Editor','Draft - Alias',700,800,100);
        INSERT INTO import_time_buckets(batch_id,fingerprint,exe_name,app_name,bucket_start_time,duration)
          VALUES('batch','3','bucket.exe','Bucket only',800,100);"#,
    )
    .execute(&db)
    .await?;
    // The same raw text loses its suffix only for the native sample.
    let q = ActivityQueries::new(db)
        .with_title_aliases(|| Ok([("editor.exe".into(), vec!["Alias".into()])].into()));
    let rules = resolved_rules(&q, Locale::EnUs).await?;
    let shown: Vec<_> = rules
        .iter()
        .map(|r| (r.name.as_str(), r.title.as_str(), r.has_records))
        .collect();
    assert_eq!(
        shown,
        [
            ("Archive", "Imported", Some(true)),
            ("Editor", "Draft", Some(true)),
            ("Editor", "Draft - Alias", Some(true)),
            ("Editor", "Note - Alias", Some(false)),
            ("Preferred", "Missing", Some(false)),
            ("Zulu", "Last", Some(true)),
            ("bucket", "Last", Some(false)),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn listing_preserves_raw_name_groups_and_probes_only_the_right_app() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("spellings.db")).await?;
    sqlx::raw_sql(
        r#"INSERT INTO blocked_window_titles(app,title) VALUES
           ('editor.exe','Draft'),('reader.exe','Draft'),('tail.exe','Last');
        INSERT INTO sessions(id,exe_name,app_name,window_title,start_time,end_time,duration) VALUES
           (1,'Editor.EXE','Zulu','',0,100,100),
           (2,'editor.exe','Alpha','',100,200,100),
           (3,'reader.exe','Reader','',200,300,100),
           (4,' "Tail.EXE" ','Tail','Last - Tail',300,400,100);
        INSERT INTO session_title_samples(session_id,title,start_time,end_time)
           VALUES (1,'Draft',0,100);"#,
    )
    .execute(&db)
    .await?;
    let q = ActivityQueries::new(db);
    let rows = q.blocked_titles(Locale::EnUs).await?;
    let states: Vec<_> = rows
        .iter()
        .map(|r| (r.name.as_str(), r.has_records))
        .collect();
    assert_eq!(
        states,
        [("Alpha", Some(true)), ("Reader", None), ("Tail", None)]
    );
    let keys = rows.into_iter().map(|r| (r.app, r.title)).collect();
    q.edit_title_rule("editor.exe", "Draft", Unblock).await?;
    assert_eq!(
        q.blocked_title_history(keys).await?,
        [("tail.exe".into(), "Last".into())].into()
    );
    Ok(())
}

#[tokio::test]
async fn unavailable_samples_do_not_prevent_listing_or_unblocking() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("sample-error.db")).await?;
    sqlx::raw_sql(
        "INSERT INTO blocked_window_titles(app,title) VALUES ('editor.exe','Draft');
         INSERT INTO sessions(exe_name,app_name,window_title,start_time,end_time,duration)
           VALUES('editor.exe','Editor','',0,100,100);
         DROP VIEW session_title_samples;",
    )
    .execute(&db)
    .await?;
    let q = ActivityQueries::new(db);
    let rows = q.blocked_titles(Locale::EnUs).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].has_records, None);
    let key = ("editor.exe".to_string(), "Draft".to_string());
    assert!(q.blocked_title_history(vec![key]).await.is_err());
    q.edit_title_rule("editor.exe", "Draft", Unblock).await?;
    assert!(q.blocked_titles(Locale::EnUs).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn more_rules_than_the_probe_budget_are_still_verified() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("large-list.db")).await?;
    sqlx::raw_sql(
        "INSERT INTO sessions(id,exe_name,app_name,window_title,start_time,end_time,duration)
           VALUES(1,'editor.exe','Editor','',0,6400,6400);
         WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<63)
         INSERT INTO session_title_samples(session_id,title,start_time,end_time)
           SELECT 1,printf('Draft %02d',i),100*i,100*i+100 FROM n;
         INSERT INTO blocked_window_titles(app,title) SELECT 'editor.exe',title FROM session_title_samples;",
    )
    .execute(&db)
    .await?;
    let q = ActivityQueries::new(db);
    let rows = q.blocked_titles(Locale::EnUs).await?;
    assert_eq!(rows.len(), 64);
    assert_eq!(
        rows.iter().filter(|r| r.has_records == Some(true)).count(),
        32
    );
    assert!(resolved_rules(&q, Locale::EnUs)
        .await?
        .iter()
        .all(|r| r.has_records == Some(true)));
    Ok(())
}

#[tokio::test]
async fn matches_beyond_index_candidates_are_all_cleared_and_stay_cleared() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("candidates.db");
    let db = open_database(&path).await?;
    // A large dictionary must fall back to the full check. Surround real matches
    // with identical samples that only name the application.
    sqlx::raw_sql(
        "INSERT INTO blocked_window_titles(app,title) VALUES ('editor.exe','Draft');
         WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<1024)
         INSERT INTO title_dictionary(title) SELECT printf('Other %d',i) FROM n;
         INSERT INTO sessions(id,exe_name,app_name,window_title,start_time,end_time,duration) VALUES
           (1,'editor.exe','Draft','',0,30000,30000),
           (2,'editor.exe','Editor','',30000,30400,400),
           (3,'editor.exe','Draft','',30400,60400,30000);
         WITH RECURSIVE ticks(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM ticks WHERE i<603)
         INSERT INTO session_title_samples(session_id,title,start_time,end_time)
           SELECT CASE WHEN i<300 THEN 1 WHEN i<304 THEN 2 ELSE 3 END,'Draft',i*100,i*100+100 FROM ticks;",
    )
    .execute(&db)
    .await?;
    let q = ActivityQueries::new(db.clone());
    assert_eq!(
        resolved_rules(&q, Locale::EnUs).await?[0].has_records,
        Some(true)
    );
    q.edit_title_rule("editor.exe", "Draft", ClearHistory)
        .await?;
    db.close().await;
    let db = open_database(&path).await?;
    let remaining: Vec<(i64, String, i64)> = sqlx::query_as(
        "SELECT session_id,title,COUNT(*) FROM session_title_samples GROUP BY session_id,title ORDER BY session_id",
    )
    .fetch_all(&db)
    .await?;
    assert_eq!(
        remaining,
        [
            (1, "Draft".into(), 300),
            (2, "".into(), 4),
            (3, "Draft".into(), 300)
        ]
    );
    let q = ActivityQueries::new(db);
    assert_eq!(
        resolved_rules(&q, Locale::EnUs).await?[0].has_records,
        Some(false)
    );
    Ok(())
}

#[tokio::test]
async fn merged_history_follows_the_current_application_link() -> Result<(), Error> {
    use patina_activity::{RecordingSignals, StorageOperations, StorageRequest};
    use patina_activity_model::views::storage::StorageReply;

    let dir = tempfile::tempdir()?;
    let operations = |path: &std::path::Path, db: &sqlx::SqlitePool| {
        StorageOperations::new(
            dir.path(),
            path,
            db.clone(),
            RecordingSignals::new(|| {}),
            tokio::runtime::Handle::current(),
        )
    };
    let old = dir.path().join("old.db");
    let archive = dir.path().join("old.zip");
    let source = open_database(&old).await?;
    let start = time(1, 9, 0);
    session(
        &source,
        "helper.exe",
        "Helper",
        start,
        start + MIN,
        "Draft - Helper",
    )
    .await?;
    operations(&old, &source)
        .request(StorageRequest::Backup(archive.clone()))
        .await?;
    source.close().await;

    let path = dir.path().join("patina.db");
    let db = open_database(&path).await?;
    let q = ActivityQueries::new(db.clone());
    sqlx::query("INSERT INTO blocked_window_titles(app,title) VALUES ('editor.exe','Draft')")
        .execute(&db)
        .await?;
    let link = "INSERT INTO settings(key,value) VALUES ('__app_link::helper.exe','editor.exe')";
    sqlx::query(link).execute(&db).await?;
    let read = || resolved_rules(&q, Locale::EnUs);
    assert_eq!(read().await?[0].has_records, Some(false));
    let target = operations(&path, &db);
    let StorageReply::Restore(preview) = target
        .request(StorageRequest::PreviewRestore(
            archive.to_string_lossy().into(),
        ))
        .await?
    else {
        panic!("missing restore preview")
    };
    target
        .request(StorageRequest::Restore {
            hash: preview.preview.hash,
            replace: false,
        })
        .await?;
    assert_eq!(read().await?[0].has_records, Some(true));
    sqlx::query("DELETE FROM settings WHERE key='__app_link::helper.exe'")
        .execute(&db)
        .await?;
    assert_eq!(read().await?[0].has_records, Some(false));
    sqlx::query(link).execute(&db).await?;
    assert_eq!(read().await?[0].has_records, Some(true));
    Ok(())
}

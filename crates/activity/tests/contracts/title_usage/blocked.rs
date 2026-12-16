use super::{sample, session, time, Error, MIN};
use patina_activity::{open_database, ActivityQueries, Locale};
use patina_activity_model::window_titles::BlockedTitle;
use patina_activity_model::window_titles::TitleRuleEdit::{
    Block, ClearHistory, ClearHistoryAndDisableAppTitles, Unblock,
};

#[path = "blocked/lookup.rs"]
mod lookup;

async fn resolved_rules(q: &ActivityQueries, locale: Locale) -> Result<Vec<BlockedTitle>, Error> {
    let mut rows = q.blocked_titles(locale).await?;
    let pending: Vec<_> = rows
        .iter()
        .filter(|row| row.has_records.is_none())
        .map(|row| (row.app.clone(), row.title.clone()))
        .collect();
    assert!(rows.iter().all(|row| row.has_records != Some(false)));
    if !pending.is_empty() {
        let mut hits = q.blocked_title_history(pending).await?;
        for row in &mut rows {
            if row.has_records.is_none() {
                row.has_records = Some(hits.remove(&(row.app.clone(), row.title.clone())));
            }
        }
        assert!(hits.is_empty(), "history returned unrequested rules");
    }
    Ok(rows)
}

#[tokio::test]
async fn exact_rules_survive_restart_and_clear_only_the_owners_matching_text() -> Result<(), Error>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("titles.db");
    let db = open_database(&path).await?;
    let base = time(12, 10, 0);
    let old = time(2, 10, 0);
    let title = "Budget_%";
    let raw = "Budget_% - Localized Editor";
    sqlx::query("INSERT INTO settings(key,value) VALUES('__app_link::helper.exe','editor.exe')")
        .execute(&db)
        .await?;
    let editor = session(&db, "editor.exe", "Editor", base, base + 3 * MIN, raw).await?;
    sample(&db, editor, base, base + MIN, "A").await?;
    sample(&db, editor, base + MIN, base + 2 * MIN, raw).await?;
    sample(&db, editor, base + 2 * MIN, base + 3 * MIN, "A").await?;
    let helper = session(
        &db,
        "helper.exe",
        "Helper",
        old,
        old + MIN,
        "Budget_% - Helper",
    )
    .await?;
    sample(&db, helper, old, old + MIN, "Budget_% - Helper").await?;
    let other = session(
        &db,
        "other.exe",
        "Other",
        base + 4 * MIN,
        base + 5 * MIN,
        title,
    )
    .await?;
    sample(&db, other, base + 4 * MIN, base + 5 * MIN, title).await?;
    let similar = session(
        &db,
        "editor.exe",
        "Editor",
        base + 6 * MIN,
        base + 7 * MIN,
        "Budget_% 2",
    )
    .await?;
    sample(&db, similar, base + 6 * MIN, base + 7 * MIN, "Budget_% 2").await?;
    sqlx::query("INSERT INTO import_batches(id,imported_at,source_name,source_kind,source_fingerprint) VALUES('batch',0,'test','csv','batch')").execute(&db).await?;
    sqlx::query("INSERT INTO import_exact_sessions(batch_id,fingerprint,app_name,exe_name,window_title,start_time,end_time,duration)
        VALUES('batch','exact','Editor','editor.exe','Budget_% - Editor',?1,?1+60000,60000)")
        .bind(old+2*MIN).execute(&db).await?;
    let aliases = || Ok([("editor.exe".into(), vec!["Localized Editor".into()])].into());
    let q = ActivityQueries::new(db.clone()).with_title_aliases(aliases);
    let day = Some((base, base));
    let locale = Locale::EnUs;
    q.edit_title_rule(
        "editor.exe",
        title,
        Block {
            clear_history: false,
        },
    )
    .await?;
    let report = q.title_usage(day, locale, None).await?;
    assert!(!report
        .rows
        .iter()
        .any(|r| r.app == "editor.exe" && r.title == title));
    assert!(report
        .rows
        .iter()
        .any(|r| r.app == "other.exe" && r.title == title));
    assert!(report.rows.iter().any(|r| r.title == "Budget_% 2"));
    assert!(q
        .title_intervals(day, "editor.exe", title, locale, None)
        .await?
        .is_empty());
    drop(q);
    db.close().await;
    let db = open_database(&path).await?;
    let q = ActivityQueries::new(db.clone()).with_title_aliases(aliases);
    let rules = resolved_rules(&q, locale).await?;
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].has_records, Some(true));
    assert_eq!((&*rules[0].name, &*rules[0].title), ("Editor", title));
    q.edit_title_rule("editor.exe", title, Unblock).await?;
    assert_eq!(
        q.title_intervals(day, "editor.exe", title, locale, None)
            .await?[0]
            .duration,
        MIN
    );
    assert!(q
        .edit_title_rule("editor.exe", title, ClearHistory)
        .await
        .is_err());
    q.edit_title_rule(
        "editor.exe",
        title,
        Block {
            clear_history: true,
        },
    )
    .await?;
    q.edit_title_rule("editor.exe", title, ClearHistory).await?;
    let rule = &resolved_rules(&q, locale).await?[0];
    assert!(rule.has_records == Some(false) && rule.captures_titles);
    q.edit_title_rule("editor.exe", title, ClearHistoryAndDisableAppTitles)
        .await?;
    assert!(q.blocked_titles(locale).await?.is_empty());
    let report = q.title_usage(None, locale, None).await?;
    assert!(!report.capture["editor.exe"]);
    let classification = patina_activity::Classification::new(db.clone())
        .load_classification_rules()
        .await?;
    assert!(
        classification
            .apps
            .iter()
            .find(|app| app.exe == "helper.exe")
            .unwrap()
            .titles
    );
    assert!(!report
        .rows
        .iter()
        .any(|r| r.app == "editor.exe" && r.title == title));
    let a = report.rows.iter().find(|r| r.title == "A").unwrap();
    assert_eq!((a.interval_count, a.duration), (1, 2 * MIN));
    assert!(report
        .rows
        .iter()
        .any(|r| r.app == "other.exe" && r.title == title));
    let tails: Vec<(String, i64)> = sqlx::query_as(
        "SELECT window_title,duration FROM sessions WHERE id IN (?1,?2) ORDER BY id",
    )
    .bind(editor)
    .bind(helper)
    .fetch_all(&db)
    .await?;
    assert_eq!(tails, [(String::new(), 3 * MIN), (String::new(), MIN)]);
    let imported: (String, i64) =
        sqlx::query_as("SELECT window_title,duration FROM import_exact_sessions")
            .fetch_one(&db)
            .await?;
    assert_eq!(imported, (String::new(), MIN));
    Ok(())
}

#[tokio::test]
async fn clearing_a_blocked_title_and_stopping_app_titles_commit_together() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("capture.db")).await?;
    let start = time(12, 10, 0);
    let exe = "editor.exe";
    let reader = session(&db, "reader.exe", "Reader", start - MIN, start, "Dialog").await?;
    sample(&db, reader, start - MIN, start, "Dialog").await?;
    let id = session(&db, exe, "Editor", start, start + 2 * MIN, "Other").await?;
    sample(&db, id, start, start + MIN / 2, "Dialog").await?;
    sample(&db, id, start + MIN / 2, start + MIN, "Saved").await?;
    sample(&db, id, start + MIN, start + 2 * MIN, "Other").await?;
    sqlx::query("UPDATE sessions SET end_time=NULL WHERE id=?")
        .bind(id)
        .execute(&db)
        .await?;
    sqlx::query("UPDATE session_title_samples SET end_time=NULL WHERE title='Other'")
        .execute(&db)
        .await?;
    sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES
        ('title_recording_enabled','false'),('__app_override::editor.exe','{\"displayName\":\"Editor\"}')")
        .execute(&db).await?;
    let q = ActivityQueries::new(db.clone());
    for (app, title) in [(exe, "Dialog"), (exe, "Saved"), ("reader.exe", "Dialog")] {
        q.edit_title_rule(
            app,
            title,
            Block {
                clear_history: false,
            },
        )
        .await?;
    }
    sqlx::query(
        "CREATE TRIGGER reject_rule_removal BEFORE DELETE ON blocked_window_titles
         WHEN OLD.app='editor.exe' AND OLD.title='Saved' BEGIN SELECT RAISE(ABORT,'test failure'); END",
    )
    .execute(&db)
    .await?;
    let edit = || q.edit_title_rule(exe, "Dialog", ClearHistoryAndDisableAppTitles);
    assert!(edit().await.is_err());
    let rules = resolved_rules(&q, Locale::EnUs).await?;
    assert_eq!(rules.len(), 3);
    assert!(rules
        .iter()
        .all(|rule| rule.has_records == Some(true) && rule.captures_titles));
    let samples = || {
        sqlx::query_as::<_, (String, bool)>(
            "SELECT title,end_time IS NULL FROM session_title_samples WHERE session_id=? ORDER BY start_time",
        )
        .bind(id)
        .fetch_all(&db)
    };
    assert_eq!(
        samples().await?,
        [
            ("Dialog".into(), false),
            ("Saved".into(), false),
            ("Other".into(), true)
        ]
    );
    sqlx::query("DROP TRIGGER reject_rule_removal")
        .execute(&db)
        .await?;
    edit().await?;
    let rules = resolved_rules(&q, Locale::EnUs).await?;
    assert_eq!(rules.len(), 1);
    assert_eq!((&*rules[0].app, &*rules[0].title), ("reader.exe", "Dialog"));
    assert!(rules[0].has_records == Some(true) && rules[0].captures_titles);
    assert_eq!(
        samples().await?,
        [
            (String::new(), false),
            ("Saved".into(), false),
            ("Other".into(), false)
        ]
    );
    let session: (String, Option<i64>, i64) =
        sqlx::query_as("SELECT window_title,end_time,duration FROM sessions WHERE id=?")
            .bind(id)
            .fetch_one(&db)
            .await?;
    assert_eq!(session, (String::new(), None, 2 * MIN));
    let value: String =
        sqlx::query_scalar("SELECT value FROM settings WHERE key='__app_override::editor.exe'")
            .fetch_one(&db)
            .await?;
    let policy: serde_json::Value = serde_json::from_str(&value)?;
    assert_eq!(policy["displayName"], "Editor");
    assert_eq!(policy["captureTitle"], false);
    sqlx::query("UPDATE settings SET value='true' WHERE key='title_recording_enabled'")
        .execute(&db)
        .await?;
    patina_activity::Classification::new(db.clone())
        .edit_app(exe.into(), patina_activity::AppEdit::CaptureTitles(true))
        .await?;
    let report = q
        .title_usage(Some((start, start)), Locale::EnUs, Some(start + 2 * MIN))
        .await?;
    assert!(report.capture[exe]);
    assert!(report
        .rows
        .iter()
        .any(|row| row.app == exe && row.title == "Saved"));
    assert!(!report.rows.iter().any(|row| row.title == "Dialog"));
    assert_eq!(q.blocked_titles(Locale::EnUs).await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn block_and_delete_rolls_back_on_failure_and_block_only_stops_open_intervals(
) -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("rules.db")).await?;
    let start = time(12, 10, 0);
    let id = session(&db, "editor.exe", "Editor", start, start + MIN, "Dialog").await?;
    sample(&db, id, start, start + MIN, "Dialog").await?;
    sqlx::query("UPDATE sessions SET end_time=NULL WHERE id=?")
        .bind(id)
        .execute(&db)
        .await?;
    sqlx::query("UPDATE session_title_samples SET end_time=NULL WHERE session_id=?")
        .bind(id)
        .execute(&db)
        .await?;
    sqlx::query(
        "CREATE TRIGGER reject_rewrite BEFORE UPDATE OF window_title ON sessions
        BEGIN SELECT RAISE(ABORT,'test failure'); END",
    )
    .execute(&db)
    .await?;
    let q = ActivityQueries::new(db.clone());
    assert!(q
        .edit_title_rule(
            "editor.exe",
            "Dialog",
            Block {
                clear_history: true
            }
        )
        .await
        .is_err());
    assert!(q.blocked_titles(Locale::EnUs).await?.is_empty());
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT title FROM session_title_samples")
            .fetch_one(&db)
            .await?,
        "Dialog"
    );
    sqlx::query("DROP TRIGGER reject_rewrite")
        .execute(&db)
        .await?;
    q.edit_title_rule(
        "editor.exe",
        "Dialog",
        Block {
            clear_history: false,
        },
    )
    .await?;
    let (title, end): (String, Option<i64>) =
        sqlx::query_as("SELECT title,end_time FROM session_title_samples")
            .fetch_one(&db)
            .await?;
    assert_eq!(title, "Dialog");
    assert!(end.is_some_and(|end| end >= start));
    let current: (String, Option<i64>) =
        sqlx::query_as("SELECT window_title,end_time FROM sessions")
            .fetch_one(&db)
            .await?;
    assert_eq!(current, (String::new(), None));
    Ok(())
}

#[tokio::test]
async fn unavailable_aliases_preserve_history_until_the_matching_title_can_be_verified(
) -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("aliases.db")).await?;
    let day = time(12, 10, 0);
    let locale = Locale::EnUs;
    let raw = "Budget - Localized Editor";
    let similar = "Budget - Project";
    for (i, (exe, name, raw)) in [
        ("editor.exe", "Editor", raw),
        ("editor.exe", "Editor", similar),
        ("other.exe", "Other", "Budget"),
    ]
    .into_iter()
    .enumerate()
    {
        let start = day + (i as i64) * 2 * MIN;
        let id = session(&db, exe, name, start, start + MIN, raw).await?;
        sample(&db, id, start, start + MIN, raw).await?;
    }
    let good = ActivityQueries::new(db.clone())
        .with_title_aliases(|| Ok([("editor.exe".into(), vec!["Localized Editor".into()])].into()));
    let bad = ActivityQueries::new(db.clone())
        .with_title_aliases(|| Err("native metadata probe failed".into()));
    good.edit_title_rule(
        "editor.exe",
        "Budget",
        Block {
            clear_history: false,
        },
    )
    .await?;
    let rules = resolved_rules(&bad, locale).await?;
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].has_records, Some(true));
    let range = Some((day, day));
    let report = bad.title_usage(range, locale, None).await?;
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].app, "other.exe");
    assert!(bad
        .title_intervals(range, "editor.exe", raw, locale, None)
        .await?
        .is_empty());
    assert!(bad
        .edit_title_rule("editor.exe", "Budget", ClearHistory)
        .await
        .is_err());
    assert!(bad
        .edit_title_rule(
            "editor.exe",
            similar,
            Block {
                clear_history: true
            }
        )
        .await
        .is_err());
    assert_eq!(bad.blocked_titles(locale).await?.len(), 1);
    let texts: Vec<String> =
        sqlx::query_scalar("SELECT title FROM session_title_samples ORDER BY id")
            .fetch_all(&db)
            .await?;
    assert_eq!(texts, [raw, similar, "Budget"]);
    good.edit_title_rule("editor.exe", "Budget", ClearHistory)
        .await?;
    let texts: Vec<String> =
        sqlx::query_scalar("SELECT title FROM session_title_samples ORDER BY id")
            .fetch_all(&db)
            .await?;
    assert_eq!(texts, ["", similar, "Budget"]);
    assert_eq!(
        resolved_rules(&good, locale).await?[0].has_records,
        Some(false)
    );
    bad.edit_title_rule("editor.exe", "Budget", Unblock).await?;
    assert!(bad.blocked_titles(locale).await?.is_empty());
    Ok(())
}

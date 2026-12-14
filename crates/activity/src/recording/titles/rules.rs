use super::super::{queries::ActivityQueries, timeline::TimelineApp};
use crate::{
    data::repositories::classification_settings::load_classification_snapshot,
    domain::{
        classification::{canonical_exe, ClassificationSnapshot},
        window_titles::{title_prefixes, BlockedTitle, TitleRuleEdit},
    },
    platform::clock::unix_timestamp_millis_i64,
    platform::title_aliases::AliasMap,
    Locale,
};
use futures_util::TryStreamExt;
use sqlx::{Sqlite, SqliteConnection, Transaction};
use std::collections::{BTreeMap, BTreeSet};

type Keys = BTreeMap<String, BTreeSet<String>>;

pub(super) fn matches<'a>(
    rules: &'a BTreeSet<String>,
    visible: &'a str,
    uncertain: bool,
) -> impl Iterator<Item = &'a str> {
    title_prefixes(visible)
        .take(if uncertain { usize::MAX } else { 1 })
        .filter(move |title| rules.contains(*title))
}

pub(in crate::recording) async fn load_keys(db: &mut SqliteConnection) -> Result<Keys, String> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT app, title FROM blocked_window_titles")
            .fetch_all(db)
            .await
            .map_err(|e| e.to_string())?;
    let mut keys = Keys::new();
    for (app, title) in rows {
        keys.entry(app).or_default().insert(title);
    }
    Ok(keys)
}

pub(super) async fn contains(
    db: &mut SqliteConnection,
    app: &str,
    title: &str,
) -> Result<bool, String> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM blocked_window_titles WHERE app=? AND title=?)")
        .bind(app)
        .bind(title)
        .fetch_one(db)
        .await
        .map_err(|e| e.to_string())
}

#[derive(sqlx::FromRow)]
struct TitleFact {
    kind: i64,
    id: i64,
    session_id: i64,
    exe: String,
    name: String,
    raw: String,
}

// Kind 0 is the native session's last observed title, kind 1 is a timed native
// sample, and kind 2 is an exact imported activity with its own title.
async fn visit_matching(
    tx: &mut Transaction<'_, Sqlite>,
    keys: &Keys,
    mapping: &ClassificationSnapshot,
    aliases: Option<&AliasMap>,
    only_open: bool,
    pending_names: &BTreeSet<i64>,
    mut visit: impl FnMut(&str, &str, &TitleFact),
) -> Result<(), String> {
    let source_query = if only_open {
        "SELECT exe_name FROM sessions WHERE end_time IS NULL"
    } else {
        "SELECT exe_name FROM sessions UNION SELECT exe_name FROM import_exact_sessions"
    };
    let sources: Vec<String> = sqlx::query_scalar(source_query)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| e.to_string())?;
    let owners: BTreeMap<_, _> = sources
        .into_iter()
        .filter_map(|exe| {
            let owner = mapping.app_owner(&exe);
            let matching: Vec<_> = mapping
                .title_rule_owners(&exe, &owner)
                .filter_map(|key| keys.get_key_value(key))
                .collect();
            (!matching.is_empty()).then_some((exe, matching))
        })
        .collect();
    if owners.is_empty() {
        return Ok(());
    }
    let exes =
        serde_json::to_string(&owners.keys().collect::<Vec<_>>()).map_err(|e| e.to_string())?;
    let single = if keys.len() == 1 {
        keys.values()
            .next()
            .filter(|set| set.len() == 1)
            .and_then(|set| set.first())
            .map(String::as_str)
    } else {
        None
    };
    let facts_sql = if only_open {
        "SELECT 0 AS kind,id,id AS session_id,exe_name AS exe,app_name AS name,window_title AS raw
           FROM sessions WHERE end_time IS NULL AND window_title <> ''
         UNION ALL SELECT 1,t.id,s.id,s.exe_name,s.app_name,t.title
           FROM sessions s JOIN session_title_samples t ON t.session_id=s.id
           WHERE s.end_time IS NULL AND t.end_time IS NULL AND t.title <> ''"
    } else {
        "WITH sources(exe) AS (SELECT value FROM json_each(?1))
         SELECT 0 AS kind, id, id AS session_id, exe_name AS exe, app_name AS name, window_title AS raw
           FROM sessions WHERE exe_name IN sources AND window_title <> ''
            AND (?2 IS NULL OR instr(window_title, ?2)>0)
         UNION ALL SELECT 1,t.id,s.id,s.exe_name,s.app_name,t.title
           FROM sessions s JOIN session_title_samples t ON t.session_id=s.id
           WHERE s.exe_name IN sources AND t.title <> ''
             AND (?2 IS NULL OR instr(t.title, ?2)>0)
         UNION ALL SELECT 2,id,0,exe_name,app_name,window_title FROM import_exact_sessions
           WHERE exe_name IN sources AND window_title <> ''
             AND (?2 IS NULL OR instr(window_title, ?2)>0)"
    };
    let mut query = sqlx::query_as::<_, TitleFact>(facts_sql);
    if !only_open {
        query = query.bind(exes).bind(single);
    }
    let mut facts = query.fetch(&mut **tx);
    let mut names = BTreeMap::new();
    let no_aliases = AliasMap::new();
    while let Some(fact) = facts.try_next().await.map_err(|e| e.to_string())? {
        let Some(matching) = owners.get(&fact.exe) else {
            continue;
        };
        let native = fact.kind != 2;
        let names = names
            .entry((native, fact.exe.clone(), fact.name.clone()))
            .or_insert_with(|| {
                super::source_names(
                    mapping,
                    &fact.exe,
                    &fact.name,
                    native,
                    aliases.unwrap_or(&no_aliases),
                )
            });
        if let Some(title) = names.visible(&fact.raw) {
            for &(owner, rules) in matching {
                if native
                    && fact.name.is_empty()
                    && pending_names.contains(&fact.session_id)
                    && matches(rules, title, true).next().is_some()
                {
                    return Err("a matching session is still resolving its application name".into());
                }
                for key in matches(rules, title, native && aliases.is_none()) {
                    visit(owner, key, &fact);
                }
            }
        }
    }
    Ok(())
}

pub(in crate::recording) async fn list(
    q: &ActivityQueries,
    locale: Locale,
) -> Result<Vec<BlockedTitle>, String> {
    let any: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM blocked_window_titles)")
        .fetch_one(&q.pool)
        .await
        .map_err(|e| e.to_string())?;
    if !any {
        return Ok(Vec::new());
    }
    let aliases = q.checked_title_aliases().await.ok();
    let mut tx = q.pool.begin().await.map_err(|e| e.to_string())?;
    let keys = load_keys(&mut tx).await?;
    if keys.is_empty() {
        return Ok(vec![]);
    }
    let snapshot = load_classification_snapshot(&mut *tx).await?;
    let mut found = BTreeMap::<String, BTreeSet<String>>::new();
    visit_matching(
        &mut tx,
        &keys,
        &snapshot,
        aliases.as_deref(),
        false,
        &BTreeSet::new(),
        |app, title, _| {
            found.entry(app.into()).or_default().insert(title.into());
        },
    )
    .await?;
    // Activity identities remain available after all of a title's text has been removed.
    let observed: Vec<(String, String)> = sqlx::query_as(
        "SELECT exe_name, MAX(app_name) FROM (
            SELECT exe_name, app_name FROM sessions UNION ALL
            SELECT exe_name, app_name FROM import_exact_sessions
         ) GROUP BY exe_name",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    let observed: BTreeMap<_, _> = observed
        .into_iter()
        .map(|(exe, name)| (canonical_exe(&exe), name))
        .collect();
    let mut rows = Vec::new();
    for (app, titles) in keys {
        let name = observed.get(&app).map(String::as_str).unwrap_or_default();
        let name = TimelineApp::resolve(&snapshot, &app, name, locale)
            .map(|v| v.name)
            .unwrap_or_else(|| {
                snapshot
                    .app_appearance(&app)
                    .0
                    .unwrap_or(app.trim_end_matches(".exe"))
                    .to_owned()
            });
        let captures_titles = snapshot.captures_app_titles(&app);
        for title in titles {
            rows.push(BlockedTitle {
                app: app.clone(),
                name: name.clone(),
                has_records: found.get(&app).is_some_and(|set| set.contains(&title)),
                captures_titles,
                title,
            });
        }
    }
    rows.sort_by(|a, b| (&a.name, &a.title, &a.app).cmp(&(&b.name, &b.title, &b.app)));
    Ok(rows)
}

pub(in crate::recording) async fn edit(
    q: &ActivityQueries,
    app: &str,
    title: &str,
    edit: TitleRuleEdit,
    aliases: &AliasMap,
    pending_names: &BTreeSet<i64>,
) -> Result<(), String> {
    if app.is_empty() || canonical_exe(app) != app || title.is_empty() || title.trim() != title {
        return Err("invalid title rule".into());
    }
    let mut tx = q
        .pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|e| e.to_string())?;
    let clear = match edit {
        TitleRuleEdit::Unblock => {
            sqlx::query("DELETE FROM blocked_window_titles WHERE app=? AND title=?")
                .bind(app)
                .bind(title)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            return tx.commit().await.map_err(|e| e.to_string());
        }
        TitleRuleEdit::Block { clear_history } => {
            sqlx::query("INSERT INTO blocked_window_titles(app,title) VALUES(?,?) ON CONFLICT(app,title) DO NOTHING")
                .bind(app)
                .bind(title)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            clear_history
        }
        TitleRuleEdit::ClearHistory | TitleRuleEdit::ClearHistoryAndDisableAppTitles => {
            if !contains(&mut tx, app, title).await? {
                return Err("title is not blocked".into());
            }
            true
        }
    };
    let snapshot = load_classification_snapshot(&mut *tx).await?;
    let keys = [(app.to_owned(), BTreeSet::from([title.to_owned()]))].into();
    let mut sessions = Vec::new();
    let mut samples = Vec::new();
    let mut imports = Vec::new();
    visit_matching(
        &mut tx,
        &keys,
        &snapshot,
        Some(aliases),
        !clear,
        pending_names,
        |_, _, fact| match fact.kind {
            0 => sessions.push(fact.id),
            1 => samples.push(fact.id),
            _ => imports.push(fact.id),
        },
    )
    .await?;
    let now = unix_timestamp_millis_i64();
    // An empty sample is a boundary even when a neighbouring old sample had no end time.
    for ids in samples.chunks(900) {
        sqlx::query("UPDATE session_title_samples SET
             title = CASE WHEN ?1 THEN '' ELSE title END,
             end_time = CASE WHEN end_time IS NULL AND session_id IN (SELECT id FROM sessions WHERE end_time IS NULL)
                        THEN max(start_time,?2) ELSE end_time END
             WHERE id IN (SELECT value FROM json_each(?3))")
            .bind(clear)
            .bind(now)
            .bind(serde_json::to_string(ids).map_err(|e| e.to_string())?)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
    }
    for (ids, sql) in [
        (sessions, "UPDATE sessions SET window_title='' WHERE id IN (SELECT value FROM json_each(?))"),
        (imports, "UPDATE import_exact_sessions SET window_title='' WHERE id IN (SELECT value FROM json_each(?))"),
    ] {
        for batch in ids.chunks(900) {
            sqlx::query(sql)
                .bind(serde_json::to_string(batch).map_err(|e| e.to_string())?)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    if edit == TitleRuleEdit::ClearHistoryAndDisableAppTitles {
        super::super::today::edit_app_in_tx(
            &mut tx,
            &snapshot,
            app.to_owned(),
            crate::AppEdit::CaptureTitles(false),
        )
        .await?;
        sqlx::query("DELETE FROM blocked_window_titles WHERE app=?")
            .bind(app)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tracking_runtime::TrackingRuntimeDataStore;
    use crate::engine::tracking::ports::TrackingDataStore;

    #[tokio::test]
    async fn detached_system_parent_preserves_blocking_and_title_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::open_database(&dir.path().join("titles.db"))
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO settings(key,value) VALUES('__app_link::editor.exe','csrss.exe');
             INSERT INTO blocked_window_titles(app,title)
               VALUES ('csrss.exe','Private'),('editor.exe','Personal');
             INSERT INTO sessions(id,app_name,exe_name,window_title,start_time,end_time,duration)
               VALUES (1,'Editor','Editor.exe','Private',100000,190000,90000);
             INSERT INTO session_title_samples(session_id,start_time,end_time,title)
               VALUES (1,100000,130000,'Private'),(1,130000,160000,'Personal'),(1,160000,190000,'Public');",
        ).execute(&pool).await.unwrap();
        let policy =
            crate::data::repositories::tracker_settings::app_title_policy(&pool, "Editor.exe")
                .await
                .unwrap();
        assert_eq!(
            policy.blocked.unwrap().titles,
            ["Private".into(), "Personal".into()].into()
        );
        let q = ActivityQueries::new(pool.clone()).with_title_aliases(|| Ok(AliasMap::new()));
        let report = q.title_usage(None, Locale::EnUs, None).await.unwrap();
        assert_eq!(report.rows.len(), 1);
        assert_eq!(report.rows[0].app, "editor.exe");
        assert_eq!(report.rows[0].title, "Public");
        assert!(q
            .title_intervals(None, "editor.exe", "Private", Locale::EnUs, None)
            .await
            .unwrap()
            .is_empty());
        let rules = q.blocked_titles(Locale::EnUs).await.unwrap();
        assert_eq!(rules.len(), 2);
        assert!(rules.iter().all(|rule| rule.has_records));
        q.edit_title_rule("csrss.exe", "Private", TitleRuleEdit::ClearHistory)
            .await
            .unwrap();
        let titles: Vec<String> =
            sqlx::query_scalar("SELECT title FROM session_title_samples ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(titles, ["", "Personal", "Public"]);
    }

    #[tokio::test]
    async fn clean_history_waits_only_for_matching_sessions_with_pending_names() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::open_database(&dir.path().join("title-names.db"))
            .await
            .unwrap();
        let store = TrackingRuntimeDataStore::new(pool.clone());
        let q = ActivityQueries::new(pool.clone());
        let aliases = AliasMap::new();
        let app = "editor.exe";
        let title = "Budget";

        let pending = store
            .start_session(app, "Budget - Workspace", 100, 100)
            .await
            .unwrap()
            .unwrap();
        store
            .refresh_active_session_metadata(app, "Other", 110)
            .await
            .unwrap();
        store.end_active_sessions(120).await.unwrap();
        let abandoned = store
            .start_session(app, "Budget - Draft", 130, 130)
            .await
            .unwrap()
            .unwrap();
        drop(abandoned);
        store.end_active_sessions(140).await.unwrap();
        let _unrelated = store
            .start_session(app, "Other - Workspace", 150, 150)
            .await
            .unwrap()
            .unwrap();

        let apply = async |change| {
            edit(
                &q,
                app,
                title,
                change,
                &aliases,
                &store.pending_session_names(),
            )
            .await
        };
        assert!(apply(TitleRuleEdit::Block {
            clear_history: true
        })
        .await
        .is_err());
        assert!(q.blocked_titles(Locale::EnUs).await.unwrap().is_empty());
        apply(TitleRuleEdit::Block {
            clear_history: false,
        })
        .await
        .unwrap();
        assert!(apply(TitleRuleEdit::ClearHistory).await.is_err());
        assert!(pending("Workspace".into()).await.unwrap());
        apply(TitleRuleEdit::ClearHistory).await.unwrap();

        let titles: Vec<String> =
            sqlx::query_scalar("SELECT title FROM session_title_samples ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(titles, ["", "Other", "Budget - Draft", "Other - Workspace"]);
    }
}

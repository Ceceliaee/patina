use super::*;
use crate::platform::title_aliases::LocalTitleAliases;

// Both indexes use NOCASE. After ANALYZE SQLite can step directly to the
// next executable. Keep the actual spelling on each fact when matching titles.
pub(super) const SOURCES: &str = "SELECT DISTINCT exe_name COLLATE NOCASE FROM sessions
     UNION ALL SELECT DISTINCT exe_name COLLATE NOCASE FROM import_exact_sessions";

// A visible title is always a substring of its raw title. In a small dictionary
// we can rule out the entire sample branch cheaply. With more than 32 rules or
// 1,024 titles, go straight to the selected sessions instead of multiplying work.
// Session tails and exact imports are independent of the sample dictionary.
pub(super) const PRESENCE_SQL: &str = "WITH sources(exe) AS (SELECT value FROM json_each(?1)),
     check_samples AS (
       SELECT 1 WHERE EXISTS(SELECT 1 FROM blocked_window_titles LIMIT 1 OFFSET 32)
          OR EXISTS(SELECT 1 FROM title_dictionary LIMIT 1 OFFSET 1024)
          OR EXISTS(SELECT 1 FROM title_dictionary d CROSS JOIN blocked_window_titles b
                    WHERE instr(d.title,b.title)>0)
     ),
     native AS MATERIALIZED (
       SELECT id,exe_name,app_name,window_title FROM sessions WHERE id IN (
         SELECT id FROM sources CROSS JOIN sessions ON exe_name = sources.exe COLLATE NOCASE
       )
     )
     SELECT DISTINCT kind,0 AS id,0 AS session_id,exe,name,raw FROM (
       SELECT 0 AS kind,exe_name AS exe,app_name AS name,window_title AS raw
       FROM native
       WHERE window_title <> ''
         AND (?2 IS NULL OR instr(window_title,?2)>0)
       UNION ALL SELECT 0,s.exe_name,s.app_name,t.title
       FROM check_samples CROSS JOIN native s
       CROSS JOIN session_title_samples t ON t.session_id=s.id
       WHERE t.title <> ''
         AND (?2 IS NULL OR instr(t.title,?2)>0)
       UNION ALL SELECT 2,exe_name,app_name,window_title
       FROM sources CROSS JOIN import_exact_sessions ON exe_name = sources.exe COLLATE NOCASE
       WHERE window_title <> ''
         AND (?2 IS NULL OR instr(window_title,?2)>0)
     )";

pub(in crate::recording) async fn history(
    q: &ActivityQueries,
    requested: Vec<(String, String)>,
) -> Result<BTreeSet<(String, String)>, String> {
    if requested.is_empty() {
        return Ok(BTreeSet::new());
    }
    let aliases = q.checked_title_aliases().await.ok();
    let mut tx = q.pool.begin().await.map_err(|e| e.to_string())?;
    let all = load_keys(&mut tx).await?;
    let mut keys = Keys::new();
    for (app, title) in requested {
        if all.get(&app).is_some_and(|rules| rules.contains(&title)) {
            keys.entry(app).or_default().insert(title);
        }
    }
    let total: usize = keys.values().map(BTreeSet::len).sum();
    let mut found = BTreeSet::new();
    if total > 0 {
        let snapshot = load_classification_snapshot(&mut *tx).await?;
        visit_matching(
            &mut tx,
            &keys,
            &snapshot,
            aliases.as_deref(),
            Scope::Presence,
            &BTreeSet::new(),
            |app, title, _| {
                found.insert((app.to_owned(), title.to_owned()));
                found.len() == total
            },
        )
        .await?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(found)
}

// Bound the work before opening the dialog, even for a common title shared by
// many programs. An inconclusive probe must never disable cleanup permanently.
const CANDIDATES: &str = "SELECT b.app,b.title,s.exe_name,s.app_name
     FROM (SELECT app,title FROM blocked_window_titles LIMIT 32) b
     CROSS JOIN sessions s ON s.id=(
       SELECT hit.id FROM (
         SELECT session_id FROM session_title_samples
         WHERE title=b.title ORDER BY id DESC LIMIT 256
       ) t CROSS JOIN sessions hit ON hit.id=t.session_id
       WHERE hit.exe_name=b.app COLLATE NOCASE LIMIT 1
     )";

async fn candidates(
    db: &mut SqliteConnection,
    snapshot: &ClassificationSnapshot,
    aliases: &AliasMap,
    keys: &Keys,
) -> Result<Keys, String> {
    let hits: Vec<(String, String, String, String)> = sqlx::query_as(CANDIDATES)
        .fetch_all(db)
        .await
        .map_err(|e| e.to_string())?;
    let mut found = Keys::new();
    for (app, raw, exe, name) in hits {
        let owner = snapshot.app_owner(&exe);
        if !snapshot.title_rule_owners(&exe, &owner).any(|k| k == app) {
            continue;
        }
        let names = super::super::source_names(snapshot, &exe, &name, true, aliases);
        if let Some(visible) = names.visible(&raw) {
            for title in matches(&keys[&app], visible, false) {
                found.entry(app.clone()).or_default().insert(title.into());
            }
        }
    }
    Ok(found)
}

pub(in crate::recording) async fn list(
    q: &ActivityQueries,
    locale: Locale,
    aliases: &LocalTitleAliases,
) -> Result<Vec<BlockedTitle>, String> {
    let mut tx = q.pool.begin().await.map_err(|e| e.to_string())?;
    let keys = load_keys(&mut tx).await?;
    if keys.is_empty() {
        return Ok(vec![]);
    }
    let snapshot = load_classification_snapshot(&mut *tx).await?;
    let unnamed: BTreeSet<_> = keys
        .keys()
        .filter(|app| {
            snapshot.app_appearance(app).0.is_none()
                && snapshot.tracked_app_owner(app).as_ref() == Some(*app)
        })
        .collect();
    let mut observed = BTreeMap::new();
    if !unnamed.is_empty() {
        // Older executable names can include quotes or surrounding whitespace.
        let spellings: Vec<String> = sqlx::query_scalar(SOURCES)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
        let targets: Vec<_> = spellings
            .into_iter()
            .filter(|exe| unnamed.contains(&canonical_exe(exe)))
            .collect();
        // Collect row IDs from the covering index first. Reading interleaved
        // applications in row ID order avoids reloading pages for each app.
        let names: Vec<(String, String)> = sqlx::query_as(
            "WITH targets(exe) AS (SELECT DISTINCT value COLLATE NOCASE FROM json_each(?1))
             SELECT exe_name, MAX(app_name) FROM (
                SELECT DISTINCT exe_name,app_name FROM sessions WHERE id IN (
                    SELECT id FROM targets CROSS JOIN sessions ON exe_name=exe COLLATE NOCASE
                )
                UNION ALL SELECT DISTINCT exe_name,app_name FROM import_exact_sessions WHERE id IN (
                    SELECT id FROM targets CROSS JOIN import_exact_sessions ON exe_name=exe COLLATE NOCASE
                )
             ) GROUP BY exe_name ORDER BY exe_name COLLATE BINARY",
        )
        .bind(serde_json::to_string(&targets).map_err(|e| e.to_string())?)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        observed.extend(
            names
                .into_iter()
                .map(|(exe, name)| (canonical_exe(&exe), name)),
        );
    }
    let found = match aliases.available_for_capture() {
        // The optional shortcut cannot decide a negative result. Let the full
        // read report a retryable history error if samples are unavailable.
        Some(aliases) => candidates(&mut tx, &snapshot, &aliases, &keys)
            .await
            .unwrap_or_default(),
        None => Keys::new(),
    };
    tx.commit().await.map_err(|e| e.to_string())?;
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
                has_records: found
                    .get(&app)
                    .and_then(|set| set.contains(&title).then_some(true)),
                captures_titles,
                title,
            });
        }
    }
    rows.sort_by(|a, b| (&a.name, &a.title, &a.app).cmp(&(&b.name, &b.title, &b.app)));
    Ok(rows)
}

use sha2::{Digest, Sha256};
use sqlx::{sqlite::SqliteConnectOptions, ConnectOptions, Connection, SqliteConnection};
use std::path::Path;

// Rows are ordered by their logical keys. The view resolves each observed title
// to its original text. JSON preserves NULLs and escapes embedded newlines.
const FACTS: &[(&str, &str)] = &[
    ("sessions", "id"),
    ("session_title_samples", "id"),
    ("web_activity_segments", "id"),
    ("web_favicon_cache", "normalized_domain"),
    ("web_activity_native_sessions", "segment_id"),
    ("anonymous_activity", "id"),
    ("anonymous_activity_live_segments", "id"),
    ("import_batches", "id"),
    ("import_exact_sessions", "id"),
    ("import_time_buckets", "id"),
    ("import_csv_activity", "fingerprint"),
    ("focus_history_groups", "group_key"),
    ("focus_history_spans", "id"),
    ("tool_pomodoro_runs", "id"),
    ("tool_pomodoro_task_completions", "run_id"),
    ("tool_daily_stats", "date_key"),
];

pub(super) struct History(Vec<(&'static str, &'static str, String)>);

impl History {
    pub(super) async fn layout(
        conn: &mut SqliteConnection,
        migrating: bool,
    ) -> Result<Self, sqlx::Error> {
        let mut facts = Vec::new();
        for &(table, key) in FACTS {
            if migrating && table == "web_favicon_cache" {
                continue;
            }
            let mut columns: Vec<String> =
                sqlx::query_scalar("SELECT name FROM pragma_table_info(?) ORDER BY cid")
                    .bind(table)
                    .fetch_all(&mut *conn)
                    .await?;
            if columns.is_empty() {
                return Err(sqlx::Error::Protocol(format!(
                    "missing history table {table}"
                )));
            }
            if migrating && table == "web_activity_segments" {
                columns.retain(|c| c != "favicon_url");
            }
            let columns = columns
                .iter()
                .map(|name| format!("t.\"{}\"", name.replace('"', "\"\"")))
                .collect::<Vec<_>>()
                .join(",");
            facts.push((table, key, columns));
        }
        Ok(Self(facts))
    }

    pub(super) async fn digest(
        &self,
        conn: &mut SqliteConnection,
    ) -> Result<[u8; 32], sqlx::Error> {
        let mut hash = Sha256::new();
        for (table, key, columns) in &self.0 {
            let batch = |predicate| {
                format!("SELECT group_concat(payload,char(10) ORDER BY k),cast(max(k) AS text),count(k)=count(*) FROM
            (SELECT t.{key} AS k,json_array({columns}) AS payload FROM {table} t {predicate} ORDER BY t.{key} LIMIT 256)")
            };
            hash.update(table.as_bytes());
            let first = batch(String::new());
            let next = batch(format!("WHERE t.{key}>?"));
            let mut after: Option<String> = None;
            loop {
                let q = if let Some(ref cursor) = after {
                    sqlx::query_as(sqlx::AssertSqlSafe(next.as_str())).bind(cursor)
                } else {
                    sqlx::query_as(sqlx::AssertSqlSafe(first.as_str()))
                };
                let (block, last, keys_present): (Option<String>, Option<String>, bool) =
                    q.fetch_one(&mut *conn).await?;
                if !keys_present || (after.is_some() && after == last) {
                    return Err(sqlx::Error::Protocol(format!(
                        "invalid history key in {table}"
                    )));
                }
                let (Some(block), Some(last)) = (block, last) else {
                    break;
                };
                hash.update((block.len() as u64).to_le_bytes());
                hash.update(block.as_bytes());
                after = Some(last);
            }
        }
        Ok(hash.finalize().into())
    }
}

pub(super) async fn reopen(path: &Path) -> Result<[u8; 32], String> {
    let mut conn = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .create_if_missing(false)
        .connect()
        .await
        .map_err(|e| format!("reopen compacted database: {e}"))?;
    let mut tx = conn.begin().await.map_err(|e| e.to_string())?;
    let integrity: Vec<String> = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    if integrity != ["ok"] {
        return Err("compacted database failed integrity_check".into());
    }
    if sqlx::query("PRAGMA foreign_key_check")
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| e.to_string())?
        .is_some()
    {
        return Err("compacted database failed foreign_key_check".into());
    }
    let result = History::layout(&mut tx, false)
        .await
        .map_err(|e| e.to_string())?
        .digest(&mut tx)
        .await
        .map_err(|e| format!("validate reopened history: {e}"))?;
    tx.commit().await.map_err(|e| e.to_string())?;
    conn.close().await.map_err(|e| e.to_string())?;
    Ok(result)
}

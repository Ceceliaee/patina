use crate::domain::classification::canonical_exe;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

pub(super) const NORMALIZED_KEY_SQL: &str = "CASE WHEN LOWER(TRIM(exe_name, ' \"')) LIKE '%.%'
          THEN LOWER(TRIM(exe_name, ' \"'))
          ELSE LOWER(TRIM(exe_name, ' \"')) || '.exe' END";

pub(super) struct Source {
    table: &'static str,
    pub rank: i64,
    pub facts: &'static str,
}

// Keep the time index's NOCASE seek. The caller checks the original spelling
// before applying tracking rules, including for quoted and extensionless names.
pub(super) const SOURCES: [Source; 3] = [
    Source {
        table: "sessions",
        rank: 0,
        facts: "SELECT id, exe_name, app_name, window_title, start_time FROM sessions
                WHERE exe_name = ? COLLATE NOCASE ORDER BY start_time DESC, id DESC",
    },
    Source {
        table: "import_exact_sessions",
        rank: 1,
        facts: "SELECT id, exe_name, app_name, window_title, start_time FROM import_exact_sessions
                WHERE exe_name = ? COLLATE NOCASE ORDER BY start_time DESC, id DESC",
    },
    Source {
        table: "import_time_buckets",
        rank: 2,
        facts: "SELECT id, exe_name, app_name, '', bucket_start_time FROM import_time_buckets
                WHERE exe_name = ? COLLATE NOCASE ORDER BY bucket_start_time DESC, id DESC",
    },
];

impl Source {
    fn names_sql(&self) -> String {
        let table = self.table;
        // Each MIN advances directly to the next spelling in (exe_name, app_name).
        // The catalog picks the most recent eligible name, whereas classification
        // has always used the binary maximum, including for disabled applications.
        format!(
            "WITH RECURSIVE names(exe_name) AS (
                SELECT MIN(exe_name) FROM {table}
                UNION ALL
                SELECT (SELECT MIN(exe_name) FROM {table} WHERE exe_name > n.exe_name)
                FROM names n WHERE n.exe_name IS NOT NULL
             )
             SELECT exe_name, (SELECT MAX(app_name) FROM {table} WHERE exe_name = n.exe_name)
             FROM names n WHERE exe_name IS NOT NULL AND (?1 IS NULL OR {NORMALIZED_KEY_SQL} = ?1)"
        )
    }

    pub(super) async fn names(
        &self,
        db: &mut SqliteConnection,
        catalog_key: Option<&str>,
    ) -> Result<Vec<(String, String)>, String> {
        sqlx::query_as(sqlx::AssertSqlSafe(self.names_sql()))
            .bind(catalog_key)
            .fetch_all(db)
            .await
            .map_err(|e| format!("read application names from {}: {e}", self.table))
    }
}

pub(crate) async fn classification_names(
    db: &mut SqliteConnection,
) -> Result<BTreeMap<String, String>, String> {
    let mut names = BTreeMap::<String, String>::new();
    for source in SOURCES {
        for (exe, name) in source.names(db, None).await? {
            let fallback = names.entry(canonical_exe(&exe)).or_default();
            if name > *fallback {
                *fallback = name;
            }
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Executor, Row};

    #[tokio::test]
    async fn identity_queries_seek_between_spellings_and_read_facts_by_executable() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::open_database(&dir.path().join("lookup.db"))
            .await
            .unwrap();
        for source in SOURCES {
            for (sql, expected) in [
                (source.names_sql(), "exe_name>?"),
                (source.facts.to_string(), "exe_name=?"),
            ] {
                let plan = sqlx::query(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {sql}")))
                    .bind("editor.exe")
                    .fetch_all(&pool)
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|r| r.get::<String, _>("detail"))
                    .collect::<Vec<_>>();
                assert!(
                    plan.iter()
                        .any(|row| row.contains(source.table) && row.contains(expected)),
                    "{plan:?}"
                );
                assert!(
                    !plan
                        .iter()
                        .any(|row| row.contains(&format!("SCAN {}", source.table))),
                    "{plan:?}"
                );
            }
        }
        pool.close().await;
    }

    #[tokio::test]
    async fn rules_preserve_binary_maximum_overrides_and_links_across_catalog_refreshes() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::open_database(&dir.path().join("rules.db"))
            .await
            .unwrap();
        let service = crate::Classification::new(pool.clone());
        pool.execute(r#"INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration)
            VALUES ('Zulu','"Editor.EXE"',0,10,10), ('Alpha','editor.exe',10,20,10);
            INSERT INTO settings(key,value) VALUES ('__app_override::disabled.exe','{"enabled":false}'),
                ('__app_link::member.exe','host.exe');
            INSERT INTO import_batches(id,imported_at,source_name,source_kind,source_fingerprint,exact_session_count,hour_bucket_count)
                VALUES('batch',1,'file.csv','patina-csv','source',1,1);
            INSERT INTO import_exact_sessions(batch_id,fingerprint,app_name,exe_name,start_time,end_time,duration)
                VALUES('batch','exact','Zoom','Editor.exe',30,40,10);
            INSERT INTO import_time_buckets(batch_id,fingerprint,app_name,exe_name,bucket_start_time,duration)
                VALUES('batch','bucket','Bucket','Reader.com',0,100)"#).await.unwrap();
        for refreshed in [false, true] {
            if refreshed {
                super::super::catalog::maintain_once(&pool).await.unwrap();
            }
            let rules = service.load_classification_rules().await.unwrap();
            let apps: BTreeMap<_, _> = rules.apps.iter().map(|a| (a.exe.as_str(), a)).collect();
            assert_eq!(apps["editor.exe"].name, "Zulu");
            assert_eq!(apps["reader.com"].name, "Bucket");
            assert!(!apps["disabled.exe"].track);
            assert_eq!(rules.app_links["member.exe"], "host.exe");
        }
        pool.execute("DELETE FROM sessions WHERE start_time=0")
            .await
            .unwrap();
        let rules = service.load_classification_rules().await.unwrap();
        assert_eq!(
            rules
                .apps
                .iter()
                .find(|a| a.exe == "editor.exe")
                .unwrap()
                .name,
            "Zoom"
        );
        pool.execute("DELETE FROM import_batches").await.unwrap();
        let rules = service.load_classification_rules().await.unwrap();
        assert_eq!(
            rules
                .apps
                .iter()
                .find(|a| a.exe == "editor.exe")
                .unwrap()
                .name,
            "Alpha"
        );
        assert!(!rules.apps.iter().any(|a| a.exe == "reader.com"));
        pool.close().await;
    }
}

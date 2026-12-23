use super::*;
use crate::domain::web_links::{group_domain, registrable_domain, resolve_owner};
use std::collections::BTreeSet;

/// Read recent facts plus only the metadata needed by their statistical owners.
/// Cached favicon candidates use indexed per-domain history, not a whole-history scan.
pub(crate) async fn recent_snapshot_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    start: i64,
    end: i64,
    now: i64,
) -> Result<WebLinksSnapshot, String> {
    let segments = read_segments_in_tx(tx, start, end, now).await?;
    let rules = load_in_tx(tx).await?;
    let all_overrides = read_overrides_in_tx(tx).await?;
    let mut domains: BTreeSet<String> = segments
        .iter()
        .map(|row| row.normalized_domain.clone())
        .collect();
    let owners: BTreeSet<String> = domains
        .iter()
        .map(|domain| resolve_owner(domain, &rules))
        .collect();
    let cached = icon_domains(tx, &owners, &rules).await?;
    let mut totals = BTreeMap::new();
    let mut favicons = BTreeMap::new();
    for (domain, total, icon) in totals::icons_for_domains(tx, &cached).await? {
        domains.insert(domain.clone());
        totals.insert(domain.clone(), total);
        favicons.insert(domain, icon);
    }
    let roots: BTreeMap<String, String> = domains
        .iter()
        .filter_map(|domain| registrable_domain(domain).map(|root| (domain.clone(), root)))
        .collect();
    let rules = rules
        .into_iter()
        .filter(|(root, _)| roots.values().any(|value| value == root))
        .collect();
    let overrides = all_overrides
        .into_iter()
        .filter(|(domain, _)| domains.contains(domain))
        .collect();
    let anonymous_activity = super::super::anonymous_activity::read_range_tx(tx, start, end)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|row| row.is_web)
        .collect();
    Ok(WebLinksSnapshot {
        segments: Some(segments),
        anonymous_activity: Some(anonymous_activity),
        rules,
        overrides,
        domains: domains.into_iter().collect(),
        roots,
        totals,
        favicons,
    })
}

async fn icon_domains(
    tx: &mut Transaction<'_, Sqlite>,
    owners: &BTreeSet<String>,
    rules: &WebLinkRules,
) -> Result<Vec<String>, String> {
    let roots: Vec<_> = owners.iter().filter_map(|key| group_domain(key)).collect();
    if roots.is_empty() {
        // Ungrouped hosts and explicit exceptions are already exact keys.
        return Ok(owners.iter().cloned().collect());
    }
    // Narrow small views on the covering index. Keep noncanonical legacy keys for
    // IDNA normalization. A large list of suffix tests would multiply scan cost.
    let mut query =
        sqlx::QueryBuilder::<Sqlite>::new("SELECT normalized_domain FROM web_favicon_cache");
    if roots.len() <= 4 {
        let exact: Vec<_> = owners
            .iter()
            .filter(|k| group_domain(k).is_none())
            .chain(&roots)
            .collect();
        query
            .push(" WHERE normalized_domain IN (SELECT value FROM json_each(")
            .push_bind(serde_json::to_string(&exact).map_err(|e| e.to_string())?)
            .push(")) OR normalized_domain GLOB '*[^a-z0-9.-]*' OR normalized_domain GLOB '*.'");
        for root in roots {
            query
                .push(" OR normalized_domain GLOB ")
                .push_bind(format!("*.{root}"));
        }
    }
    let mut candidates: Vec<String> = query
        .build_query_scalar()
        .fetch_all(&mut **tx)
        .await
        .map_err(|error| error.to_string())?;
    candidates.retain(|domain| owners.contains(&resolve_owner(domain, rules)));
    Ok(candidates)
}

impl WebLinksSnapshot {
    pub(crate) fn owner_icons(&self, enabled: impl Fn(&str) -> bool) -> BTreeMap<String, &String> {
        let mut best = BTreeMap::new();
        // BTreeMap traversal keeps the first domain in lexical order on a tie.
        for (domain, icon) in &self.favicons {
            let Some(&total) = self.totals.get(domain) else {
                continue;
            };
            if !enabled(domain) {
                continue;
            }
            let rank = (
                crate::domain::web_activity::is_embedded_favicon(icon),
                total,
            );
            let entry = best
                .entry(resolve_owner(domain, &self.rules))
                .or_insert((rank, icon));
            if rank > entry.0 {
                *entry = (rank, icon);
            }
        }
        best.into_iter()
            .map(|(key, (_, icon))| (key, icon))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::sqlite_pool::prepare_pool_schema;
    use sqlx::{sqlite::SqlitePoolOptions, Executor};
    use std::path::Path;

    #[tokio::test]
    #[ignore = "compare candidate selection on a synthetic favicon index"]
    async fn measure_icon_candidates() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        prepare_pool_schema(&pool, Path::new(":memory:"))
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        let rules = WebLinkRules::default();
        let owners = BTreeSet::from([resolve_owner("today.example.com", &rules)]);
        for size in [1, 1000, 10000] {
            sqlx::query("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?)
                INSERT OR IGNORE INTO web_favicon_cache(normalized_domain,favicon_url,updated_at)
                SELECT CASE WHEN i=1 THEN 'old.example.com' ELSE i||'.example.org' END,'icon',0 FROM n")
                .bind(size).execute(&mut *tx).await.unwrap();
            for narrow in [false, true] {
                let mut times = Vec::new();
                for _ in 0..7 {
                    let start = std::time::Instant::now();
                    let keys = if narrow {
                        icon_domains(&mut tx, &owners, &rules).await.unwrap()
                    } else {
                        let mut keys: Vec<String> = sqlx::query_scalar(
                            "SELECT normalized_domain FROM web_favicon_cache WHERE ?",
                        )
                        .bind(!owners.is_empty())
                        .fetch_all(&mut *tx)
                        .await
                        .unwrap();
                        assert_eq!(keys.len(), size as usize);
                        keys.retain(|domain| owners.contains(&resolve_owner(domain, &rules)));
                        keys
                    };
                    times.push(start.elapsed());
                    assert_eq!(keys, ["old.example.com"]);
                }
                times.sort();
                eprintln!("cached={size} narrow={narrow} median={:?}", times[3]);
            }
        }
    }

    #[tokio::test]
    async fn grouped_icons_keep_historical_members_and_respect_visibility() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        prepare_pool_schema(&pool, Path::new(":memory:"))
            .await
            .unwrap();
        pool.execute("WITH hosts(name,started,stopped) AS (VALUES
            ('today.example.com',1000,2000),('old.example.com',10000,40000),
            ('tie.example.com',10000,40000),('other.example.org',5000,60000))
            INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,
            domain,normalized_domain,start_time,end_time,duration,created_at,updated_at)
            SELECT 'test','edge','msedge.exe',name,name,started,stopped,stopped-started,started,stopped FROM hosts;
            INSERT INTO web_favicon_cache(normalized_domain,favicon_url,updated_at)
            SELECT normalized_domain,normalized_domain,0 FROM web_activity_segments;").await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let mut snapshot = recent_snapshot_in_tx(&mut tx, 1000, 2000, 90000)
            .await
            .unwrap();
        assert_eq!(snapshot.segments.as_ref().unwrap().len(), 1);
        assert_eq!(snapshot.favicons.len(), 3);
        let owner = resolve_owner("today.example.com", &snapshot.rules);
        assert_eq!(snapshot.owner_icons(|_| true)[&owner], "old.example.com");
        assert_eq!(
            snapshot.owner_icons(|host| host != "old.example.com")[&owner],
            "tie.example.com"
        );
        snapshot.totals.remove("old.example.com");
        assert_eq!(snapshot.owner_icons(|_| true)[&owner], "tie.example.com");
        assert!(snapshot.owner_icons(|_| false).is_empty());
        let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGNQSDjwH4QZYAwASvQI/dnllI8AAAAASUVORK5CYII=";
        snapshot
            .favicons
            .insert("today.example.com".into(), png.into());
        assert_eq!(snapshot.owner_icons(|_| true)[&owner], png);
        assert_eq!(
            snapshot.owner_icons(|host| host != "today.example.com")[&owner],
            "tie.example.com"
        );
        let mut draft = crate::domain::WebsiteRuleDraft {
            domains: snapshot.totals.keys().cloned().collect(),
            favicons: snapshot.favicons.clone(),
            totals: snapshot.totals.clone(),
            ..Default::default()
        };
        assert_eq!(draft.cards()[0].favicon.as_deref(), Some(png));
        draft.set_member("today.example.com", false, false);
        assert_eq!(draft.cards()[0].favicon.as_deref(), Some("tie.example.com"));
        let rules = serde_json::from_str(
            r#"{"example.com":{"version":2,"exceptions":["old.example.com"]}}"#,
        )
        .unwrap();
        let mut selected = icon_domains(&mut tx, &BTreeSet::from([owner]), &rules)
            .await
            .unwrap();
        selected.sort();
        assert_eq!(selected, ["tie.example.com", "today.example.com"]);
        assert_eq!(
            icon_domains(&mut tx, &BTreeSet::from(["old.example.com".into()]), &rules)
                .await
                .unwrap(),
            ["old.example.com"]
        );
        assert!(icon_domains(&mut tx, &BTreeSet::new(), &rules)
            .await
            .unwrap()
            .is_empty());
        tx.commit().await.unwrap();
        pool.close().await;
    }

    #[tokio::test]
    async fn activity_snapshots_bound_open_observations_and_load_domain_icons() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        prepare_pool_schema(&pool, Path::new(":memory:"))
            .await
            .unwrap();
        pool.execute("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,start_time,end_time,duration,created_at,updated_at)
        VALUES('test','edge','msedge.exe','example.test','example.test',0,NULL,NULL,0,1000),
              ('test','edge','msedge.exe','closed.test','closed.test',50000,51000,1000,50000,51000);
        INSERT INTO web_favicon_cache(normalized_domain,favicon_url,updated_at) VALUES('example.test','data:image/test',0);")
        .await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let snapshot = recent_snapshot_in_tx(&mut tx, 0, 60_000, 90_000)
            .await
            .unwrap();
        let segments = snapshot.segments.unwrap();
        assert_eq!(segments.len(), 2);
        assert_eq!(
            (segments[0].end_time, segments[0].duration),
            (46_000, 46_000)
        );
        assert!(segments[0].favicon_url.is_none());
        assert_eq!(snapshot.favicons["example.test"], "data:image/test");
        for (start, end) in [(46_000, 50_000), (51_000, 60_000)] {
            assert!(read_segments_in_tx(&mut tx, start, end, 90_000)
                .await
                .unwrap()
                .is_empty());
        }
        let names = vec!["example.test".into(), "reader's.test".into()];
        let icons = totals::icons_for_domains(&mut tx, &names).await.unwrap();
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].0, "example.test");
        tx.commit().await.unwrap();
        pool.close().await;
    }
}

use super::*;
use crate::domain::web_links::{registrable_domain, resolve_owner};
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
    // The primary key covers this scan. Read the icon payload only for a visible owner.
    let mut cached: Vec<String> =
        sqlx::query_scalar("SELECT normalized_domain FROM web_favicon_cache WHERE ?")
            .bind(!owners.is_empty())
            .fetch_all(&mut **tx)
            .await
            .map_err(|error| error.to_string())?;
    cached.retain(|domain| owners.contains(&resolve_owner(domain, &rules)));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::sqlite_pool::prepare_pool_schema;
    use sqlx::{sqlite::SqlitePoolOptions, Executor};
    use std::path::Path;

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

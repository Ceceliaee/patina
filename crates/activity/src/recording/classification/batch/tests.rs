use super::*;
use serde_json::json;

fn plan(rows: &BTreeMap<String, Object>) -> Plan {
    serde_json::from_value(json!({"profile":"test","changes":rows.values().map(|r|
        json!({"id":r.id,"from":r.from,"revision":r.revision,"create":"研发"})).collect::<Vec<_>>() })).unwrap()
}

#[tokio::test]
async fn system_processes_stay_out_of_desktop_and_cli_rules_without_deleting_history() {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::open_database(&dir.path().join("patina.db"))
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration)
           VALUES ('System','CSRSS.EXE',100,200,100),('Editor','editor.exe',200,300,100);
           INSERT INTO import_batches(id,imported_at,source_name,source_kind,
               source_fingerprint,exact_session_count,hour_bucket_count)
           VALUES ('batch',1,'fixture','csv','batch',1,1);
           INSERT INTO import_exact_sessions(batch_id,fingerprint,app_name,exe_name,
               window_title,start_time,end_time,duration)
           VALUES ('batch','installer','Installer','Msiexec.exe','',300,400,100);
           INSERT INTO import_time_buckets(batch_id,fingerprint,app_name,exe_name,bucket_start_time,duration)
           VALUES ('batch','host','Host','dllhost',0,100);
           INSERT INTO settings(key,value) VALUES
               ('__app_override::svchost.exe','{"category":"office","track":true}'),
               ('__app_override::private.exe','{"track":false}'),
               ('__app_link::editor.exe','csrss.exe'),
               ('__app_link::ctfmon.exe','reader.exe');"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let service = Classification::new(pool.clone());
    let rules = service.load_classification_rules().await.unwrap();
    assert!(rules.app_links.is_empty());
    assert_eq!(
        rules
            .apps
            .iter()
            .map(|app| app.exe.as_str())
            .collect::<Vec<_>>(),
        ["editor.exe", "private.exe", "reader.exe"]
    );
    assert!(!rules.apps[1].track);
    let usage = crate::ActivityQueries::new(pool.clone())
        .classification_app_usage(None)
        .await
        .unwrap();
    assert_eq!(
        usage.keys().map(String::as_str).collect::<Vec<_>>(),
        ["editor.exe"]
    );
    let rows = objects(&rules);
    assert_eq!(
        rows.keys().map(String::as_str).collect::<Vec<_>>(),
        ["app:editor.exe", "app:reader.exe"]
    );
    let preview = service.batch("test", plan(&rows), None).await.unwrap();
    service
        .batch("test", plan(&rows), Some(&preview.preview))
        .await
        .unwrap();
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM sessions), (SELECT count(*) FROM import_exact_sessions),
                (SELECT count(*) FROM import_time_buckets),
                (SELECT count(*) FROM settings WHERE key IN
                    ('__app_override::svchost.exe','__app_link::editor.exe','__app_link::ctfmon.exe'))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (2, 1, 1, 3));
}

#[tokio::test]
async fn partial_conflicts_retry_and_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::open_database(&dir.path().join("patina.db"))
        .await
        .unwrap();
    let service = Classification::new(pool.clone());
    let read = || service.load_classification_rules();
    for (key, value) in [
        ("__app_override::a.exe", r#"{"displayName":"Editor"}"#),
        (
            "__app_override::b.exe",
            r#"{"displayName":"Editor","captureTitle":false}"#,
        ),
        ("__app_override::private.exe", r#"{"track":false}"#),
        ("__web_domain_override::docs.example.com", "{}"),
        ("__web_domain_override::mail.example.com", "{}"),
    ] {
        sqlx::query("INSERT INTO settings(key,value) VALUES(?,?)")
            .bind(key)
            .bind(value)
            .execute(&pool)
            .await
            .unwrap();
    }
    let original = read().await.unwrap();
    let rows = objects(&original);
    assert_eq!(rows.len(), 3, "{:?}", rows.keys());
    let preview = service.batch("test", plan(&rows), None).await.unwrap();
    assert_eq!(preview.new_categories.len(), 1);
    assert_eq!(read().await.unwrap().categories, original.categories);
    let proof = Some(preview.preview.as_str());
    assert!(service.batch("wrong", plan(&rows), proof).await.is_err());
    let mut modified = plan(&rows);
    modified.changes[0].create = Some("other name".into());
    assert!(service.batch("test", modified, proof).await.is_err());
    sqlx::query("INSERT INTO settings(key,value) VALUES('__app_override::c.exe','{}')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE settings SET value='{}' WHERE key='__app_override::a.exe'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER fail_change BEFORE INSERT ON settings WHEN NEW.key='__app_override::b.exe' BEGIN SELECT RAISE(ABORT,'test'); END").execute(&pool).await.unwrap();
    assert!(service.batch("test", plan(&rows), proof).await.is_err());
    assert_eq!(read().await.unwrap().categories, original.categories);
    sqlx::query("DROP TRIGGER fail_change")
        .execute(&pool)
        .await
        .unwrap();
    let saved = service.batch("test", plan(&rows), proof).await.unwrap();
    assert_eq!(saved.conflicts, 1);
    assert_eq!(
        saved.items.iter().map(|i| i.status).collect::<Vec<_>>(),
        ["changed", "applied", "applied"]
    );
    let again = service.batch("test", plan(&rows), proof).await.unwrap();
    assert_eq!(
        again.items.iter().map(|i| i.status).collect::<Vec<_>>(),
        ["changed", "already", "already"]
    );
    assert!(again.new_categories.is_empty());
    let after = read().await.unwrap();
    assert_eq!(after.categories.len(), original.categories.len() + 1);
    assert!(!after.apps.iter().find(|a| a.exe == "b.exe").unwrap().titles);
    assert_eq!(objects(&after)["app:c.exe"].from, "other");
    assert_eq!(after.websites.cards()[0].category, saved.items[1].to);
}

#[test]
fn plan_cannot_edit_desktop_settings() {
    for extra in ["name", "color", "track", "titles", "members"] {
        let input = json!({"profile":"p","changes":[{"id":"a","from":"other","revision":"x","to":"b",(extra):true}]});
        assert!(serde_json::from_value::<Plan>(input).is_err());
    }
}

#[tokio::test]
async fn linked_and_independent_cards_cannot_expand_during_review() {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::open_database(&dir.path().join("patina.db"))
        .await
        .unwrap();
    let service = Classification::new(pool.clone());
    sqlx::query(
        r#"INSERT INTO settings(key,value) VALUES
        ('__app_override::parent.exe','{}'),
        ('__app_override::child.exe','{}'),
        ('__app_link::child.exe','parent.exe'),
        ('__web_site::example.com','{"version":2,"exceptions":["solo.example.com"]}'),
        ('__web_domain_override::solo.example.com','{"knownDomain":true}'),
        ('__web_domain_override::work.example.com','{}'),
        ('__web_domain_override::secret.example.org','{"enabled":false}')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let original = service.load_classification_rules().await.unwrap();
    let rows = objects(&original);
    assert_eq!(rows.len(), 3, "{:?}", rows.keys());
    assert!(rows.contains_key("app:parent.exe"));
    assert!(!rows.contains_key("app:child.exe"));
    assert!(rows.contains_key("website:solo.example.com"));
    let mut duplicate = plan(&rows);
    duplicate.changes[1].id = duplicate.changes[0].id.clone();
    assert!(!duplicate.validate());
    let mut collision = plan(&rows);
    for item in &mut collision.changes {
        item.create = Some(original.categories[0].1.clone());
    }
    let preview = service.batch("test", collision, None).await.unwrap();
    assert!(preview
        .items
        .iter()
        .all(|i| i.status == "category_conflict"));
    assert!(preview.new_categories.is_empty());
    let preview = service.batch("test", plan(&rows), None).await.unwrap();
    sqlx::query(
        "INSERT INTO settings(key,value) VALUES
        ('__web_domain_override::new.example.com','{}'),
        ('__app_link::second.exe','parent.exe')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM settings WHERE key='__web_domain_override::solo.example.com'")
        .execute(&pool)
        .await
        .unwrap();
    let blocked = service
        .batch("test", plan(&rows), Some(&preview.preview))
        .await
        .unwrap();
    assert_eq!(blocked.conflicts, 3);
    for i in blocked.items {
        assert_eq!(
            i.status,
            if i.id == "website:solo.example.com" {
                "missing"
            } else {
                "changed"
            }
        );
    }
    assert!(blocked.new_categories.is_empty() && !blocked.changes_history);
    let current = service.load_classification_rules().await.unwrap();
    assert_eq!(current.categories, original.categories);
    assert!(objects(&current).values().all(|r| r.from == "other"));
}

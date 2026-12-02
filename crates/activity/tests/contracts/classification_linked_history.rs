use super::Error;
use base64::Engine;
use chrono::{Local, TimeZone};
use patina_activity::{open_database, ActivityQueries, AppLinkEdit, Classification, Locale};
use std::collections::BTreeMap;

#[tokio::test]
async fn a_category_named_after_an_app_keeps_its_own_history_color() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("legend-colors.db")).await?;
    let day = Local
        .with_ymd_and_hms(2024, 4, 9, 12, 0, 0)
        .single()
        .unwrap()
        .timestamp_millis();
    for (i, exe) in ["alpha.exe", "design.exe"].into_iter().enumerate() {
        let start = day + i as i64 * 120_000;
        sqlx::query("INSERT INTO sessions(exe_name,app_name,window_title,start_time,end_time,duration) VALUES(?,?,'',?,?,120000)")
            .bind(exe).bind(exe).bind(start).bind(start + 120_000).execute(&db).await?;
    }
    let classification = Classification::new(db.clone());
    let rules = classification.load_classification_rules().await?;
    let mut alpha = rules
        .apps
        .into_iter()
        .find(|r| r.exe == "alpha.exe")
        .unwrap();
    alpha.category = "custom:category_design".into();
    classification
        .save_classification_rules(
            vec![alpha],
            None,
            vec![],
            vec![patina_activity::CategoryEdit {
                id: "custom:category_design".into(),
                previous: None,
                previous_color: None,
                label: "design.exe".into(),
                color: Some("#123456".into()),
                replacement: None,
            }],
        )
        .await?;
    let history = ActivityQueries::new(db)
        .history_source(day, None, false, false, Locale::EnUs, None)
        .await?;
    assert!(history
        .categories
        .iter()
        .any(|(name, duration)| name == "design.exe" && *duration == 120_000));
    assert_eq!(
        history.app_source_color("design.exe", None),
        patina_activity::default_app_color("design.exe")
    );
    assert_eq!(history.category_source_color("design.exe"), 0x123456);
    let frame = serde_json::to_value(&history)?;
    assert_eq!(
        frame["category_colors"],
        serde_json::json!({"design.exe":0x123456})
    );
    let recovered: patina_activity::HistoryDay = serde_json::from_value(frame)?;
    assert_eq!(recovered.category_source_color("design.exe"), 0x123456);
    Ok(())
}

#[tokio::test]
async fn a_category_named_after_a_site_preserves_both_colors_in_window_responses(
) -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let db = open_database(&dir.path().join("site-colors.db")).await?;
    let day = Local
        .with_ymd_and_hms(2024, 4, 9, 12, 0, 0)
        .single()
        .unwrap()
        .timestamp_millis();
    for (i, domain) in ["192.0.2.10", "192.0.2.11"].into_iter().enumerate() {
        let at = day + i as i64 * 120_000;
        sqlx::query("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,start_time,end_time,duration,created_at,updated_at) VALUES('test','chrome','chrome.exe',?1,?1,?2,?3,120000,?2,?3)")
            .bind(domain).bind(at).bind(at + 120_000).execute(&db).await?;
    }
    let wanted = "192.0.2.11";
    let queries = ActivityQueries::new(db.clone());
    let read = || queries.history_source(day, None, false, true, Locale::EnUs, None);
    let before = read().await?;
    let expected_site = before.app_source_color(wanted, None);
    assert_ne!(expected_site, 0x155777);
    let former_frame = serde_json::to_value(&before)?;
    assert!(former_frame.get("category_colors").is_none());
    let legacy: patina_activity::HistoryDay = serde_json::from_value(former_frame)?;
    assert_eq!(
        legacy.category_source_color(&before.categories[0].0),
        before.colors[&before.categories[0].0]
    );
    let classification = Classification::new(db.clone());
    classification
        .save_classification_rules(
            vec![],
            None,
            vec![],
            vec![patina_activity::CategoryEdit {
                id: "custom:category_web".into(),
                previous: None,
                previous_color: None,
                label: wanted.into(),
                color: Some("#155777".into()),
                replacement: None,
            }],
        )
        .await?;
    sqlx::query("INSERT INTO settings(key,value) VALUES('__web_domain_override::192.0.2.10',?)")
        .bind(r#"{"category":"custom:category_web"}"#)
        .execute(&db)
        .await?;
    let after = read().await?;
    assert!(after
        .categories
        .iter()
        .any(|(label, duration)| label == wanted && *duration == 120_000));
    assert_eq!(after.app_source_color(wanted, None), expected_site);
    assert_eq!(after.category_source_color(wanted), 0x155777);
    assert_eq!(after.category_colors.len(), 1);
    Ok(())
}

#[tokio::test]
async fn reopening_linked_apps_preserves_parent_icons_and_actual_detail_names() -> Result<(), Error>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("linked-history.db");
    let db = open_database(&path).await?;
    let start = Local
        .with_ymd_and_hms(2024, 4, 9, 12, 0, 0)
        .single()
        .unwrap()
        .timestamp_millis();
    let sources = [
        ("root.exe", "Root on disk", [10, 20, 30, 255]),
        ("worker.exe", "Worker on disk", [35, 45, 55, 255]),
        ("render.exe", "Renderer on disk", [60, 70, 80, 255]),
    ];
    let mut expected_icons = BTreeMap::new();
    for (i, (exe, name, pixels)) in sources.into_iter().enumerate() {
        let time = start + i as i64 * 120_000;
        sqlx::query("INSERT INTO sessions(exe_name,app_name,window_title,start_time,end_time,duration) VALUES(?,?,'',?,?,120000)")
            .bind(exe).bind(name).bind(time).bind(time + 120_000).execute(&db).await?;
        let png = patina_activity::icon_png_from_bgra(&pixels.repeat(256), 16, 16).unwrap();
        sqlx::query("INSERT INTO icon_cache(exe_name,icon_base64) VALUES(?,?)")
            .bind(exe)
            .bind(base64::engine::general_purpose::STANDARD.encode(&png))
            .execute(&db)
            .await?;
        expected_icons.insert(exe.to_owned(), png);
    }
    let classification = Classification::new(db.clone());
    let rules = classification.load_classification_rules().await?;
    let mut edits = Vec::new();
    for (exe, alias) in [("root.exe", "Root alias"), ("worker.exe", "Worker alias")] {
        let mut rule = rules
            .apps
            .iter()
            .find(|rule| rule.exe == exe)
            .unwrap()
            .clone();
        rule.name = alias.into();
        edits.push(rule);
    }
    let associate = |exe: &str, parent: &str| AppLinkEdit {
        member: exe.into(),
        parent: Some(parent.into()),
        original: None,
    };
    classification
        .save_classification_rules(
            edits,
            None,
            vec![
                associate("worker.exe", "root.exe"),
                associate("render.exe", "root.exe"),
            ],
            vec![],
        )
        .await?;
    assert!(classification
        .save_classification_rules(
            vec![],
            None,
            vec![associate("worker.exe", "another.exe")],
            vec![]
        )
        .await
        .is_err());
    db.close().await;
    let reopened = open_database(&path).await?;
    let queries = ActivityQueries::new(reopened.clone());
    let overview = queries
        .history_source(start, None, false, false, Locale::EnUs, None)
        .await?;
    assert_eq!(
        overview.apps,
        [("root.exe".into(), "Root alias".into(), 360_000)]
    );
    assert!(overview
        .records
        .iter()
        .all(|record| record.key == "root.exe" && record.name == "Root alias"));
    let keys = overview.apps.iter().map(|app| app.0.clone()).collect();
    assert_eq!(
        queries.icons(keys).await?,
        [("root.exe".into(), expected_icons["root.exe"].clone())]
    );
    assert_eq!(
        queries
            .icons(expected_icons.keys().cloned().collect())
            .await?
            .into_iter()
            .collect::<BTreeMap<_, _>>(),
        expected_icons
    );
    let detail = queries
        .history_source(
            start,
            Some("root.exe".into()),
            false,
            false,
            Locale::EnUs,
            None,
        )
        .await?;
    assert_eq!(
        detail
            .records
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["Root alias", "Worker alias", "Renderer on disk"]
    );
    sqlx::query("DELETE FROM icon_cache WHERE exe_name='root.exe'")
        .execute(&reopened)
        .await?;
    assert!(queries.icons(vec!["root.exe".into()]).await?.is_empty());
    assert_eq!(
        queries.icons(vec!["worker.exe".into()]).await?,
        [("worker.exe".into(), expected_icons["worker.exe"].clone())]
    );
    Ok(())
}

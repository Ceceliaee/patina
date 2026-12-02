use super::Error;
use chrono::{Local, TimeZone};
use patina_activity::{open_database, ActivityQueries, AppEdit, Classification, Locale};
use patina_storage::sqlite_pool::open_single_connection_sqlite_pool;
use std::{fs::File, io::Cursor};

#[tokio::test]
async fn released_category_references_survive_adoption_and_cold_edits() -> Result<(), Error> {
    let source = tempfile::tempdir()?;
    let profile = tempfile::tempdir()?;
    let path = source.path().join("patina.db");
    let mut archive = zip::ZipArchive::new(Cursor::new(include_bytes!(
        "../../../test-support/fixtures/patina-1.10.0.zip"
    )))?;
    std::io::copy(
        &mut archive.by_name("database/patina.db")?,
        &mut File::create(&path)?,
    )?;
    let db = open_single_connection_sqlite_pool(&path, false).await?;
    let chinese = "custom:%E4%B8%AD%E6%96%87";
    let modern = "custom:category_76fe3862f1e4493badcafe1234567890";
    let ambiguous = "custom:category_shared";
    for id in [
        chinese,
        modern,
        "custom:category_shared1",
        "custom:category_shared2",
        "custom:%中",
    ] {
        sqlx::query("INSERT INTO settings(key,value) VALUES(?,'1')")
            .bind(format!("__custom_category::{id}"))
            .execute(&db)
            .await?;
    }
    let cases = [
        ("one.exe", chinese, chinese),
        ("two.exe", "custom:%25E4%25B8%25AD%25E6%2596%2587", chinese),
        (
            "four.exe",
            "custom:%252525E4%252525B8%252525AD%252525E6%25252596%25252587",
            chinese,
        ),
        ("complete.exe", modern, modern),
        ("truncated.exe", "custom:category_76fe3862f1e", modern),
        ("ambiguous.exe", ambiguous, ambiguous),
        (
            "missing.exe",
            "custom:category_missing",
            "custom:category_missing",
        ),
    ];
    let noon = Local
        .with_ymd_and_hms(2024, 4, 9, 12, 0, 0)
        .single()
        .unwrap()
        .timestamp_millis();
    for (index, (exe, category, _)) in cases.into_iter().enumerate() {
        sqlx::query("INSERT INTO settings(key,value) VALUES(?,?)")
            .bind(format!("__app_override::{exe}"))
            .bind(serde_json::json!({"category":category,"displayName":"Saved name","color":"#143052"}).to_string())
            .execute(&db).await?;
        let at = noon + index as i64 * 60_000;
        sqlx::query("INSERT INTO sessions(exe_name,app_name,window_title,start_time,end_time,duration) VALUES(?,'Observed name','',?,?,60000)")
            .bind(exe.to_uppercase()).bind(at).bind(at + 60_000).execute(&db).await?;
    }
    sqlx::query("INSERT INTO settings(key,value) VALUES('__app_override::untouched.exe',?)")
        .bind(
            serde_json::json!({"category":"custom:category_76fe3862f1e","captureTitle":false})
                .to_string(),
        )
        .execute(&db)
        .await?;
    db.close().await;
    patina_activity::adopt_existing_database(profile.path(), source.path()).await?;
    for pass in 0..2 {
        let db = open_database(&path).await?;
        let service = Classification::new(db.clone());
        let rules = service.load_classification_rules().await?;
        let today = ActivityQueries::new(db.clone())
            .load_day_summary_at(noon + 600_000, Locale::EnUs)
            .await?;
        let actual: Vec<_> = cases
            .iter()
            .map(|(exe, _, _)| {
                rules
                    .apps
                    .iter()
                    .find(|a| a.exe == *exe)
                    .unwrap()
                    .category
                    .as_str()
            })
            .collect();
        assert_eq!(actual, cases.map(|(_, _, expected)| expected));
        assert_eq!(
            rules
                .categories
                .iter()
                .filter(|(_, label)| label == "中文")
                .count(),
            1
        );
        assert!(rules
            .categories
            .iter()
            .any(|(id, label)| id == "custom:%中" && label == "%中"));
        for (exe, _, wanted) in cases {
            let matching: Vec<_> = rules.apps.iter().filter(|a| a.exe == exe).collect();
            assert_eq!(matching.len(), 1, "{exe}");
            let mut rule = matching[0].clone();
            assert_eq!(rule.category, wanted, "{exe}");
            assert_eq!(rule.name, "Saved name", "{exe}");
            assert_eq!(rule.color, "#143052", "{exe}");
            let display = today.apps.iter().find(|a| a.key == exe).unwrap();
            assert_eq!(display.duration_ms, 60_000);
            let available = rules.categories.iter().any(|(id, _)| id == wanted);
            assert_eq!(display.category, if available { wanted } else { "other" });
            if available {
                service
                    .save_classification_rules(vec![rule], None, vec![], vec![])
                    .await?;
                let stored: String = sqlx::query_scalar(
                    "SELECT json_extract(value,'$.category') FROM settings WHERE key=?",
                )
                .bind(format!("__app_override::{exe}"))
                .fetch_one(&db)
                .await?;
                assert_eq!(stored, wanted, "{exe}");
            } else {
                rule.name = "Rejected".into();
                assert!(service
                    .save_classification_rules(vec![rule], None, vec![], vec![])
                    .await
                    .is_err());
            }
        }
        if pass == 1 {
            let quick_key = today
                .apps
                .iter()
                .find(|a| a.key == "one.exe")
                .unwrap()
                .key
                .clone();
            service
                .edit_app(quick_key.clone(), AppEdit::Name("Quick alias".into()))
                .await?;
            let named = service.load_classification_rules().await?;
            let named = named.apps.iter().find(|app| app.exe == "one.exe").unwrap();
            assert_eq!((&*named.name, &*named.category), ("Quick alias", chinese));
            service
                .edit_app(quick_key, AppEdit::Category("office".into()))
                .await?;
            let changed = service.load_classification_rules().await?;
            let changed = changed
                .apps
                .iter()
                .find(|app| app.exe == "one.exe")
                .unwrap();
            assert_eq!(
                (&*changed.name, &*changed.category),
                ("Quick alias", "office")
            );
            let mut edit = changed.clone();
            edit.name.clear();
            service
                .save_classification_rules(vec![edit], None, vec![], vec![])
                .await?;
            let (_, label) = rules
                .categories
                .iter()
                .find(|(id, _)| id == modern)
                .unwrap();
            service
                .save_classification_rules(
                    vec![],
                    None,
                    vec![],
                    vec![patina_activity::CategoryEdit {
                        id: modern.to_owned(),
                        previous: Some(label.clone()),
                        previous_color: rules.category_colors.get(modern).cloned(),
                        label: label.clone(),
                        color: None,
                        replacement: Some("game".into()),
                    }],
                )
                .await?;
            db.close().await;
            let reopened = open_database(&path).await?;
            let rules = Classification::new(reopened.clone())
                .load_classification_rules()
                .await?;
            let app = rules.apps.iter().find(|a| a.exe == "one.exe").unwrap();
            assert_eq!(
                (&*app.name, &*app.category, &*app.color),
                ("Observed name", "office", "#143052")
            );
            let untouched = rules
                .apps
                .iter()
                .find(|a| a.exe == "untouched.exe")
                .unwrap();
            assert_eq!(untouched.category, "game");
            assert!(!untouched.titles);
            Classification::new(reopened.clone())
                .edit_app("one.exe".into(), AppEdit::Category("other".into()))
                .await?;
            let cleared = Classification::new(reopened.clone())
                .load_classification_rules()
                .await?;
            let cleared = cleared.apps.iter().find(|a| a.exe == "one.exe").unwrap();
            assert_eq!(
                (&*cleared.name, &*cleared.category),
                ("Observed name", "other")
            );
            reopened.close().await;
        } else {
            db.close().await;
        }
    }
    Ok(())
}

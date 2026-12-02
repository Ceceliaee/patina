#[test]
fn classification_color_defaults() {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGNQSDjwH4QZYAwASvQI/dnllI8AAAAASUVORK5CYII=").unwrap();
    assert_eq!(patina_activity::icon_color(&bytes), Some(0x2060C0));
    let png = patina_activity::icon_png(&bytes).unwrap();
    assert_eq!(patina_activity::icon_color(&png), Some(0x2060C0));
    assert!(patina_activity::icon_png(b"broken icon").is_none());
    assert_eq!(patina_activity::icon_color(b"broken PNG"), None);
    assert_eq!(
        patina_activity::default_app_color(" Studio "),
        patina_activity::default_app_color("studio.exe")
    );
}

#[tokio::test]
async fn renaming_a_category_survives_reopen_with_members_and_color() -> Result<(), super::Error> {
    use patina_activity::{open_database, CategoryEdit, Classification};
    let root = tempfile::tempdir()?;
    let file = root.path().join("category.db");
    let mut db = open_database(&file).await?;
    let id = "custom:category_work";
    sqlx::query("INSERT INTO sessions(exe_name,app_name,start_time,end_time,duration) VALUES('editor.exe','Editor',1000,2000,1000)")
        .execute(&db).await?;
    let mut previous = None;
    for name in ["项目开发", "工程研究工作", &"🧭".repeat(40)] {
        let service = Classification::new(db.clone());
        let rules = service.load_classification_rules().await?;
        let mut app = rules
            .apps
            .into_iter()
            .find(|r| r.exe == "editor.exe")
            .unwrap();
        let assign = previous.is_none();
        app.category = id.into();
        service
            .save_classification_rules(
                if assign { vec![app] } else { vec![] },
                None,
                vec![],
                vec![CategoryEdit {
                    id: id.into(),
                    previous: previous.replace(name.into()),
                    previous_color: rules.category_colors.get(id).cloned(),
                    label: name.into(),
                    color: assign.then(|| "#2255AA".into()),
                    replacement: None,
                }],
            )
            .await?;
        db.close().await;
        db = open_database(&file).await?;
        let saved = Classification::new(db.clone())
            .load_classification_rules()
            .await?;
        assert_eq!(
            saved
                .categories
                .iter()
                .filter(|(key, _)| key == id)
                .map(|(_, label)| label.as_str())
                .collect::<Vec<_>>(),
            [name]
        );
        assert_eq!(
            saved.category_colors.get(id).map(String::as_str),
            Some("#2255AA")
        );
        assert_eq!(
            saved
                .apps
                .iter()
                .find(|r| r.exe == "editor.exe")
                .unwrap()
                .category,
            id
        );
    }
    Ok(())
}

#[test]
fn saved_app_appearance_reaches_today_history_and_data_after_each_edit() -> Result<(), super::Error>
{
    use chrono::{Local, NaiveDate, TimeZone};
    use patina_activity::{ActivityQueries, Classification, Locale, SeriesKind};

    let root = tempfile::tempdir()?;
    let database = root.path().join("classification.db");
    let date = NaiveDate::from_ymd_opt(2024, 4, 9).unwrap();
    super::fixture::seed_profile_on(&database, false, date)?;
    let noon = Local
        .from_local_datetime(&date.and_hms_opt(12, 0, 0).unwrap())
        .earliest()
        .unwrap()
        .timestamp_millis();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut pool = patina_activity::open_database(&database).await?;
        for name in ["Work notes", "编写笔记"] {
            for (category, label) in [("development", "Development"), ("office", "Office")] {
                for (hex, color) in [("#112233", 0x112233), ("#aabbcc", 0xaabbcc)] {
                    let classification = Classification::new(pool.clone());
                    let rules = classification.load_classification_rules().await?;
                    let mut rule = rules
                        .apps
                        .into_iter()
                        .find(|app| app.exe == "studio.exe")
                        .unwrap();
                    rule.name = name.into();
                    rule.category = category.into();
                    rule.color = hex.into();
                    classification
                        .save_classification_rules(vec![rule], None, vec![], vec![])
                        .await?;

                    if hex == "#aabbcc" {
                        pool.close().await;
                        pool = patina_activity::open_database(&database).await?;
                    }
                    let queries = ActivityQueries::new(pool.clone());
                    let day = queries.load_day_summary_at(noon, Locale::EnUs).await?;
                    let app = day.apps.iter().find(|app| app.key == "studio.exe").unwrap();
                    assert_eq!((app.name.as_str(), app.category.as_str()), (name, category));
                    assert_eq!(app.source_color(None), color);
                    assert_eq!(app.duration_ms, 45 * 60_000);

                    let history = queries
                        .history_source(noon, None, false, false, Locale::EnUs, None)
                        .await?;
                    let record = history
                        .records
                        .iter()
                        .find(|r| r.key == "studio.exe")
                        .unwrap();
                    assert_eq!(
                        (record.name.as_str(), record.category.as_str()),
                        (name, label)
                    );
                    assert_eq!(history.app_source_color("studio.exe", None), color);

                    let trends = queries
                        .trends(Some((noon, noon)), SeriesKind::App, Locale::EnUs)
                        .await?;
                    let app = trends
                        .series
                        .iter()
                        .find(|s| s.key == "studio.exe")
                        .unwrap();
                    assert_eq!((app.name.as_str(), app.source_color(None)), (name, color));
                    assert_eq!(app.daily.values().sum::<i64>(), 45 * 60_000);
                    let trends = queries
                        .trends(Some((noon, noon)), SeriesKind::Category, Locale::EnUs)
                        .await?;
                    let series = trends.series.iter().find(|s| s.key == category).unwrap();
                    let expected_minutes = if category == "office" { 45 + 20 } else { 45 };
                    assert_eq!(
                        series.daily.values().sum::<i64>(),
                        expected_minutes * 60_000
                    );
                }
            }
        }
        pool.close().await;
        Ok(())
    })
}

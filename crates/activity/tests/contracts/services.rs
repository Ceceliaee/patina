#[tokio::test]
async fn launch_at_login_requires_a_saved_choice() -> Result<(), super::Error> {
    use patina_activity::{load_app_preferences, Locale, Preferences};

    let root = tempfile::tempdir()?;
    let path = root.path().join("patina.db");
    let pool = patina_activity::open_database(&path).await?;
    let service = Preferences::new(pool.clone(), Locale::EnUs);
    let mut original = load_app_preferences(pool.clone()).await?;
    assert!(!original.desktop.launch_at_login);

    // Saving silent launch alone must not record consent to launch at login.
    for choice in [None, Some(true), Some(false)] {
        let mut edited = original.clone();
        if let Some(enabled) = choice {
            edited.desktop.launch_at_login = enabled;
        } else {
            edited.desktop.start_minimized = !original.desktop.start_minimized;
        }
        service.save_preferences(original, edited.clone()).await?;
        let stored: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key='launch_at_login'")
                .fetch_optional(&pool)
                .await?;
        assert_eq!(stored.as_deref(), choice.map(|v| if v { "1" } else { "0" }));
        original = load_app_preferences(pool.clone()).await?;
        assert_eq!(original.desktop, edited.desktop);
    }
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn mini_appearance_survives_reopening_a_legacy_profile() -> Result<(), super::Error> {
    use patina_activity::{Locale, Preferences};
    use patina_activity_model::views::mini::MiniAppearance;

    let root = tempfile::tempdir()?;
    let path = root.path().join("mini.db");
    let pool = patina_activity::open_database(&path).await?;
    sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES('mini_window_preferences', ?)")
        .bind(r#"{"held":true,"page":"tools","placement":{"anchor":0.25}}"#)
        .execute(&pool)
        .await?;
    let service = Preferences::new(pool.clone(), Locale::EnUs);
    let mut prefs = service.mini().await?;
    assert_eq!(prefs.appearance, MiniAppearance::default());
    prefs.appearance = MiniAppearance {
        size_percent: 48,
        transparency_percent: 68,
    };
    service.save_mini(&prefs).await?;
    pool.close().await;

    let reopened = patina_activity::open_database(&path).await?;
    let service = Preferences::new(reopened.clone(), Locale::EnUs);
    let restored = service.mini().await?;
    assert_eq!(
        (
            restored.appearance.size_percent,
            restored.appearance.transparency_percent
        ),
        (50, 60)
    );
    assert!(restored.held);
    assert_eq!(restored.placement.anchor, 0.25);
    let page: String = sqlx::query_scalar(
        "SELECT json_extract(value,'$.page') FROM settings WHERE key='mini_window_preferences'",
    )
    .fetch_one(&reopened)
    .await?;
    assert_eq!(page, "tools");
    Ok(())
}

#[tokio::test]
async fn interrupted_preference_saves_keep_committed_values_and_accept_the_same_retry(
) -> Result<(), super::Error> {
    use patina_activity::{Locale, Preferences};
    use sqlx::{sqlite::SqliteConnectOptions, Connection, SqliteConnection};

    let root = tempfile::tempdir()?;
    for fault in [
        "window_scale",
        "tracking_paused",
        "title_recording_enabled",
        "locked",
        "closed",
    ] {
        let database = root.path().join(format!("{fault}.db"));
        let pool = patina_activity::open_database(&database).await?;
        let service = Preferences::new(pool.clone(), Locale::EnUs);
        let original = service.preferences().await?;
        let mut draft = original.clone();
        draft.window_scale = if original.window_scale == 110 {
            120
        } else {
            110
        };
        draft.paused = !original.paused;
        draft.titles = !original.titles;

        let mut lock = None;
        match fault {
            "closed" => pool.close().await,
            "locked" => {
                let mut writer = SqliteConnection::connect_with(
                    &SqliteConnectOptions::new().filename(&database),
                )
                .await?;
                sqlx::query("BEGIN IMMEDIATE").execute(&mut writer).await?;
                sqlx::query("PRAGMA busy_timeout=25").execute(&pool).await?;
                lock = Some(writer);
            }
            key => {
                sqlx::query("CREATE TABLE fault_at (key TEXT NOT NULL)")
                    .execute(&pool)
                    .await?;
                sqlx::query("INSERT INTO fault_at VALUES (?)")
                    .bind(key)
                    .execute(&pool)
                    .await?;
                sqlx::query(
                    "CREATE TRIGGER fail_selected_setting BEFORE INSERT ON settings
                     WHEN NEW.key IN (SELECT key FROM fault_at)
                     BEGIN SELECT RAISE(ABORT,'write interrupted'); END",
                )
                .execute(&pool)
                .await?;
            }
        }
        let error = service
            .save_preferences(original.clone(), draft.clone())
            .await
            .unwrap_err();
        if let Some(mut writer) = lock {
            assert!(error.to_string().contains("locked"), "{error}");
            sqlx::query("ROLLBACK").execute(&mut writer).await?;
            writer.close().await?;
        }
        if !pool.is_closed() {
            sqlx::query("DROP TRIGGER IF EXISTS fail_selected_setting")
                .execute(&pool)
                .await?;
            assert!(
                service.preferences().await? == original,
                "{fault} changed committed preferences"
            );
            service
                .save_preferences(original.clone(), draft.clone())
                .await?;
            pool.close().await;
        }
        let reopened = patina_activity::open_database(&database).await?;
        let service = Preferences::new(reopened.clone(), Locale::EnUs);
        if fault == "closed" {
            assert!(
                service.preferences().await? == original,
                "closed pool changed preferences"
            );
            service.save_preferences(original, draft.clone()).await?;
        }
        assert!(
            service.preferences().await? == draft,
            "{fault} prevented retry"
        );
        reopened.close().await;
    }
    Ok(())
}

#[test]
fn web_sync_guide_data_is_localized_and_preserves_actions() {
    use patina_activity::{localized_data as data, text, Locale};
    for (locale, title) in [
        (Locale::ZhCn, "准备连接信息"),
        (Locale::EnUs, "Prepare connection details"),
        (Locale::RuRu, "Подготовьте параметры подключения"),
        (Locale::Es, "Preparar datos de conexión"),
    ] {
        let guide = data(locale, "settings.webActivityHelpSteps").unwrap();
        assert_eq!(guide.as_array().unwrap().len(), 4);
        assert_eq!(guide[0]["title"], title);
        assert_eq!(guide[1]["showStoreBadges"], true);
        assert_eq!(
            guide[1]["details"][0]["links"][0]["href"],
            "https://github.com/Ceceliaee/patina/releases/tag/web-sync-v0.2.2"
        );
        assert_eq!(guide[2]["details"].as_array().unwrap().len(), 4);
        assert_eq!(guide[3]["details"].as_array().unwrap().len(), 3);
    }
    assert!(data(Locale::EnUs, "settings.webActivityHelpTitle").is_none());
    assert!(data(Locale::EnUs, "unknown").is_none());
    assert_eq!(
        text(Locale::EnUs, "settings.webActivityHelpTitle"),
        "Web Sync Guide"
    );
}

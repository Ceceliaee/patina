use crate::data::sqlite_error::SqliteOperationError;
use sqlx::{Pool, Sqlite};

const WEB_ACTIVITY_ENABLED_KEY: &str = "web_activity_enabled";
const WEB_ACTIVITY_TOKEN_KEY: &str = "web_activity_token";
const MAX_APP_SETTING_VALUE_LEN: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSettingMutation {
    pub key: String,
    pub value: String,
}

pub async fn commit_app_setting_mutations(
    pool: &Pool<Sqlite>,
    mutations: &[AppSettingMutation],
) -> Result<(), SqliteOperationError> {
    if mutations.is_empty() {
        return Ok(());
    }

    let anonymous_available = super::anonymous_activity::is_available(pool)
        .await
        .map_err(|error| SqliteOperationError::from_sqlx("inspect anonymous activity", error))?;

    let mut tx = pool.begin().await.map_err(|error| {
        SqliteOperationError::from_sqlx("start app settings transaction", error)
    })?;

    commit_app_setting_mutations_in_tx(&mut tx, mutations, anonymous_available).await?;
    tx.commit().await.map_err(|error| {
        SqliteOperationError::from_sqlx("commit app settings transaction", error)
    })?;

    Ok(())
}

pub(crate) async fn commit_app_setting_mutations_in_tx(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    mutations: &[AppSettingMutation],
    anonymous_available: bool,
) -> Result<(), SqliteOperationError> {
    for mutation in mutations {
        validate_app_setting_mutation(mutation)?;
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(&mutation.key)
        .bind(&mutation.value)
        .execute(&mut **tx)
        .await
        .map_err(|error| SqliteOperationError::from_sqlx("save app setting", error))?;
        if mutation.key == "tracking_paused"
            && crate::domain::settings::parse_boolean_setting(&mutation.value, false)
        {
            super::sessions::end_active_sessions_tx(
                tx,
                crate::platform::clock::unix_timestamp_millis_i64(),
            )
            .await
            .map_err(|error| SqliteOperationError::from_sqlx("seal paused tracking", error))?;
            if anonymous_available {
                super::anonymous_activity::seal_tx(
                    tx,
                    crate::platform::clock::unix_timestamp_millis_i64(),
                )
                .await
                .map_err(|error| {
                    SqliteOperationError::from_sqlx("seal paused anonymous activity", error)
                })?;
            }
        }
        if (mutation.key == WEB_ACTIVITY_ENABLED_KEY
            && !crate::domain::settings::parse_boolean_setting(&mutation.value, false))
            || (mutation.key == WEB_ACTIVITY_TOKEN_KEY && mutation.value.trim().is_empty())
        {
            super::web_activity::end_active_segment_tx(
                tx,
                crate::platform::clock::unix_timestamp_millis_i64(),
            )
            .await
            .map_err(|error| {
                SqliteOperationError::from_sqlx("seal disabled web tracking", error)
            })?;
            if anonymous_available {
                super::anonymous_activity::seal_web_tx(
                    tx,
                    crate::platform::clock::unix_timestamp_millis_i64(),
                )
                .await
                .map_err(|error| {
                    SqliteOperationError::from_sqlx("seal disabled anonymous web activity", error)
                })?;
            }
        }
    }

    Ok(())
}

fn validate_app_setting_mutation(
    mutation: &AppSettingMutation,
) -> Result<(), SqliteOperationError> {
    if !is_allowed_app_setting_key(&mutation.key) {
        return Err(SqliteOperationError::invalid_input(
            "validate app setting",
            format!("invalid key `{}`", mutation.key),
        ));
    }

    if mutation.value.len() > MAX_APP_SETTING_VALUE_LEN {
        return Err(SqliteOperationError::invalid_input(
            "validate app setting",
            format!("value is too large for key `{}`", mutation.key),
        ));
    }

    Ok(())
}

fn is_allowed_app_setting_key(key: &str) -> bool {
    matches!(
        key,
        "idle_timeout_secs"
            | "timeline_merge_gap_secs"
            | "refresh_interval_secs"
            | "min_session_secs"
            | "tracking_paused"
            | "title_recording_enabled"
            | "show_tray_icon"
            | "close_behavior"
            | "theme_mode"
            | "window_scale"
            | "language"
            | "hourly_activity_chart_mode"
            | "history_timeline_mode"
            | "classification_object_mode"
            | "color_scheme_light"
            | "color_scheme_dark"
            | "launch_at_login"
            | "start_minimized"
            | "onboarding_completed"
            | "web_activity_enabled"
            | "web_activity_port"
            | "web_activity_token"
            | "remote_status_bridge_enabled"
            | "remote_status_bridge_url"
            | "remote_status_bridge_token"
            | "remote_status_bridge_machine_id"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Executor, Row, SqlitePool};

    use crate::data::baseline_test_pool as setup_test_db;

    async fn load_setting(pool: &SqlitePool, key: &str) -> Option<String> {
        sqlx::query("SELECT value FROM settings WHERE key = ? LIMIT 1")
            .bind(key)
            .fetch_optional(pool)
            .await
            .unwrap()
            .and_then(|row| row.try_get::<String, _>("value").ok())
    }

    #[tokio::test]
    async fn commit_app_setting_mutations_upserts_in_one_transaction() {
        let pool = setup_test_db().await;

        commit_app_setting_mutations(
            &pool,
            &[
                AppSettingMutation {
                    key: "theme_mode".to_string(),
                    value: "dark".to_string(),
                },
                AppSettingMutation {
                    key: "language".to_string(),
                    value: "en-US".to_string(),
                },
                AppSettingMutation {
                    key: "hourly_activity_chart_mode".to_string(),
                    value: "category".to_string(),
                },
            ],
        )
        .await
        .unwrap();

        assert_eq!(
            load_setting(&pool, "theme_mode").await,
            Some("dark".to_string())
        );
        assert_eq!(
            load_setting(&pool, "language").await,
            Some("en-US".to_string())
        );
        assert_eq!(
            load_setting(&pool, "hourly_activity_chart_mode").await,
            Some("category".to_string())
        );
    }

    #[tokio::test]
    async fn tray_preference_round_trips_without_changing_residency() {
        let pool = setup_test_db().await;
        assert!(
            crate::load_app_preferences(pool.clone())
                .await
                .unwrap()
                .desktop
                .show_tray_icon
        );
        for (value, expected) in [
            ("0", false),
            ("1", true),
            ("invalid", true),
            ("false", false),
        ] {
            commit_app_setting_mutations(
                &pool,
                &[AppSettingMutation {
                    key: "show_tray_icon".into(),
                    value: value.into(),
                }],
            )
            .await
            .unwrap();
            let settings = crate::load_app_preferences(pool.clone())
                .await
                .unwrap()
                .desktop;
            assert_eq!(settings.show_tray_icon, expected);
            assert!(settings.should_keep_running_in_background());
        }
        let result = commit_app_setting_mutations(
            &pool,
            &[
                AppSettingMutation {
                    key: "show_tray_icon".into(),
                    value: "1".into(),
                },
                AppSettingMutation {
                    key: "unrecognized_setting".into(),
                    value: "1".into(),
                },
            ],
        )
        .await;
        assert!(result.is_err());
        assert!(
            !crate::load_app_preferences(pool.clone())
                .await
                .unwrap()
                .desktop
                .show_tray_icon
        );
    }

    #[test]
    fn retired_background_setting_cannot_change_hidden_startup() {
        use crate::domain::settings::{StartupSource, StartupUiStrategy};
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let pool = setup_test_db().await;
            assert_eq!(
                crate::load_app_preferences(pool.clone())
                    .await
                    .unwrap().desktop
                    .startup_ui_strategy(StartupSource::Autostart),
                StartupUiStrategy::OptimizeHidden
            );
            for value in ["0", "1", "false", "", "invalid"] {
                sqlx::query("INSERT OR REPLACE INTO settings (key, value) VALUES ('background_optimization', ?)")
                    .bind(value)
                    .execute(&pool)
                    .await
                    .unwrap();
                let settings = crate::load_app_preferences(pool.clone()).await.unwrap().desktop;
                assert_eq!(
                    settings.startup_ui_strategy(StartupSource::Manual),
                    StartupUiStrategy::OptimizeHidden,
                    "{value}"
                );
                assert_eq!(
                    load_setting(&pool, "background_optimization")
                        .await
                        .as_deref(),
                    Some(value)
                );
            }
            let result = commit_app_setting_mutations(
                &pool,
                &[
                    AppSettingMutation {
                        key: "language".into(),
                        value: "en-US".into(),
                    },
                    AppSettingMutation {
                        key: "background_optimization".into(),
                        value: "0".into(),
                    },
                ],
            )
            .await;
            assert!(result.is_err());
            assert_eq!(load_setting(&pool, "language").await, None);
            assert_eq!(
                load_setting(&pool, "background_optimization")
                    .await
                    .as_deref(),
                Some("invalid")
            );
        });
    }

    #[tokio::test]
    async fn language_setting_loads_raw_saved_value_and_preserves_missing_state() {
        let pool = setup_test_db().await;

        assert_eq!(load_setting(&pool, "language").await, None);

        for raw_value in ["zh-CN", "en-US", "future-language"] {
            commit_app_setting_mutations(
                &pool,
                &[AppSettingMutation {
                    key: "language".to_string(),
                    value: raw_value.to_string(),
                }],
            )
            .await
            .unwrap();

            assert_eq!(
                load_setting(&pool, "language").await,
                Some(raw_value.to_string())
            );
        }
    }

    #[tokio::test]
    async fn commit_app_setting_mutations_rolls_back_invalid_batches() {
        let pool = setup_test_db().await;

        let result = commit_app_setting_mutations(
            &pool,
            &[
                AppSettingMutation {
                    key: "theme_mode".to_string(),
                    value: "dark".to_string(),
                },
                AppSettingMutation {
                    key: "__tracker_last_heartbeat_ms".to_string(),
                    value: "123".to_string(),
                },
            ],
        )
        .await;

        assert!(result.is_err());
        assert_eq!(load_setting(&pool, "theme_mode").await, None);
        assert_eq!(
            load_setting(&pool, "__tracker_last_heartbeat_ms").await,
            None
        );
    }

    #[tokio::test]
    async fn remote_status_bridge_settings_loads_new_keys() {
        let pool = setup_test_db().await;

        commit_app_setting_mutations(
            &pool,
            &[
                AppSettingMutation {
                    key: "remote_status_bridge_enabled".to_string(),
                    value: "1".to_string(),
                },
                AppSettingMutation {
                    key: "remote_status_bridge_url".to_string(),
                    value: "wss://worker.example/ws".to_string(),
                },
                AppSettingMutation {
                    key: "remote_status_bridge_token".to_string(),
                    value: "secret".to_string(),
                },
                AppSettingMutation {
                    key: "remote_status_bridge_machine_id".to_string(),
                    value: "machine-1".to_string(),
                },
            ],
        )
        .await
        .unwrap();

        let settings = crate::load_app_preferences(pool.clone())
            .await
            .unwrap()
            .remote;
        assert!(settings.enabled);
        assert_eq!(settings.url, "wss://worker.example/ws");
        assert_eq!(settings.token, "secret");
        assert_eq!(settings.machine_id, "machine-1");
    }
    #[tokio::test]
    async fn disabling_web_recording_seals_only_web_and_rolls_back_on_failure() {
        for (key, value) in [("web_activity_enabled", "0"), ("web_activity_token", "")] {
            let pool = setup_test_db().await;
            for migration in crate::data::schema::tracker_migrations() {
                pool.execute(migration.sql).await.unwrap();
            }
            let start = crate::platform::clock::unix_timestamp_millis_i64() - 5_000;
            pool.execute("INSERT INTO settings(key,value) VALUES('web_activity_enabled','1'),('web_activity_token','test')").await.unwrap();
            super::super::sessions::start_session(&pool, "Chrome", "chrome.exe", "", start, start)
                .await
                .unwrap();
            sqlx::query("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,start_time,source,created_at,updated_at) VALUES('test','chrome','chrome.exe','example.com','example.com',?,'browser-extension',?,?)")
                .bind(start).bind(start).bind(start).execute(&pool).await.unwrap();
            pool.execute("CREATE TRIGGER reject_web_stop BEFORE UPDATE OF end_time ON web_activity_segments BEGIN SELECT RAISE(ABORT,'failure'); END").await.unwrap();
            let mutation = AppSettingMutation {
                key: key.into(),
                value: value.into(),
            };
            assert!(
                commit_app_setting_mutations(&pool, std::slice::from_ref(&mutation))
                    .await
                    .is_err()
            );
            let saved: String = sqlx::query_scalar("SELECT value FROM settings WHERE key=?")
                .bind(key)
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(
                saved,
                if key == "web_activity_enabled" {
                    "1"
                } else {
                    "test"
                }
            );
            pool.execute("DROP TRIGGER reject_web_stop").await.unwrap();
            let before = crate::platform::clock::unix_timestamp_millis_i64();
            commit_app_setting_mutations(&pool, &[mutation])
                .await
                .unwrap();
            let after = crate::platform::clock::unix_timestamp_millis_i64();
            let end: Option<i64> = sqlx::query_scalar("SELECT end_time FROM web_activity_segments")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert!(end.is_some_and(|end| end >= before && end <= after));
            assert!(super::super::sessions::load_active_session(&pool)
                .await
                .unwrap()
                .is_some());
            commit_app_setting_mutations(
                &pool,
                &[AppSettingMutation {
                    key: key.into(),
                    value: saved,
                }],
            )
            .await
            .unwrap();
            let restored_end: Option<i64> =
                sqlx::query_scalar("SELECT end_time FROM web_activity_segments")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(restored_end, end);
        }
    }

    #[tokio::test]
    async fn pause_commits_with_native_boundary_and_failure_rolls_both_back() {
        let pool = setup_test_db().await;
        super::super::sessions::start_session(&pool, "A", "a.exe", "A", 1_000, 1_000)
            .await
            .unwrap();
        sqlx::query("CREATE TRIGGER reject_pause_end BEFORE UPDATE OF end_time ON sessions BEGIN SELECT RAISE(ABORT, 'failure'); END").execute(&pool).await.unwrap();
        let pause = AppSettingMutation {
            key: "tracking_paused".into(),
            value: "1".into(),
        };
        assert!(
            commit_app_setting_mutations(&pool, std::slice::from_ref(&pause))
                .await
                .is_err()
        );
        let setting: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key='tracking_paused'")
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert!(setting.is_none());
        assert!(super::super::sessions::load_active_session(&pool)
            .await
            .unwrap()
            .is_some());
        sqlx::query("DROP TRIGGER reject_pause_end")
            .execute(&pool)
            .await
            .unwrap();
        commit_app_setting_mutations(&pool, &[pause]).await.unwrap();
        let end: i64 = sqlx::query_scalar("SELECT end_time FROM sessions WHERE id=1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(end >= 1_000);
        commit_app_setting_mutations(
            &pool,
            &[AppSettingMutation {
                key: "tracking_paused".into(),
                value: "0".into(),
            }],
        )
        .await
        .unwrap();
        assert!(super::super::sessions::load_active_session(&pool)
            .await
            .unwrap()
            .is_none());
        super::super::sessions::start_session(&pool, "A", "a.exe", "A", end + 1_000, end + 1_000)
            .await
            .unwrap();
        let times: Vec<(i64, Option<i64>)> =
            sqlx::query_as("SELECT start_time,end_time FROM sessions ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(times, vec![(1_000, Some(end)), (end + 1_000, None)]);
    }
}

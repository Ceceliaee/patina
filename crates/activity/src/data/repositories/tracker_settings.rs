use crate::domain::settings::parse_boolean_setting;
use crate::domain::tracking::resolve_app_override_executable;
use sqlx::{Pool, Row, Sqlite};

pub const TRACKER_LAST_STARTUP_SELF_HEAL_AT_KEY: &str = "__tracker_last_startup_self_heal_at_ms";
pub const TRACKER_LAST_STARTUP_SELF_HEAL_SUMMARY_KEY: &str =
    "__tracker_last_startup_self_heal_summary";

const TRACKING_PAUSED_KEY: &str = "tracking_paused";
pub const TITLE_RECORDING_ENABLED_KEY: &str = "title_recording_enabled";
const TIMELINE_MERGE_GAP_KEY: &str = "timeline_merge_gap_secs";
const IDLE_TIMEOUT_KEY: &str = "idle_timeout_secs";
pub const APP_OVERRIDE_KEY_PREFIX: &str = "__app_override::";

#[derive(Clone, Debug, serde::Deserialize, Default)]
struct StoredAppOverride {
    track: Option<bool>,
    #[serde(rename = "captureTitle")]
    capture_title: Option<bool>,
}

pub async fn load_tracking_paused_setting(pool: &Pool<Sqlite>) -> Result<bool, sqlx::Error> {
    Ok(load_setting_value(pool, TRACKING_PAUSED_KEY)
        .await?
        .map(|value| parse_boolean_setting(&value, false))
        .unwrap_or(false))
}

pub async fn load_title_recording_enabled<'a>(
    db: impl sqlx::Executor<'a, Database = Sqlite>,
) -> Result<bool, sqlx::Error> {
    let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind(TITLE_RECORDING_ENABLED_KEY)
        .fetch_optional(db)
        .await?;
    Ok(value
        .as_deref()
        .map(|raw| parse_boolean_setting(raw, true))
        .unwrap_or(true))
}

pub async fn has_anonymous_web_rules(pool: &Pool<Sqlite>) -> Result<bool, sqlx::Error> {
    let values: Vec<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key GLOB '__web_domain_override::*'")
            .fetch_all(pool)
            .await?;
    Ok(values
        .iter()
        .any(|value| !crate::domain::web_activity::parse_domain_override_enabled(value)))
}

async fn load_app_override(
    pool: &Pool<Sqlite>,
    exe_name: &str,
) -> Result<StoredAppOverride, sqlx::Error> {
    let Some(exe) = resolve_app_override_executable(exe_name) else {
        return Ok(StoredAppOverride::default());
    };
    let value = load_setting_value(pool, &format!("{APP_OVERRIDE_KEY_PREFIX}{exe}")).await?;
    Ok(value
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default())
}

pub async fn load_capture_window_title_setting_for_app(
    pool: &Pool<Sqlite>,
    exe_name: &str,
) -> Result<bool, sqlx::Error> {
    Ok(load_app_override(pool, exe_name)
        .await?
        .capture_title
        .unwrap_or(true))
}

pub(crate) async fn app_title_policy(
    pool: &Pool<Sqlite>,
    exe_name: &str,
) -> Result<crate::engine::tracking::title_policy::AppTitlePolicy, String> {
    use crate::engine::tracking::title_policy::{AppTitlePolicy, BlockedTitles};
    let capture = load_capture_window_title_setting_for_app(pool, exe_name)
        .await
        .map_err(|e| e.to_string())?;
    let mut policy = AppTitlePolicy {
        capture,
        blocked: None,
    };
    if !capture {
        return Ok(policy);
    }
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    let any: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM blocked_window_titles)")
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    if any {
        let mapping =
            super::classification_settings::load_classification_snapshot(&mut *tx).await?;
        let owner = mapping.app_owner(exe_name);
        let titles: Vec<String> =
            sqlx::query_scalar("SELECT title FROM blocked_window_titles WHERE app IN (?, ?)")
                .bind(owner)
                .bind(mapping.legacy_title_parent(exe_name))
                .fetch_all(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
        if !titles.is_empty() {
            let exe = crate::domain::classification::canonical_exe(exe_name);
            policy.blocked = Some(BlockedTitles {
                titles: titles.into_iter().collect(),
                custom_name: mapping.app_appearance(&exe).0.map(str::to_owned),
            });
        }
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(policy)
}

pub async fn load_tracking_enabled_setting_for_app(
    pool: &Pool<Sqlite>,
    exe_name: &str,
) -> Result<bool, sqlx::Error> {
    Ok(load_app_override(pool, exe_name)
        .await?
        .track
        .unwrap_or(true))
}

pub async fn load_idle_timeout_secs(
    pool: &Pool<Sqlite>,
    default_idle_timeout_secs: u64,
) -> Result<u64, sqlx::Error> {
    load_u64_setting_or_default(pool, IDLE_TIMEOUT_KEY, default_idle_timeout_secs).await
}

pub async fn load_timeline_merge_gap_secs(
    pool: &Pool<Sqlite>,
    default_timeline_merge_gap_secs: u64,
) -> Result<u64, sqlx::Error> {
    load_u64_setting_or_default(
        pool,
        TIMELINE_MERGE_GAP_KEY,
        default_timeline_merge_gap_secs,
    )
    .await
}

pub async fn load_tracker_timestamp(
    pool: &Pool<Sqlite>,
    key: &str,
) -> Result<Option<i64>, sqlx::Error> {
    Ok(load_setting_value(pool, key)
        .await?
        .and_then(|value| value.parse::<i64>().ok()))
}

pub async fn save_tracker_timestamp(
    pool: &Pool<Sqlite>,
    key: &str,
    timestamp_ms: i64,
) -> Result<(), sqlx::Error> {
    save_setting_value(pool, key, &timestamp_ms.to_string()).await
}

pub async fn save_setting_value(
    pool: &Pool<Sqlite>,
    key: &str,
    value: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn load_setting_value(
    pool: &Pool<Sqlite>,
    key: &str,
) -> Result<Option<String>, sqlx::Error> {
    let row = sqlx::query("SELECT value FROM settings WHERE key = ? LIMIT 1")
        .bind(key)
        .fetch_optional(pool)
        .await?;

    Ok(row.and_then(|row| row.try_get::<String, _>("value").ok()))
}

async fn load_u64_setting_or_default(
    pool: &Pool<Sqlite>,
    key: &str,
    default_value: u64,
) -> Result<u64, sqlx::Error> {
    Ok(load_setting_value(pool, key)
        .await?
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(default_value))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::data::baseline_test_pool as setup_test_db;

    #[tokio::test]
    async fn idle_timeout_setting_does_not_fallback_to_legacy_afk_key() {
        let pool = setup_test_db().await;

        save_setting_value(&pool, "afk_timeout_secs", "999")
            .await
            .unwrap();

        let fallback = load_idle_timeout_secs(&pool, 180).await.unwrap();
        assert_eq!(fallback, 180);

        save_setting_value(&pool, "idle_timeout_secs", "240")
            .await
            .unwrap();

        let configured = load_idle_timeout_secs(&pool, 180).await.unwrap();
        assert_eq!(configured, 240);
    }

    #[tokio::test]
    async fn timeline_merge_gap_setting_uses_current_setting_key_only() {
        let pool = setup_test_db().await;

        let fallback = load_timeline_merge_gap_secs(&pool, 180).await.unwrap();
        assert_eq!(fallback, 180);

        save_setting_value(&pool, TIMELINE_MERGE_GAP_KEY, "240")
            .await
            .unwrap();

        let configured = load_timeline_merge_gap_secs(&pool, 180).await.unwrap();
        assert_eq!(configured, 240);
    }

    #[tokio::test]
    async fn app_tracking_setting_defaults_to_enabled_and_reads_explicit_exclusion() {
        let pool = setup_test_db().await;
        assert!(load_tracking_enabled_setting_for_app(&pool, "QQ.exe")
            .await
            .unwrap());

        save_setting_value(
            &pool,
            "__app_override::qq.exe",
            r#"{"track":false,"captureTitle":true}"#,
        )
        .await
        .unwrap();

        assert!(!load_tracking_enabled_setting_for_app(&pool, "qq")
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn canonical_app_override_applies_to_verified_alias_tracking_and_title_capture() {
        let pool = setup_test_db().await;
        save_setting_value(
            &pool,
            "__app_override::steam.exe",
            r#"{"track":false,"captureTitle":false}"#,
        )
        .await
        .unwrap();

        assert!(
            !load_tracking_enabled_setting_for_app(&pool, "SteamWebHelper.exe")
                .await
                .unwrap()
        );
        assert!(
            !load_capture_window_title_setting_for_app(&pool, "steamwebhelper.exe")
                .await
                .unwrap()
        );
        assert!(
            load_tracking_enabled_setting_for_app(&pool, "unknownhelper.exe")
                .await
                .unwrap()
        );

        save_setting_value(
            &pool,
            "__app_override::alma.exe",
            r#"{"track":false,"captureTitle":false}"#,
        )
        .await
        .unwrap();
        assert!(
            !load_tracking_enabled_setting_for_app(&pool, "alma-0.0.750-win-x64.exe")
                .await
                .unwrap()
        );
        assert!(
            !load_capture_window_title_setting_for_app(&pool, "alma-0.0.750-win-x64.exe")
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn global_title_recording_defaults_on_and_reads_explicit_value() {
        let pool = setup_test_db().await;
        assert!(load_title_recording_enabled(&pool).await.unwrap());

        save_setting_value(&pool, TITLE_RECORDING_ENABLED_KEY, "0")
            .await
            .unwrap();
        assert!(!load_title_recording_enabled(&pool).await.unwrap());
    }
}

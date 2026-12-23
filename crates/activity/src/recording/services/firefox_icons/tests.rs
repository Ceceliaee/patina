use super::*;
use crate::{
    data::{
        repositories::{sessions, web_activity},
        schema,
    },
    domain::web_activity::{sanitize_active_tab_payload, WebActivitySegmentInput},
};
use base64::Engine;
use sqlx::Executor;

const ICON: &str = "https://example.org/assets/icon.png";

fn payload(hint: &str) -> BrowserActiveTabPayload {
    serde_json::from_value(serde_json::json!({
        "url": "https://example.org/page?q=private", "incognito": false, "favIconUrl": hint,
    }))
    .unwrap()
}

#[test]
fn only_a_named_observation_can_use_an_ephemeral_same_origin_hint() {
    let mut page = payload(ICON);
    let hint = take_hint(&mut page).unwrap();
    assert_eq!(hint.as_str(), ICON);
    assert!(page.fav_icon_url.is_none());
    assert!(named_change(&WebActivityChange::Updated, &hint));
    for change in [
        WebActivityChange::None,
        WebActivityChange::ForegroundMismatch,
        WebActivityChange::TargetChanged {
            normalized_domain: None,
        },
        WebActivityChange::TargetChanged {
            normalized_domain: Some("other.org".into()),
        },
    ] {
        assert!(!named_change(&change, &hint));
    }
    for bad in [
        "http://example.org/favicon.ico",
        "https://example.org:8443/favicon.ico",
        "https://example.org@other.org/favicon.ico",
        "https://user:pass@example.org/icon.png",
        "https://cdn.example.org/icon.png",
        "https://example.org/icon.png?q=private",
        "https://example.org/icon.png#fragment",
        "https://example.org/path//icon.png",
        "https://example.org/a%2Fb.png",
        "https://example.org/logout",
        "file:///secret.ico",
    ] {
        assert!(take_hint(&mut payload(bad)).is_none(), "{bad}");
    }
    let mut page = payload(ICON);
    page.url = Some(ICON.into());
    assert!(take_hint(&mut page).is_none());
    let mut private = payload(ICON);
    private.incognito = Some(true);
    assert!(take_hint(&mut private).is_none());
    let mut chrome = payload(ICON);
    chrome.browser_kind = Some("chrome".into());
    assert!(take_hint(&mut chrome).is_none());
    let mut local = payload("data:image/png;base64,AAAA");
    assert!(take_hint(&mut local).is_none());
    assert!(local.fav_icon_url.is_some());
}

#[tokio::test]
async fn attempts_are_bounded_and_reset_cancels_pending_work() {
    let icons = FirefoxIcons::default();
    let now = Instant::now();
    let (sender, receiver) = tokio::sync::oneshot::channel::<()>();
    {
        let mut jobs = icons.0.lock().unwrap();
        assert!(jobs.reserve("a.org", now));
        assert!(!jobs.reserve("a.org", now + Duration::from_secs(3599)));
        assert!(jobs.reserve("a.org", now + Duration::from_secs(3600)));
        for i in 0..150 {
            assert!(jobs.reserve(&format!("{i}.org"), now + Duration::from_secs(3601)));
        }
        assert_eq!(jobs.recent.len(), 128);
        jobs.tasks.spawn(async move {
            let _held = sender;
            std::future::pending::<()>().await;
        });
        jobs.tasks.spawn(std::future::pending::<()>());
        assert!(!jobs.has_capacity());
    }
    icons.clear();
    assert!(tokio::time::timeout(Duration::from_secs(1), receiver)
        .await
        .unwrap()
        .is_err());
    assert!(icons.0.lock().unwrap().recent.is_empty());
}

async fn setup(exe: &str) -> (SqlitePool, Url) {
    let pool = crate::data::test_pool(&[
        schema::CURRENT_BASELINE_SCHEMA_SQL,
        schema::WEB_ACTIVITY_SCHEMA_SQL,
        schema::WEB_ACTIVITY_SESSION_SCHEMA_SQL,
        schema::WEB_FAVICON_CACHE_SCHEMA_SQL,
    ])
    .await;
    let id = sessions::start_session(&pool, exe, exe, "", 0, 0)
        .await
        .unwrap()
        .unwrap();
    let mut page = payload(ICON);
    let hint = take_hint(&mut page).unwrap();
    let tab = sanitize_active_tab_payload(page).unwrap().unwrap();
    let input = WebActivitySegmentInput::from_sanitized(tab, exe.to_owned(), id);
    let result = web_activity::upsert_active_segment(&pool, &input, 100)
        .await
        .unwrap();
    assert!(named_change(&result, &hint));
    assert_eq!(cached(&pool).await, None);
    (pool, hint)
}

async fn cached(pool: &SqlitePool) -> Option<String> {
    sqlx::query_scalar("SELECT favicon_url FROM web_favicon_cache")
        .fetch_optional(pool)
        .await
        .unwrap()
}

fn png(red: u8) -> String {
    let bytes = crate::icon_png_from_bgra(&[0, 0, red, 255], 1, 1).unwrap();
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

async fn forbidden(_: Url) -> Option<String> {
    panic!("a download was not allowed")
}

async fn no_dns(_: Url) -> Option<Url> {
    panic!("local checks should prevent DNS")
}

async fn resolved(url: Url) -> Option<Url> {
    Some(url)
}

#[tokio::test]
async fn firefox_fills_only_missing_images_and_keeps_the_png_across_syncs() {
    let (pool, hint) = setup("firefox.exe").await;
    pool.execute(
        "INSERT INTO web_favicon_cache VALUES('example.org','https://old.invalid/icon.ico',1)",
    )
    .await
    .unwrap();
    assert!(
        !fill_missing(&pool, hint.clone(), 100, || true, resolved, async |_| None)
            .await
            .unwrap()
    );
    assert!(fill_missing(
        &pool,
        hint.clone(),
        100,
        || true,
        resolved,
        async |url| {
            assert_eq!(url.as_str(), ICON);
            Some(png(20))
        }
    )
    .await
    .unwrap());
    assert_eq!(cached(&pool).await, Some(png(20)));
    assert!(!fill_missing(&pool, hint, 100, || true, no_dns, forbidden)
        .await
        .unwrap());
}

#[tokio::test]
async fn no_request_after_privacy_change_or_for_other_browsers() {
    for (exe, change) in [
        ("msedge.exe", "SELECT 1"),
        (
            "firefox.exe",
            "INSERT OR REPLACE INTO settings(key,value) VALUES('tracking_paused','1')",
        ),
        (
            "firefox.exe",
            "INSERT OR REPLACE INTO settings(key,value) VALUES('web_activity_enabled','0')",
        ),
        (
            "firefox.exe",
            r#"INSERT OR REPLACE INTO settings(key,value) VALUES('__app_override::firefox.exe','{"track":false}')"#,
        ),
        (
            "firefox.exe",
            r#"INSERT OR REPLACE INTO settings(key,value) VALUES('__web_domain_override::example.org','{"enabled":false}')"#,
        ),
        ("firefox.exe", "UPDATE sessions SET end_time=150"),
    ] {
        let (pool, hint) = setup(exe).await;
        pool.execute(change).await.unwrap();
        assert!(!fill_missing(&pool, hint, 100, || true, no_dns, forbidden)
            .await
            .unwrap());
    }
}

#[tokio::test]
async fn pause_during_dns_prevents_the_http_request() {
    let (pool, hint) = setup("firefox.exe").await;
    assert!(!fill_missing(
        &pool,
        hint,
        100,
        || true,
        async |url| {
            pool.execute(
                "INSERT OR REPLACE INTO settings(key,value) VALUES('tracking_paused','1')",
            )
            .await
            .unwrap();
            Some(url)
        },
        forbidden
    )
    .await
    .unwrap());
    assert_eq!(cached(&pool).await, None);
}

#[tokio::test]
async fn newer_entries_skip_dns_and_broken_images_at_the_same_time_can_be_repaired() {
    let (pool, hint) = setup("firefox.exe").await;
    pool.execute(
        "INSERT INTO web_favicon_cache VALUES('example.org','data:image/png;base64,AAAA',101)",
    )
    .await
    .unwrap();
    assert!(
        !fill_missing(&pool, hint.clone(), 100, || true, no_dns, forbidden)
            .await
            .unwrap()
    );
    pool.execute("UPDATE web_favicon_cache SET updated_at=100")
        .await
        .unwrap();
    assert!(
        fill_missing(&pool, hint, 100, || true, resolved, async |_| Some(png(88)))
            .await
            .unwrap()
    );
    assert_eq!(cached(&pool).await, Some(png(88)));
}

#[tokio::test]
async fn late_download_cannot_replace_browser_image_or_restore_deleted_activity() {
    for delete in [true, false] {
        let (pool, hint) = setup("firefox.exe").await;
        assert!(!fill_missing(
            &pool,
            hint,
            100,
            || true,
            resolved,
            async |_| {
                if delete {
                    pool.execute("DELETE FROM web_activity_segments")
                        .await
                        .unwrap();
                } else {
                    sqlx::query("INSERT INTO web_favicon_cache VALUES('example.org',?,101)")
                        .bind(png(99))
                        .execute(&pool)
                        .await
                        .unwrap();
                }
                Some(png(77))
            }
        )
        .await
        .unwrap());
        assert_eq!(cached(&pool).await, (!delete).then(|| png(99)));
    }
}

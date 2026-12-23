use serde::{Deserialize, Serialize};
use url::Url;

pub const WEB_ACTIVITY_CHANGED_REASON: &str = "web-activity-changed";
pub const WEB_ACTIVITY_SOURCE_BROWSER_EXTENSION: &str = "browser-extension";
pub const WEB_DOMAIN_OVERRIDE_KEY_PREFIX: &str = "__web_domain_override::";
// The extension alarm runs every 30 seconds; allow 15 seconds of scheduling jitter.
pub const WEB_ACTIVITY_OBSERVATION_TTL_MS: i64 = 45_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebActivityChange {
    None,
    ForegroundMismatch,
    Updated,
    TargetChanged { normalized_domain: Option<String> },
}

impl WebActivityChange {
    pub fn changed(&self) -> bool {
        matches!(self, Self::Updated | Self::TargetChanged { .. })
    }

    pub fn from_transition(changed: bool) -> Self {
        if changed {
            Self::TargetChanged {
                normalized_domain: None,
            }
        } else {
            Self::None
        }
    }
}

const MAX_BROWSER_CLIENT_ID_CHARS: usize = 128;
const MAX_BROWSER_KIND_CHARS: usize = 32;
const MAX_TITLE_CHARS: usize = 512;
pub const MAX_FAVICON_URL_UNITS: usize = 8192;

// Older imports may contain larger icons than the browser bridge accepts.
// Keep this check allocation-free for grouped website lists and history.
pub fn embedded_favicon_data(source: &str) -> Option<&str> {
    let (header, data) = source.strip_prefix("data:image/")?.split_once(',')?;
    (header.ends_with(";base64") && !data.is_empty() && data.len() <= 6 * 1024 * 1024)
        .then_some(data)
}

pub fn is_embedded_favicon(source: &str) -> bool {
    embedded_favicon_data(source).is_some()
}

const WEB_ACTIVITY_CHROMIUM_BROWSER_EXES: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "arc.exe",
    "chromium.exe",
    "ego.exe",
    "qqbrowser.exe",
    "360chromex.exe",
    "360se.exe",
    "quark.exe",
    "thorium.exe",
    "centbrowser.exe",
    "catsxp.exe",
    "tabbit browser.exe",
];

const WEB_ACTIVITY_FIREFOX_BROWSER_EXES: &[&str] =
    &["firefox.exe", "zen.exe", "floorp.exe", "iceweasel.exe"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebActivityBrowserFamily {
    Chromium,
    Firefox,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserActiveTabPayload {
    pub browser_client_id: Option<String>,
    pub browser_kind: Option<String>,
    pub extension_version: Option<String>,
    pub tab_id: Option<i64>,
    pub window_id: Option<i64>,
    pub url: Option<String>,
    pub title: Option<String>,
    pub fav_icon_url: Option<String>,
    pub incognito: Option<bool>,
    pub captured_at_ms: Option<i64>,
    pub event_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SanitizedWebActivityInput {
    pub browser_client_id: String,
    pub browser_kind: Option<String>,
    pub domain: String,
    pub normalized_domain: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub favicon_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebActivitySegmentInput {
    pub native_session_id: i64,
    pub browser_client_id: String,
    pub browser_kind: String,
    pub browser_exe_name: String,
    pub domain: String,
    pub normalized_domain: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub favicon_url: Option<String>,
}

impl WebActivitySegmentInput {
    pub fn from_sanitized(
        input: SanitizedWebActivityInput,
        browser_exe_name: String,
        native_session_id: i64,
    ) -> Self {
        Self {
            native_session_id,
            browser_client_id: input.browser_client_id,
            browser_kind: input.browser_kind.unwrap_or_else(|| {
                match resolve_web_activity_browser_family(&browser_exe_name) {
                    Some(WebActivityBrowserFamily::Firefox) => "firefox",
                    _ => "unknown",
                }
                .into()
            }),
            browser_exe_name,
            domain: input.domain,
            normalized_domain: input.normalized_domain,
            url: input.url,
            title: input.title,
            favicon_url: input.favicon_url,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct WebDomainOverrideStorageValue {
    pub enabled: Option<bool>,
    #[serde(rename = "captureTitle")]
    pub capture_title: Option<bool>,
}

pub fn sanitize_browser_client_id(value: Option<&str>) -> String {
    truncate_chars(
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("unknown-browser-client"),
        MAX_BROWSER_CLIENT_ID_CHARS,
    )
}

pub fn sanitize_active_tab_payload(
    payload: BrowserActiveTabPayload,
) -> Result<Option<SanitizedWebActivityInput>, String> {
    if payload.incognito.unwrap_or(false) {
        return Ok(None);
    }

    let raw_url = payload
        .url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "missing web activity url".to_string())?;
    let parsed =
        Url::parse(raw_url).map_err(|error| format!("invalid web activity url: {error}"))?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Ok(None);
    }

    let host = parsed
        .host_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "missing web activity host".to_string())?;
    let normalized_domain =
        normalize_domain(host).ok_or_else(|| "invalid web activity domain".to_string())?;
    let domain = normalized_domain.clone();
    Ok(Some(SanitizedWebActivityInput {
        browser_client_id: sanitize_browser_client_id(payload.browser_client_id.as_deref()),
        browser_kind: sanitize_optional_text(
            payload.browser_kind.as_deref(),
            MAX_BROWSER_KIND_CHARS,
        )
        .map(|kind| kind.to_ascii_lowercase()),
        domain,
        normalized_domain,
        url: Some(raw_url.to_string()),
        title: sanitize_optional_text(payload.title.as_deref(), MAX_TITLE_CHARS),
        // A partial image or address is unusable. Match the extension's UTF-16
        // limit without dropping the rest of an otherwise valid observation.
        favicon_url: payload
            .fav_icon_url
            .as_deref()
            .map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && (s.len() <= MAX_FAVICON_URL_UNITS
                        || s.encode_utf16().nth(MAX_FAVICON_URL_UNITS).is_none())
            })
            .map(str::to_owned),
    }))
}

pub fn normalize_domain(value: &str) -> Option<String> {
    let normalized = value.trim().trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() {
        return None;
    }
    Some(normalized)
}

pub fn resolve_web_activity_browser_family(exe_name: &str) -> Option<WebActivityBrowserFamily> {
    let normalized = exe_name.trim().to_ascii_lowercase();
    if WEB_ACTIVITY_CHROMIUM_BROWSER_EXES.contains(&normalized.as_str()) {
        return Some(WebActivityBrowserFamily::Chromium);
    }
    if WEB_ACTIVITY_FIREFOX_BROWSER_EXES.contains(&normalized.as_str()) {
        return Some(WebActivityBrowserFamily::Firefox);
    }
    None
}

pub fn parse_domain_override_enabled(raw_value: &str) -> bool {
    serde_json::from_str::<WebDomainOverrideStorageValue>(raw_value)
        .ok()
        .and_then(|override_value| override_value.enabled)
        .unwrap_or(true)
}

pub fn parse_domain_override_capture_title(raw_value: &str) -> bool {
    serde_json::from_str::<WebDomainOverrideStorageValue>(raw_value)
        .ok()
        .and_then(|override_value| override_value.capture_title)
        .unwrap_or(true)
}

fn sanitize_optional_text(value: Option<&str>, max_chars: usize) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| truncate_chars(value, max_chars))
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_tab_favicon_limit_never_truncates_images_or_addresses() {
        for prefix in ["data:image/png;base64,", "https://example.org/🦊/"] {
            let exact = format!(
                "{prefix}{}",
                "a".repeat(MAX_FAVICON_URL_UNITS - prefix.encode_utf16().count())
            );
            for (raw, expected) in [(&exact, Some(exact.as_str())), (&format!("{exact}b"), None)] {
                let payload = serde_json::from_value(serde_json::json!({
                    "url":"https://example.org/", "favIconUrl":raw,
                }))
                .unwrap();
                let tab = sanitize_active_tab_payload(payload).unwrap().unwrap();
                assert_eq!(tab.favicon_url.as_deref(), expected);
                assert_eq!(tab.url.as_deref(), Some("https://example.org/"));
            }
        }
    }

    #[test]
    fn active_tab_sanitizer_preserves_full_url_for_export() {
        let payload = BrowserActiveTabPayload {
            browser_client_id: Some("client-1".into()),
            browser_kind: Some("Chrome".into()),
            extension_version: Some("0.1.0".into()),
            tab_id: Some(1),
            window_id: Some(2),
            url: None,
            title: Some("Issue #6".into()),
            fav_icon_url: Some("https://github.com/favicon.ico".into()),
            incognito: Some(false),
            captured_at_ms: Some(123),
            event_reason: Some("activated".into()),
        };
        for scheme in ["http", "https"] {
            for (host, domain) in [("Example.test", "example.test"), ("A.B.test", "a.b.test")] {
                for suffix in ["", "/docs", "/%E6%97%A5?q=a%20b", "/?q=1&q=2#part"] {
                    let url = format!("{scheme}://{host}{suffix}");
                    for incognito in [false, true] {
                        let tab = BrowserActiveTabPayload {
                            url: Some(format!("  {url}  ")),
                            incognito: Some(incognito),
                            ..payload.clone()
                        };
                        let sanitized = sanitize_active_tab_payload(tab).unwrap();
                        if incognito {
                            assert!(sanitized.is_none());
                            continue;
                        }
                        let input = WebActivitySegmentInput::from_sanitized(
                            sanitized.unwrap(),
                            "chrome.exe".into(),
                            42,
                        );
                        assert_eq!(input.normalized_domain, domain);
                        assert_eq!(input.browser_kind, "chrome");
                        assert_eq!(input.url.as_deref(), Some(url.as_str()));
                        assert_eq!(input.title.as_deref(), Some("Issue #6"));
                    }
                }
            }
        }
    }

    #[test]
    fn missing_browser_kind_defers_to_the_confirmed_family() {
        for supplied in [None, Some("  ")] {
            let payload = serde_json::from_value(serde_json::json!({
                "browserKind": supplied, "url": "https://example.org/"
            }))
            .unwrap();
            let page = sanitize_active_tab_payload(payload).unwrap().unwrap();
            assert_eq!(page.browser_kind, None);
            for (exe, expected) in [
                ("firefox.exe", "firefox"),
                ("ZEN.EXE", "firefox"),
                ("other.exe", "unknown"),
            ] {
                let segment = WebActivitySegmentInput::from_sanitized(page.clone(), exe.into(), 1);
                assert_eq!(segment.browser_kind, expected);
            }
        }
    }

    #[test]
    fn active_tab_sanitizer_ignores_non_web_and_incognito_tabs() {
        let mut payload = BrowserActiveTabPayload {
            browser_client_id: None,
            browser_kind: None,
            extension_version: None,
            tab_id: None,
            window_id: None,
            url: Some("chrome://extensions".into()),
            title: None,
            fav_icon_url: None,
            incognito: Some(false),
            captured_at_ms: None,
            event_reason: None,
        };
        assert!(sanitize_active_tab_payload(payload.clone())
            .unwrap()
            .is_none());

        payload.url = Some("https://example.com".into());
        payload.incognito = Some(true);
        assert!(sanitize_active_tab_payload(payload).unwrap().is_none());
    }

    #[test]
    fn domain_override_defaults_to_enabled() {
        assert!(parse_domain_override_enabled("{}"));
        assert!(!parse_domain_override_enabled(r#"{"enabled":false}"#));
        assert!(parse_domain_override_enabled("not-json"));
    }

    #[test]
    fn supported_browser_exe_excludes_opera_gx() {
        assert!(resolve_web_activity_browser_family("opera.exe").is_some());
        assert!(!resolve_web_activity_browser_family("opera_gx.exe").is_some());
    }

    #[test]
    fn supported_browser_exe_includes_confirmed_360_browsers() {
        assert!(resolve_web_activity_browser_family("360ChromeX.exe").is_some());
        assert!(resolve_web_activity_browser_family(" 360chromex.exe ").is_some());
        assert!(resolve_web_activity_browser_family("360SE.exe").is_some());
        assert!(resolve_web_activity_browser_family(" 360se.exe ").is_some());
        assert!(!resolve_web_activity_browser_family("360chrome.exe").is_some());
    }

    #[test]
    fn supported_browser_exe_resolves_chromium_family() {
        for exe_name in [
            "chrome.exe",
            "msedge.exe",
            "brave.exe",
            "opera.exe",
            "vivaldi.exe",
            "arc.exe",
            "chromium.exe",
            "ego.exe",
            "qqbrowser.exe",
            "360chromex.exe",
            "360se.exe",
            "quark.exe",
            "thorium.exe",
            "centbrowser.exe",
            "catsxp.exe",
            "tabbit browser.exe",
        ] {
            assert_eq!(
                resolve_web_activity_browser_family(exe_name),
                Some(WebActivityBrowserFamily::Chromium),
                "{exe_name} should be treated as Chromium family",
            );
        }
    }

    #[test]
    fn supported_browser_exe_resolves_firefox_family() {
        for exe_name in ["firefox.exe", "zen.exe", "floorp.exe", "iceweasel.exe"] {
            assert_eq!(
                resolve_web_activity_browser_family(exe_name),
                Some(WebActivityBrowserFamily::Firefox),
                "{exe_name} should be treated as Firefox family",
            );
        }
    }

    #[test]
    fn supported_browser_exe_normalizes_case_and_space() {
        assert_eq!(
            resolve_web_activity_browser_family(" Firefox.EXE "),
            Some(WebActivityBrowserFamily::Firefox),
        );
        assert_eq!(
            resolve_web_activity_browser_family(" Thorium.EXE "),
            Some(WebActivityBrowserFamily::Chromium),
        );
        assert_eq!(
            resolve_web_activity_browser_family(" QQBrowser.EXE "),
            Some(WebActivityBrowserFamily::Chromium),
        );
        assert_eq!(
            resolve_web_activity_browser_family(" Tabbit Browser.EXE "),
            Some(WebActivityBrowserFamily::Chromium),
        );
        assert_eq!(
            resolve_web_activity_browser_family(" Quark.EXE "),
            Some(WebActivityBrowserFamily::Chromium),
        );
    }

    #[test]
    fn unsupported_browser_exe_keeps_candidates_out_until_confirmed() {
        for exe_name in [
            "tor.exe",
            "librewolf.exe",
            "waterfox.exe",
            "noraneko.exe",
            "ungoogled-chromium.exe",
            "helium.exe",
            "supermium.exe",
            "edge.exe",
            "egde.exe",
        ] {
            assert_eq!(
                resolve_web_activity_browser_family(exe_name),
                None,
                "{exe_name} should remain unsupported",
            );
        }
    }
}

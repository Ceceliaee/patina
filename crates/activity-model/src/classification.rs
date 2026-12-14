use crate::activity_read_model::ANONYMOUS_ACTIVITY_KEY;
use crate::localization::{self, Locale};
use crate::tracking::is_excluded_executable;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const APP_OVERRIDE_KEY_PREFIX: &str = "__app_override::";
pub const WEB_DOMAIN_OVERRIDE_KEY_PREFIX: &str = "__web_domain_override::";
pub const CATEGORY_LABEL_OVERRIDE_KEY_PREFIX: &str = "__category_label_override::";
pub const CATEGORY_COLOR_OVERRIDE_KEY_PREFIX: &str = "__category_color_override::";
pub const CATEGORY_DEFINITION_KEY_PREFIX: &str = "__custom_category::";
pub const DELETED_CATEGORY_KEY_PREFIX: &str = "__deleted_category::";

const SEEDED_CATEGORIES: &[&str] = &[
    "office",
    "communication",
    "browser",
    "video",
    "game",
    "design",
    "development",
    "learning",
    "utility",
    "other",
    "system",
];

const CATEGORY_PALETTE: &[&str] = &[
    "#4F5FD7", "#5968DE", "#6471E3", "#6F7AE6", "#4B78C8", "#5380CD", "#5D88D1", "#3F86C9",
    "#4790CF", "#3293C8", "#399CCB", "#2E9FAE", "#35A69E", "#2FA58B", "#36AC7E", "#3D9C6B",
    "#46956F", "#4F987F", "#5A9861", "#66955C", "#7C945C", "#8A9058", "#9A8C52", "#AA8752",
    "#B07E55", "#B97A58", "#C07158", "#C56A73", "#BE657D", "#B6688B", "#A06A7D", "#976C90",
    "#8C6FA1", "#8572A5", "#7E74A8", "#6F7F92", "#637D9F",
];
pub fn default_category_color(category: &str) -> String {
    let seeded = match category {
        "system" => Some(SYSTEM_CATEGORY_COLOR),
        "other" => Some(OTHER_CATEGORY_COLOR),
        "ai" => Some("#3293C8"),
        "development" => Some("#4790CF"),
        "office" => Some("#6F7AE6"),
        "browser" => Some("#36AC7E"),
        "communication" => Some("#C56A73"),
        "video" => Some("#66955C"),
        "music" => Some("#3D9C6B"),
        "game" => Some("#B07E55"),
        "design" => Some("#8C6FA1"),
        "utility" => Some("#35A69E"),
        "learning" => Some("#AA8752"),
        _ => None,
    };
    if let Some(color) = seeded {
        return color.into();
    }
    let hash = category.chars().fold(2166136261u32, |hash, ch| {
        (hash ^ u32::from(ch.encode_utf16(&mut [0; 2])[0])).wrapping_mul(16777619)
    });
    CATEGORY_PALETTE[hash as usize % CATEGORY_PALETTE.len()].into()
}

const OTHER_CATEGORY_COLOR: &str = "#8F98A8";
const SYSTEM_CATEGORY_COLOR: &str = "#475569";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ClassificationOverride {
    category: Option<String>,
    enabled: bool,
    capture_titles: bool,
    display_name: Option<String>,
    color: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedCategory {
    pub id: String,
    pub label: String,
    pub color: String,
}

#[derive(Clone, Debug, Default)]
pub struct ClassificationSnapshot {
    app_link_owners: HashMap<String, String>,
    legacy_title_parents: HashMap<String, String>,
    app_overrides: HashMap<String, ClassificationOverride>,
    web_overrides: HashMap<String, ClassificationOverride>,
    web_sites: crate::web_links::WebLinkRules,
    label_overrides: HashMap<String, String>,
    color_overrides: HashMap<String, String>,
    color_defaults: HashMap<String, String>,
    custom_categories: HashSet<String>,
    app_category_aliases: HashMap<String, String>,
    deleted_categories: HashSet<String>,
    locale: Locale,
}

impl ClassificationSnapshot {
    pub fn from_settings(rows: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut snapshot = Self::default();
        for (key, value) in rows {
            if let Some(root) = key.strip_prefix(crate::web_links::SETTING_PREFIX) {
                if let Ok(rule) = serde_json::from_str(&value) {
                    snapshot.web_sites.insert(root.to_string(), rule);
                }
                continue;
            }
            if let Some(member) = key.strip_prefix("__app_link::") {
                if !is_classifiable_app(member) || !is_classifiable_app(&value) {
                    // Detaching a system process must not reveal previously blocked titles.
                    snapshot
                        .legacy_title_parents
                        .insert(member.to_owned(), value);
                    continue;
                }
                // A chosen parent can itself be a helper with a different inferred owner.
                snapshot
                    .app_link_owners
                    .entry(value.clone())
                    .or_insert_with(|| value.clone());
                snapshot.app_link_owners.insert(member.to_string(), value);
                continue;
            }
            if key == "language" {
                snapshot.locale = Locale::from_tag(Some(&value));
                continue;
            }
            if let Some(raw_exe) = key.strip_prefix(APP_OVERRIDE_KEY_PREFIX) {
                if let Some(value) = parse_override(&value, true) {
                    snapshot.app_overrides.insert(canonical_exe(raw_exe), value);
                }
                continue;
            }
            if let Some(raw_domain) = key.strip_prefix(WEB_DOMAIN_OVERRIDE_KEY_PREFIX) {
                if let Some(value) = parse_override(&value, false) {
                    snapshot
                        .web_overrides
                        .insert(normalize_domain_key(raw_domain), value);
                }
                continue;
            }
            if let Some(category) = key.strip_prefix(CATEGORY_LABEL_OVERRIDE_KEY_PREFIX) {
                let label = normalize_label(&value);
                if !label.is_empty() {
                    snapshot.label_overrides.insert(category.to_string(), label);
                }
                continue;
            }
            if let Some(category) = key.strip_prefix("__category_default_color_assignment::") {
                if let Some(color) =
                    normalize_hex_color(&value).filter(|c| CATEGORY_PALETTE.contains(&c.as_str()))
                {
                    snapshot.color_defaults.insert(category.to_string(), color);
                }
                continue;
            }
            if let Some(category) = key.strip_prefix(CATEGORY_COLOR_OVERRIDE_KEY_PREFIX) {
                if let Some(color) = normalize_hex_color(&value) {
                    snapshot.color_overrides.insert(category.to_string(), color);
                }
                continue;
            }
            if let Some(category) = key.strip_prefix(CATEGORY_DEFINITION_KEY_PREFIX) {
                if is_custom_category(category) {
                    snapshot.custom_categories.insert(category.to_string());
                }
                continue;
            }
            if let Some(category) = key.strip_prefix(DELETED_CATEGORY_KEY_PREFIX) {
                snapshot.deleted_categories.insert(category.to_string());
            }
        }
        for rule in snapshot.app_overrides.values() {
            let Some(id) = &rule.category else { continue };
            if snapshot.app_category_aliases.contains_key(id)
                || snapshot.deleted_categories.contains(id)
            {
                continue;
            }
            if let Some(known) = recover_category_reference(id, &snapshot.custom_categories) {
                snapshot.app_category_aliases.insert(id.clone(), known);
            }
        }
        snapshot
    }

    pub fn language(&self) -> &str {
        self.locale.tag()
    }

    pub fn is_app_enabled(&self, exe_name: &str) -> bool {
        self.app_overrides
            .get(&canonical_exe(exe_name))
            .map(|value| value.enabled)
            .unwrap_or(true)
    }

    pub fn captures_app_titles(&self, exe: &str) -> bool {
        crate::tracking::resolve_app_override_executable(exe)
            .and_then(|key| self.app_overrides.get(&key))
            .is_none_or(|rule| rule.capture_titles)
    }

    pub fn is_web_domain_enabled(&self, normalized_domain: &str) -> bool {
        self.web_overrides
            .get(&normalize_domain_key(normalized_domain))
            .map(|value| value.enabled)
            .unwrap_or(true)
    }

    pub fn category_is_available(&self, category: &str) -> bool {
        let category = normalize_category_id(category);
        category != "system"
            && !self.deleted_categories.contains(category)
            && (SEEDED_CATEGORIES.contains(&category) || self.custom_categories.contains(category))
    }

    pub fn resolve_session_category(&self, exe_name: &str) -> ResolvedCategory {
        // Full exports retain the category of historical records even when hidden from reports.
        self.enabled_app_owner(canonical_exe(exe_name))
            .map(|owner| self.category_for_owner(&owner))
            .unwrap_or_else(|| self.resolve_category("other".to_string()))
    }

    pub fn resolve_tracked_session_category(&self, exe_name: &str) -> Option<ResolvedCategory> {
        self.tracked_app_owner(exe_name)
            .map(|owner| self.category_for_owner(&owner))
    }

    pub fn category_for_owner(&self, owner: &str) -> ResolvedCategory {
        let raw_category = self
            .app_overrides
            .get(owner)
            .and_then(|value| value.category.as_deref())
            .map(|id| self.stored_app_category(id).to_owned())
            .unwrap_or_else(|| {
                if is_excluded_executable(owner) {
                    "system".to_string()
                } else {
                    "other".to_string()
                }
            });
        self.resolve_category(raw_category)
    }

    pub fn stored_app_category<'a>(&'a self, id: &'a str) -> &'a str {
        self.app_category_aliases
            .get(id)
            .map_or_else(|| normalize_category_id(id), String::as_str)
    }

    pub fn has_web_categories(&self) -> bool {
        self.web_sites.values().any(|rule| rule.category.is_some())
            || self
                .web_overrides
                .values()
                .any(|rule| rule.category.is_some())
    }

    pub fn resolve_web_category(&self, normalized_domain: &str) -> ResolvedCategory {
        self.resolve_tracked_web_category(normalized_domain)
            .unwrap_or_else(|| self.resolve_category("other".to_string()))
    }

    pub fn web_owner(&self, domain: &str) -> String {
        crate::web_links::resolve_owner(domain, &self.web_sites)
    }

    pub fn resolve_tracked_web_category(
        &self,
        normalized_domain: &str,
    ) -> Option<ResolvedCategory> {
        let domain = normalize_domain_key(normalized_domain);
        if !self.is_web_domain_enabled(&domain) {
            return None;
        }
        let owner = self.web_owner(&domain);
        let raw_category = if let Some(root) = crate::web_links::group_domain(&owner) {
            self.web_sites
                .get(&root)
                .and_then(|rule| rule.category.clone())
        } else {
            self.web_overrides
                .get(&domain)
                .and_then(|value| value.category.clone())
        }
        .unwrap_or_else(|| "other".to_string());
        Some(self.resolve_category(raw_category))
    }

    pub fn resolve_category_by_id(&self, category: &str) -> Option<ResolvedCategory> {
        self.category_is_available(category)
            .then(|| self.resolve_category(category.to_string()))
    }

    fn resolve_category(&self, raw_category: String) -> ResolvedCategory {
        let raw_category = normalize_category_id(&raw_category).to_owned();
        let category = if raw_category != "system"
            && (!self.category_exists(&raw_category)
                || self.deleted_categories.contains(&raw_category))
        {
            "other".to_string()
        } else {
            raw_category
        };
        ResolvedCategory {
            id: category.clone(),
            label: self.category_label(&category),
            color: self.category_color(&category),
        }
    }

    fn category_exists(&self, category: &str) -> bool {
        SEEDED_CATEGORIES.contains(&category) || self.custom_categories.contains(category)
    }

    fn category_label(&self, category: &str) -> String {
        if let Some(label) = self.label_overrides.get(category) {
            return label.clone();
        }
        seeded_category_label(category, self.locale).unwrap_or_else(|| {
            extended_category_label(category).unwrap_or_else(|| category.to_string())
        })
    }

    fn category_color(&self, category: &str) -> String {
        if let Some(color) = self.category_color_override(category) {
            return color.to_owned();
        }
        self.default_category_color(category)
    }

    pub fn category_color_override(&self, category: &str) -> Option<&str> {
        self.color_overrides.get(category).map(String::as_str)
    }

    pub fn default_category_color(&self, category: &str) -> String {
        if !matches!(category, "other" | "system") {
            if let Some(color) = self.color_defaults.get(category) {
                return color.clone();
            }
        }
        default_category_color(category)
    }
}

#[allow(
    dead_code,
    reason = "native Today presentation also consumes this classification snapshot"
)]
impl ClassificationSnapshot {
    pub fn app_owner(&self, exe: &str) -> String {
        let observed = canonical_exe(exe);
        let inferred =
            crate::tracking::resolve_app_override_executable(&observed).unwrap_or_default();
        self.owner_from_names(observed, inferred)
    }

    pub fn legacy_title_parent(&self, exe: &str) -> Option<&str> {
        if self.legacy_title_parents.is_empty() {
            return None;
        }
        let observed = canonical_exe(exe);
        if let Some(parent) = self.legacy_title_parents.get(&observed) {
            return Some(parent);
        }
        if self.app_link_owners.contains_key(&observed)
            || self.app_overrides.contains_key(&observed)
        {
            return None;
        }
        let inferred = crate::tracking::resolve_app_override_executable(&observed)?;
        Self::inferred_link(&self.legacy_title_parents, &inferred).map(String::as_str)
    }

    pub fn title_rule_owners<'a>(
        &'a self,
        exe: &str,
        owner: &'a str,
    ) -> impl Iterator<Item = &'a str> + Clone {
        std::iter::once(owner).chain(self.legacy_title_parent(exe))
    }

    pub fn tracked_app_owner(&self, exe: &str) -> Option<String> {
        let observed = canonical_exe(exe);
        if is_excluded_executable(&observed) {
            return None;
        }
        self.enabled_app_owner(observed)
    }

    fn enabled_app_owner(&self, observed: String) -> Option<String> {
        let inferred = crate::tracking::resolve_app_override_executable(&observed)?;
        let disabled = |key: &str| {
            self.app_overrides
                .get(key)
                .is_some_and(|rule| !rule.enabled)
        };
        if disabled(&observed) || (inferred != observed && disabled(&inferred)) {
            return None;
        }
        Some(self.owner_from_names(observed, inferred))
    }

    fn owner_from_names(&self, observed: String, inferred: String) -> String {
        if let Some(owner) = self.app_link_owners.get(&observed) {
            return owner.clone();
        }
        if self.app_overrides.contains_key(&observed) || is_excluded_executable(&observed) {
            return observed;
        }
        Self::inferred_link(&self.app_link_owners, &inferred)
            .cloned()
            .unwrap_or(inferred)
    }

    fn inferred_link<'a>(links: &'a HashMap<String, String>, inferred: &str) -> Option<&'a String> {
        links.get(inferred).or_else(|| {
            inferred
                .strip_suffix(".exe")
                .filter(|stem| !stem.contains('.'))
                .and_then(|stem| links.get(stem))
        })
    }

    pub fn app_appearance(&self, owner: &str) -> (Option<&str>, Option<&str>) {
        let value = self.app_overrides.get(owner);
        (
            value.and_then(|v| v.display_name.as_deref()),
            value.and_then(|v| v.color.as_deref()),
        )
    }

    pub fn available_categories(&self) -> Vec<ResolvedCategory> {
        let mut categories: Vec<_> = SEEDED_CATEGORIES
            .iter()
            .copied()
            .chain(self.custom_categories.iter().map(String::as_str))
            .filter_map(|id| self.resolve_category_by_id(id))
            .collect();
        categories.sort_by(|a, b| a.label.cmp(&b.label).then(a.id.cmp(&b.id)));
        categories
    }

    pub fn display_category(
        &self,
        owner: &str,
        defaults: &std::collections::BTreeMap<String, String>,
    ) -> ResolvedCategory {
        self.display_resolved_category(self.category_for_owner(owner), defaults)
    }

    pub fn display_resolved_category(
        &self,
        mut c: ResolvedCategory,
        defaults: &std::collections::BTreeMap<String, String>,
    ) -> ResolvedCategory {
        if SEEDED_CATEGORIES.contains(&c.id.as_str())
            && c.id != "ai"
            && !self.label_overrides.contains_key(&c.id)
        {
            c.label = localization::text(self.locale, &format!("categories.short.{}", c.id));
        }
        if !self.color_overrides.contains_key(&c.id) && c.id != "other" && c.id != "system" {
            c.color = defaults
                .get(&format!("__category_default_color_assignment::{}", c.id))
                .cloned()
                .unwrap_or_else(|| self.default_category_color(&c.id));
        }
        c
    }
}

pub fn canonical_exe(value: &str) -> String {
    value.trim().trim_matches('"').trim().to_ascii_lowercase()
}

// User-disabled apps stay editable so that tracking can be turned back on.
pub fn is_classifiable_app(exe: &str) -> bool {
    let name = canonical_exe(exe);
    name != ANONYMOUS_ACTIVITY_KEY && !is_excluded_executable(&name)
}

pub fn normalize_category_id(category: &str) -> &str {
    match category {
        "ai" => "office",
        "music" => "video",
        _ => category,
    }
}

pub fn normalize_domain_key(value: &str) -> String {
    value.trim().trim_end_matches('.').to_ascii_lowercase()
}

fn parse_override(raw_value: &str, read_track: bool) -> Option<ClassificationOverride> {
    let parsed = serde_json::from_str::<Value>(raw_value).ok()?;
    let enabled = parsed
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
        && (!read_track || parsed.get("track").and_then(Value::as_bool).unwrap_or(true));
    let category = parsed
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    Some(ClassificationOverride {
        category,
        enabled,
        capture_titles: parsed
            .get("captureTitle")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        display_name: parsed
            .get("displayName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        color: parsed
            .get("color")
            .and_then(Value::as_str)
            .and_then(normalize_hex_color),
    })
}

fn normalize_label(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_hex_color(value: &str) -> Option<String> {
    let raw = value.trim();
    if raw.is_empty() {
        return None;
    }
    let normalized = if raw.starts_with('#') {
        raw.to_string()
    } else {
        format!("#{raw}")
    };
    (normalized.len() == 7 && normalized.chars().skip(1).all(|ch| ch.is_ascii_hexdigit()))
        .then(|| normalized.to_ascii_uppercase())
}

fn is_custom_category(category: &str) -> bool {
    category.starts_with("custom:") && category.len() > "custom:".len()
}

fn seeded_category_label(category: &str, locale: Locale) -> Option<String> {
    SEEDED_CATEGORIES
        .contains(&category)
        .then(|| localization::text(locale, &format!("native.category.{category}")))
}

fn extended_category_label(category: &str) -> Option<String> {
    let raw = category.strip_prefix("custom:")?;
    if raw.is_empty() || raw.starts_with("category_") {
        return None;
    }
    let mut label = raw.to_owned();
    for _ in 0..4 {
        let Some(decoded) = percent_decode(&label) else {
            break;
        };
        label = decoded;
    }
    Some(label.trim().chars().take(20).collect())
}

fn recover_category_reference(id: &str, definitions: &HashSet<String>) -> Option<String> {
    let raw = id.strip_prefix("custom:")?;
    if definitions.contains(id) {
        return None;
    }
    if raw.starts_with("category_") {
        let mut matches = definitions.iter().filter(|known| known.starts_with(id));
        let first = matches.next()?;
        return matches.next().is_none().then(|| first.clone());
    }
    let mut encoded = raw.to_owned();
    // Released settings may wrap an already percent-encoded label up to four times.
    for _ in 0..3 {
        encoded = percent_decode(&encoded)?;
        let candidate = format!("custom:{encoded}");
        if definitions.contains(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn percent_decode(value: &str) -> Option<String> {
    if !value.contains('%') {
        return None;
    }
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let pair = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
            if !pair.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            output.push(u8::from_str_radix(pair, 16).ok()?);
            index += 3;
            continue;
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(output).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(rows: &[(&str, &str)]) -> ClassificationSnapshot {
        ClassificationSnapshot::from_settings(
            rows.iter()
                .map(|(key, value)| (key.to_string(), value.to_string())),
        )
    }

    #[test]
    fn default_categories_are_nine_categories_and_unclassified() {
        let classification = snapshot(&[("language", "zh-CN")]);
        let categories = classification.available_categories();
        let expected = [
            ("office", "办公"),
            ("communication", "社交"),
            ("browser", "浏览"),
            ("video", "影音"),
            ("game", "游戏"),
            ("design", "创作"),
            ("development", "开发"),
            ("learning", "学习"),
            ("utility", "工具"),
            ("other", "未分类"),
        ];
        assert_eq!(categories.len(), expected.len());
        for (id, label) in expected {
            let category = categories
                .iter()
                .find(|category| category.id == id)
                .unwrap();
            assert_eq!(category.label, label);
        }
        assert!(!classification.category_is_available("system"));
    }

    #[test]
    fn legacy_categories_resolve_for_apps_domains_and_groups() {
        let classification = snapshot(&[
            (
                "__app_override::assistant.exe",
                r##"{"category":"ai","displayName":"Assistant","color":"#123456"}"##,
            ),
            ("__app_override::player.exe", r#"{"category":"music"}"#),
            (
                "__web_domain_override::standalone.test",
                r#"{"category":"ai"}"#,
            ),
            (
                "__web_site::example.com",
                r#"{"version":2,"exceptions":[],"category":"music"}"#,
            ),
            ("__custom_category::custom:research", "1"),
        ]);
        assert_eq!(
            classification.resolve_session_category("assistant.exe").id,
            "office"
        );
        assert_eq!(
            classification.resolve_session_category("player.exe").id,
            "video"
        );
        assert_eq!(
            classification.resolve_web_category("standalone.test").id,
            "office"
        );
        assert_eq!(
            classification.resolve_web_category("www.example.com").id,
            "video"
        );
        assert_eq!(
            classification.app_appearance("assistant.exe"),
            (Some("Assistant"), Some("#123456"))
        );
        assert!(classification.category_is_available("custom:research"));
        assert_eq!(classification.available_categories().len(), 11);
    }

    #[test]
    fn app_exclusion_and_deleted_categories_are_deterministic() {
        let classification = snapshot(&[
            (
                "__app_override::Code.EXE",
                r#"{"category":"development","track":false}"#,
            ),
            (
                "__app_override::Browser.EXE",
                r#"{"category":"custom:study","enabled":true}"#,
            ),
            ("__custom_category::custom:study", "1"),
            ("__deleted_category::custom:study", "1"),
        ]);

        assert_eq!(
            classification.resolve_tracked_session_category("code.exe"),
            None
        );
        assert_eq!(
            classification.resolve_session_category("browser.exe").id,
            "other"
        );
        assert!(!classification.category_is_available("custom:study"));
    }

    #[test]
    fn malformed_override_does_not_disable_default_classification() {
        let classification = snapshot(&[("__app_override::code.exe", "not-json")]);
        assert_eq!(
            classification.resolve_session_category("code.exe").id,
            "other"
        );
    }

    #[test]
    fn explicit_helper_links_take_precedence_over_inferred_executables() {
        let classification = snapshot(&[
            ("__app_link::douyin_tray.exe", "studio.exe"),
            ("__app_link::editor.exe", "douyin_widget.exe"),
            ("__app_link::douyin.exe", "player.exe"),
            (
                "__app_override::studio.exe",
                r#"{"category":"development"}"#,
            ),
            (
                "__app_override::douyin_widget.exe",
                r#"{"category":"office"}"#,
            ),
            ("__app_override::player.exe", r#"{"category":"video"}"#),
        ]);
        for (exe, owner, category) in [
            ("Douyin_Tray.EXE", "studio.exe", "development"),
            ("editor.exe", "douyin_widget.exe", "office"),
            ("douyin_widget.exe", "douyin_widget.exe", "office"),
            ("douyin_helper.exe", "player.exe", "video"),
        ] {
            assert_eq!(classification.app_owner(exe), owner);
            assert_eq!(classification.resolve_session_category(exe).id, category);
        }
        assert_eq!(snapshot(&[]).app_owner("douyin_tray.exe"), "douyin.exe");
    }

    #[test]
    fn exact_rules_precede_inferred_names_and_preserve_dotted_identities() {
        let classification = snapshot(&[
            ("__app_override::editor", r#"{"category":"office"}"#),
            ("__app_override::editor.exe", r#"{"category":"utility"}"#),
            ("__app_override::writer.exe", r#"{"category":"office"}"#),
            (
                "__app_override::steamwebhelper.exe",
                r#"{"category":"browser"}"#,
            ),
            ("__app_link::player.app", "studio.exe"),
        ]);
        for (name, owner, category) in [
            ("Editor", "editor", "office"),
            ("Editor.exe", "editor.exe", "utility"),
            ("Writer", "writer.exe", "office"),
            ("SteamWebHelper.exe", "steamwebhelper.exe", "browser"),
            ("Player.app", "studio.exe", "other"),
            ("Player.app.exe", "player.app.exe", "other"),
            ("Notion-Update.bin", "notion-update.bin", "other"),
        ] {
            assert_eq!(classification.app_owner(name), owner);
            assert_eq!(classification.resolve_session_category(name).id, category);
        }
    }

    #[test]
    fn detached_links_preserve_title_rules_for_aliases_but_respect_explicit_owners() {
        let classification = snapshot(&[
            ("__app_link::steam.exe", "csrss.exe"),
            ("__app_link::editor", "msiexec.exe"),
            ("__app_link::steam_tray.exe", "games.exe"),
            ("__app_override::steam_widget.exe", r#"{"category":"game"}"#),
        ]);
        for (exe, owner, legacy) in [
            ("SteamWebHelper.EXE", "steam.exe", Some("csrss.exe")),
            ("editor.exe", "editor.exe", Some("msiexec.exe")),
            ("steam_tray.exe", "games.exe", None),
            ("steam_widget.exe", "steam_widget.exe", None),
        ] {
            assert_eq!(
                classification.tracked_app_owner(exe).as_deref(),
                Some(owner)
            );
            assert_eq!(classification.legacy_title_parent(exe), legacy);
        }
    }

    #[test]
    fn linked_member_inherits_category_but_keeps_its_own_exclusion() {
        let classification = snapshot(&[
            ("__app_link::b.exe", "a.exe"),
            (
                "__app_override::a.exe",
                r#"{"category":"office","track":false}"#,
            ),
            ("__app_override::b.exe", r#"{"category":"development"}"#),
        ]);
        assert_eq!(
            classification
                .resolve_tracked_session_category("b.exe")
                .unwrap()
                .id,
            "office"
        );
        assert!(classification
            .resolve_tracked_session_category("a.exe")
            .is_none());
    }

    #[test]
    fn web_exclusion_is_independent_from_app_categories() {
        let classification = snapshot(&[(
            "__web_domain_override::Example.COM.",
            r#"{"category":"development","enabled":false}"#,
        )]);
        assert_eq!(
            classification.resolve_tracked_web_category("example.com"),
            None
        );
        assert_eq!(
            classification.resolve_session_category("browser.exe").id,
            "other"
        );
    }
}

use crate::data::import;
use serde_json::{json, Value};

pub(super) async fn import_categories(
    db: &mut sqlx::SqliteConnection,
    candidates: Vec<import::model::ImportCategoryCandidateDto>,
    activity: &[(&import::desktop_csv::CsvActivity, String)],
) -> Result<
    Vec<crate::data::repositories::classification_settings::ClassificationSettingMutation>,
    String,
> {
    use crate::data::repositories::classification_settings::{
        load_classification_snapshot, ClassificationSettingMutation as Change,
    };
    let catalog = load_classification_snapshot(&mut *db)
        .await
        .map_err(|e| e.to_string())?;
    let mut labels = std::collections::HashMap::new();
    for c in catalog.available_categories() {
        labels.insert(c.label.to_lowercase(), c.id.clone());
        labels.insert(c.id.to_lowercase(), c.id);
    }
    for (label, id) in [
        ("开发", "development"),
        ("开发编码", "development"),
        ("dev", "development"),
        ("办公", "office"),
        ("浏览器", "browser"),
        ("通讯", "communication"),
        ("chat", "communication"),
        ("视频", "video"),
        ("音乐", "music"),
        ("游戏", "game"),
        ("设计", "design"),
        ("工具", "utility"),
        ("tools", "utility"),
        ("未分类", "other"),
        ("其他", "other"),
    ] {
        if catalog.resolve_category_by_id(id).is_some() {
            labels.entry(label.to_owned()).or_insert_with(|| id.into());
        }
    }
    let mut changes = vec![];
    let now = crate::platform::clock::unix_timestamp_millis_i64();
    let mut by_key =
        std::collections::BTreeMap::<String, std::collections::BTreeSet<String>>::new();
    for entry in candidates {
        if !crate::domain::classification::is_classifiable_app(&entry.exe_name) {
            continue;
        }
        let owner = catalog.app_owner(&entry.exe_name);
        if owner.is_empty() {
            continue;
        }
        by_key
            .entry(format!("__app_override::{owner}"))
            .or_default()
            .extend(entry.categories);
    }
    for (record, _) in activity {
        if let import::desktop_csv::ActivityKind::Web(web) = &record.kind {
            if let Some(category) = &web.category {
                let owner = catalog.web_owner(&web.normalized_domain);
                let key = crate::domain::web_links::group_domain(&owner).map_or_else(
                    || format!("__web_domain_override::{owner}"),
                    |root| format!("__web_site::{root}"),
                );
                by_key.entry(key).or_default().insert(category.clone());
            }
        }
    }
    for (key, categories) in by_key {
        if categories.len() != 1 {
            continue;
        }
        let name = categories.into_iter().next().expect("one category");
        let label = name.to_lowercase();
        if labels.get(&label).is_some_and(|id| id == "other") {
            continue;
        }
        let current: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key=?")
            .bind(&key)
            .fetch_optional(&mut *db)
            .await
            .map_err(|e| e.to_string())?;
        let grouped_site = key.starts_with("__web_site::");
        let mut value: Value = match current {
            Some(raw) => serde_json::from_str(&raw).map_err(|e| e.to_string())?,
            None if grouped_site => Value::Null,
            None => json!({}),
        };
        if value["category"].as_str().is_none_or(str::is_empty)
            && (value.is_object() || (grouped_site && value.is_null()))
        {
            let id = labels.entry(label).or_insert_with(|| {
                let id = format!("custom:category_{}", uuid::Uuid::new_v4().simple());
                changes.push(Change {
                    key: format!("__custom_category::{id}"),
                    value: Some(now.to_string()),
                });
                changes.push(Change {
                    key: format!("__category_label_override::{id}"),
                    value: Some(name),
                });
                id
            });
            if grouped_site {
                let mut next = value.clone();
                next["version"] = json!(2);
                next["category"] = json!(id);
                value = json!({"previous":value,"next":next});
            } else {
                value["category"] = json!(id);
                value["updatedAt"] = json!(now);
            }
            changes.push(Change {
                key,
                value: Some(value.to_string()),
            });
        }
    }
    Ok(changes)
}

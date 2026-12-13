//! An assignment is a compare-and-set on one visible desktop card. No
//! transaction survives the preview call or waits for a conversation.
use super::{Classification, TrackingHost};
use crate::{recording::classification_rules, ActivityError, CategoryEdit, ClassificationRules};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub profile: String,
    pub changes: Vec<Change>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub id: String,
    pub from: String,
    pub revision: String,
    pub to: Option<String>,
    pub create: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct Object {
    pub id: String,
    pub name: String,
    pub from: String,
    pub revision: String,
}

#[derive(Serialize)]
pub struct Outcome {
    pub preview: String,
    pub items: Vec<Item>,
    pub new_categories: BTreeMap<String, String>,
    pub conflicts: usize,
    pub changes_history: bool,
}

#[derive(Serialize)]
pub struct Item {
    pub id: String,
    pub name: Option<String>,
    pub from: Option<String>,
    pub to: String,
    pub target_name: Option<String>,
    pub status: &'static str,
}

fn hash(value: impl Serialize) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&value).expect("serializable classification"))
    )
}

pub fn objects(rules: &ClassificationRules) -> BTreeMap<String, Object> {
    let mut rows = BTreeMap::new();
    let mut members = BTreeMap::<_, Vec<_>>::new();
    for (member, parent) in &rules.app_links {
        members.entry(parent).or_default().push(member);
    }
    for app in &rules.apps {
        if !app.track || rules.app_links.contains_key(&app.exe) || app.exe == "activity:anonymous" {
            continue;
        }
        let id = format!("app:{}", app.exe);
        rows.insert(
            id.clone(),
            Object {
                id,
                name: app.name.clone(),
                from: app.category.clone(),
                revision: hash((app, members.get(&app.exe))),
            },
        );
    }
    for card in rules.websites.cards() {
        if !card.track || card.tracking_mixed {
            continue;
        }
        let id = format!("website:{}", card.identity);
        let revision = hash((&card.identity, &card.members, &card.category, &card.name));
        rows.insert(
            id.clone(),
            Object {
                id,
                name: card.name,
                from: card.category,
                revision,
            },
        );
    }
    rows
}

impl Plan {
    pub fn validate(&self) -> bool {
        let mut seen = BTreeSet::new();
        let mut labels = BTreeMap::new();
        !self.changes.is_empty()
            && self.changes.len() <= 1000
            && self.changes.iter().all(|c| {
                seen.insert(&c.id)
                    && !c.id.is_empty()
                    && !c.from.is_empty()
                    && !c.revision.is_empty()
                    && match (&c.to, &c.create) {
                        (Some(to), None) => !to.is_empty() && to != "anonymous",
                        (None, Some(name)) => {
                            !name.is_empty()
                                && name == name.trim()
                                && name.encode_utf16().count() <= 80
                                && !name.chars().any(char::is_control)
                                && labels
                                    .insert(name.to_lowercase(), name)
                                    .is_none_or(|prev| prev == name)
                        }
                        _ => false,
                    }
            })
    }
    fn resolve(&self, rules: &ClassificationRules, apply: bool) -> Outcome {
        let catalog: BTreeMap<_, _> = rules.categories.iter().cloned().collect();
        let names: BTreeSet<_> = catalog.values().map(|s| s.to_lowercase()).collect();
        let rows = objects(rules);
        let mut new_categories = BTreeMap::new();
        let mut items = Vec::new();
        let mut conflicts = 0;
        let mut changes_history = false;
        for c in &self.changes {
            let row = rows.get(&c.id);
            let to = c.to.clone().unwrap_or_else(|| {
                format!(
                    "custom:category_{}",
                    &hash((&self.profile, &c.create))[..24]
                )
            });
            let current = catalog.get(&to);
            let target_name = c.create.as_ref().or(current).cloned();
            let valid = match (&c.create, current) {
                (None, Some(_)) => true,
                (Some(label), Some(existing)) => label == existing,
                (Some(label), None) => !names.contains(&label.to_lowercase()),
                _ => false,
            };
            let status = match row {
                None => "missing",
                _ if !valid => "category_conflict",
                Some(r) if r.from == to => "already",
                Some(r) if r.from != c.from || r.revision != c.revision => "changed",
                _ => {
                    changes_history = true;
                    if let (Some(name), None) = (&c.create, current) {
                        new_categories.insert(to.clone(), name.clone());
                    }
                    if apply {
                        "applied"
                    } else {
                        "pending"
                    }
                }
            };
            if matches!(status, "missing" | "category_conflict" | "changed") {
                conflicts += 1;
            }
            items.push(Item {
                id: c.id.clone(),
                name: row.map(|r| r.name.clone()),
                from: row.map(|r| r.from.clone()),
                to,
                target_name,
                status,
            });
        }
        Outcome {
            preview: hash(self),
            items,
            new_categories,
            conflicts,
            changes_history,
        }
    }
}

impl Classification {
    pub async fn batch(
        &self,
        profile: &str,
        plan: Plan,
        preview: Option<&str>,
    ) -> Result<Outcome, ActivityError> {
        if !plan.validate() {
            return Err("Invalid classification plan".into());
        }
        if profile != plan.profile || preview.is_some_and(|proof| proof != hash(&plan)) {
            return Err(ActivityError::Conflict(
                "Preview the current plan for this profile".into(),
            ));
        }
        let _guard = match &self.signals {
            Some(host) if preview.is_some() => Some(host.projection().transition.lock().await),
            _ => None,
        };
        let mut tx = self.pool.begin().await.map_err(|e| e.to_string())?;
        let mut rules = classification_rules::load_in_tx(&mut tx).await?;
        let outcome = plan.resolve(&rules, preview.is_some());
        if preview.is_none() || !outcome.changes_history {
            tx.rollback().await.map_err(|e| e.to_string())?;
            return Ok(outcome);
        }
        let edits: BTreeMap<_, _> = outcome
            .items
            .iter()
            .filter(|item| item.status == "applied")
            .map(|item| (&item.id, &item.to))
            .collect();
        rules.apps.retain_mut(|a| {
            if let Some(category) = edits.get(&format!("app:{}", a.exe)) {
                a.category = category.to_string();
                true
            } else {
                false
            }
        });
        for card in rules.websites.cards() {
            if let Some(category) = edits.get(&format!("website:{}", card.identity)) {
                rules.websites.assign_category(&card, category);
            }
        }
        let categories = outcome
            .new_categories
            .iter()
            .map(|(id, label)| CategoryEdit {
                id: id.clone(),
                label: label.clone(),
                previous: None,
                previous_color: None,
                color: None,
                replacement: None,
            })
            .collect::<Vec<_>>();
        let sites = (!rules.websites.values.is_empty()).then_some(&rules.websites);
        classification_rules::save_in_tx(&mut tx, &rules.apps, sites, None, &categories).await?;
        tx.commit().await.map_err(|e| e.to_string())?;
        if let Some(host) = &self.signals {
            host.titles().invalidate_app_overrides();
            host.projection().note_tracking_policy_change();
            host.notify();
        }
        Ok(outcome)
    }
}
#[cfg(test)]
mod tests;

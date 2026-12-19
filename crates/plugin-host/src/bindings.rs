use super::{Capability, Host, Installed, Manifest};
use serde_json::Value;
use std::sync::Arc;

pub trait CapabilityData: Send + Sync {
    fn read(&self, locale: &str, now: i64, state: &Value) -> Result<Value, String>;
    fn apply(&self, command: Value, now: i64) -> Result<(), String>;
    fn suspend(&self, now: i64) -> Result<(), String>;
    fn delete_data(&self) -> Result<(), String>;
    fn uninstall_impact(
        &self,
        locale: &str,
        now: i64,
        fallback: &str,
    ) -> Result<Vec<String>, String>;
}

pub type DataProvider = dyn Fn(&Manifest) -> Result<Arc<dyn CapabilityData>, String> + Send + Sync;

pub(super) fn requires_binding(manifest: &Manifest) -> bool {
    manifest
        .capabilities
        .iter()
        .any(|c| matches!(c, Capability::Focus | Capability::Reminders))
}

impl Host {
    pub fn set_data_provider(&mut self, provider: Box<DataProvider>) -> Result<(), String> {
        self.provider = Some(provider);
        let retiring: Vec<_> = self
            .records
            .iter()
            .filter_map(|(id, r)| Some((id.clone(), r.retiring_at?)))
            .collect();
        for (id, at) in retiring {
            self.finish_removal(&id, at)?;
        }
        for id in self.pending_focus_pauses() {
            self.retry_focus_pause(&id);
        }
        Ok(())
    }

    pub(super) fn pending_focus_pauses(&self) -> Vec<String> {
        self.records
            .iter()
            .filter(|(_, r)| r.pending_focus_pause_at.is_some())
            .map(|(id, _)| id.clone())
            .collect()
    }

    // Pausing affects only running rows, so replay after a crash is idempotent.
    // Never suspend reminder rules, even if both capabilities share a plugin.
    pub(super) fn pause_pending_focus(&self, id: &str) -> Result<(), String> {
        let record = &self.records[id];
        let Some(at) = record.pending_focus_pause_at else {
            return Ok(());
        };
        let mut focus = record
            .files
            .as_ref()
            .ok_or("Missing disabled installation")?
            .manifest
            .clone();
        focus.capabilities.retain(|c| *c != Capability::Reminders);
        self.data_for(&focus)?
            .ok_or("Missing focus capability")?
            .suspend(at)
    }

    // A temporary database failure must not prevent the rest of the host from
    // starting or restart a suspended focus session.
    pub(super) fn retry_focus_pause(&mut self, id: &str) {
        if self.records[id].pending_focus_pause_at.is_none() {
            return;
        }
        if let Err(error) = self.pause_pending_focus(id) {
            eprintln!("Pause disabled focus plugin {id}: {error}");
            return;
        }
        let mut next = self.records[id].clone();
        next.pending_focus_pause_at = None;
        if let Err(error) = self.save(id, next) {
            eprintln!("Clear pending focus pause for {id}: {error}");
        }
    }

    pub(super) fn data_for(
        &self,
        manifest: &Manifest,
    ) -> Result<Option<Arc<dyn CapabilityData>>, String> {
        if !requires_binding(manifest) {
            return Ok(None);
        }
        let provider = self
            .provider
            .as_ref()
            .ok_or("Task capability unavailable")?;
        provider(manifest).map(Some)
    }

    pub fn providers(&self, capability: Capability) -> impl Iterator<Item = Installed> + '_ {
        self.records.keys().filter_map(move |id| {
            self.bound_installation(id)
                .filter(|p| p.manifest.capabilities.contains(&capability))
        })
    }

    pub fn bound_installation(&self, id: &str) -> Option<Installed> {
        let record = self.records.get(id)?;
        let files = self.current(id, &record.generation).ok()?.files.as_ref()?;
        if self.provider.is_none() || !requires_binding(&files.manifest) {
            return None;
        }
        record.installed()
    }
}

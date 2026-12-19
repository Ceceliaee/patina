pub use patina_plugin_sdk::{Capability, Control, Manifest, RowClock, layout};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use patina_plugin_sdk::installation::{Installed, Preview};
pub use patina_plugin_sdk::notification::{
    NoticeChoices, NoticeContent, NoticeContext, NoticeTarget,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notice {
    pub id: String,
    pub generation: String,
    pub at_ms: i64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<NoticeContent>,
    #[serde(default)]
    pub source: Option<i64>,
    #[serde(default)]
    pub usage: bool,
    #[serde(default)]
    pub focus_task: Option<(String, i64, i64)>,
}

pub use patina_plugin_sdk::installation::now_ms;

/// Display-only metadata. Capabilities and install proofs come from InspectOfficial.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfficialListing {
    pub id: String,
    #[serde(default)]
    pub requires_service: bool,
    pub version: String,
    pub name: String,
    pub names: std::collections::BTreeMap<String, String>,
}

impl From<&Manifest> for OfficialListing {
    fn from(manifest: &Manifest) -> Self {
        Self {
            id: manifest.id.clone(),
            requires_service: manifest.requires_service,
            version: manifest.version.clone(),
            name: manifest.name.clone(),
            names: manifest
                .presentation
                .as_ref()
                .map(|p| p.names.clone())
                .unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OfficialStatus {
    #[serde(default)]
    pub last_checked_ms: Option<i64>,
    /// Installed IDs verified by the host, independent of available updates.
    #[serde(default)]
    pub official_installed: Vec<String>,
    pub available: Vec<OfficialListing>,
    /// Cached plugin ownership. Reading the catalog never signs in or refreshes online.
    #[serde(default)]
    pub account: PluginAccount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountError {
    InvalidEmail,
    InvalidCode,
    NotRegistered,
    RateLimited,
    Unavailable,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PluginAccount {
    pub configured: bool,
    pub pending: bool,
    #[serde(default)]
    pub registration_failed: bool,
    #[serde(default)]
    pub auth_error: Option<AccountError>,
    /// Ephemeral simulated delivery in the local, debug-only harness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demo_code: Option<String>,
    pub email: Option<String>,
    /// Purchases are scoped to exact manifest IDs. Legacy periods grant no purchases.
    #[serde(default)]
    pub owned_plugins: Vec<String>,
}

impl PluginAccount {
    pub fn authorized_plugins(&self) -> &[String] {
        if self.configured && !self.pending && self.email.as_ref().is_some_and(|e| !e.is_empty()) {
            &self.owned_plugins
        } else {
            &[]
        }
    }

    pub fn owns_plugin(&self, id: &str) -> bool {
        !id.is_empty() && self.authorized_plugins().iter().any(|owned| owned == id)
    }
}

#[derive(Serialize, Deserialize)]
pub enum ToolRequest {
    List,
    DisplayFailed,
    RetryDisplay,
    Shortcuts,
    Stopping(String, String),
    Restore(String),
    Notices(bool),
    Submit {
        id: String,
        generation: String,
        button: String,
        fields: std::collections::BTreeMap<String, String>,
    },
    Acknowledge(Notice, String),
    Presented(Notice),
    Preferences,
    SavePreferences(patina_activity_model::NoticePreferencesPatch),
    Inspect(PathBuf),
    Install(PathBuf, Preview),
    SelectTab {
        id: String,
        generation: String,
        tab: String,
    },
    Panel {
        id: String,
        generation: String,
        action: Option<String>,
        remember: bool,
    },
    Uninstall {
        id: String,
        generation: String,
    },
    SetEnabled {
        id: String,
        generation: String,
        enabled: bool,
    },
    OfficialStatus,
    CheckOfficial,
    InspectOfficial(String),
    InstallOfficial(Preview),
    OpenAccount,
    RegisterAccount,
    CancelRegistration,
    RequestLoginCode {
        email: String,
    },
    LoginAccount {
        email: String,
        code: String,
    },
    RefreshAccount,
    LogoutAccount,
    AccountStatus,
    RevealDirectory(String, String),
}

/// A tool call pairs the host command with its response before it enters the wire.
pub struct ToolCall<T> {
    request: ToolRequest,
    result: std::marker::PhantomData<fn() -> T>,
}
impl<T> ToolCall<T> {
    pub fn into_request(self) -> ToolRequest {
        self.request
    }
    fn new(request: ToolRequest) -> Self {
        Self {
            request,
            result: std::marker::PhantomData,
        }
    }
}
pub mod call {
    use super::*;
    pub fn list() -> ToolCall<crate::ToolList> {
        ToolCall::new(ToolRequest::List)
    }
    pub fn account_status() -> ToolCall<PluginAccount> {
        ToolCall::new(ToolRequest::AccountStatus)
    }
    pub fn reveal_directory(id: String, generation: String) -> ToolCall<()> {
        ToolCall::new(ToolRequest::RevealDirectory(id, generation))
    }
    pub fn display_failed() -> ToolCall<()> {
        ToolCall::new(ToolRequest::DisplayFailed)
    }
    pub fn retry_display() -> ToolCall<()> {
        ToolCall::new(ToolRequest::RetryDisplay)
    }
    pub fn shortcuts() -> ToolCall<Vec<patina_activity_model::Shortcut>> {
        ToolCall::new(ToolRequest::Shortcuts)
    }
    pub fn stopping(id: String, generation: String) -> ToolCall<Vec<String>> {
        ToolCall::new(ToolRequest::Stopping(id, generation))
    }
    pub fn restore(id: String) -> ToolCall<Installed> {
        ToolCall::new(ToolRequest::Restore(id))
    }
    pub fn notices(dialog: bool) -> ToolCall<Vec<Notice>> {
        ToolCall::new(ToolRequest::Notices(dialog))
    }
    pub fn submit(
        id: String,
        generation: String,
        button: String,
        fields: std::collections::BTreeMap<String, String>,
    ) -> ToolCall<Vec<Control>> {
        ToolCall::new(ToolRequest::Submit {
            id,
            generation,
            button,
            fields,
        })
    }
    pub fn acknowledge(notice: Notice, choice: String) -> ToolCall<()> {
        ToolCall::new(ToolRequest::Acknowledge(notice, choice))
    }
    pub fn presented(notice: Notice) -> ToolCall<()> {
        ToolCall::new(ToolRequest::Presented(notice))
    }
    pub fn preferences() -> ToolCall<patina_activity_model::NoticePreferences> {
        ToolCall::new(ToolRequest::Preferences)
    }
    pub fn save_preferences(
        patch: patina_activity_model::NoticePreferencesPatch,
    ) -> ToolCall<patina_activity_model::NoticePreferences> {
        ToolCall::new(ToolRequest::SavePreferences(patch))
    }
    pub fn inspect(path: PathBuf) -> ToolCall<Preview> {
        ToolCall::new(ToolRequest::Inspect(path))
    }
    pub fn install(path: PathBuf, preview: Preview) -> ToolCall<Installed> {
        ToolCall::new(ToolRequest::Install(path, preview))
    }
    pub fn official_status() -> ToolCall<OfficialStatus> {
        ToolCall::new(ToolRequest::OfficialStatus)
    }
    pub fn check_official() -> ToolCall<OfficialStatus> {
        ToolCall::new(ToolRequest::CheckOfficial)
    }
    pub fn inspect_official(id: String) -> ToolCall<Preview> {
        ToolCall::new(ToolRequest::InspectOfficial(id))
    }
    pub fn install_official(preview: Preview) -> ToolCall<Installed> {
        ToolCall::new(ToolRequest::InstallOfficial(preview))
    }
    pub fn open_account() -> ToolCall<PluginAccount> {
        ToolCall::new(ToolRequest::OpenAccount)
    }
    pub fn register_account() -> ToolCall<PluginAccount> {
        ToolCall::new(ToolRequest::RegisterAccount)
    }
    pub fn cancel_registration() -> ToolCall<PluginAccount> {
        ToolCall::new(ToolRequest::CancelRegistration)
    }
    pub fn request_login_code(email: String) -> ToolCall<PluginAccount> {
        ToolCall::new(ToolRequest::RequestLoginCode { email })
    }
    pub fn login_account(email: String, code: String) -> ToolCall<PluginAccount> {
        ToolCall::new(ToolRequest::LoginAccount { email, code })
    }
    pub fn refresh_account() -> ToolCall<PluginAccount> {
        ToolCall::new(ToolRequest::RefreshAccount)
    }
    pub fn logout_account() -> ToolCall<PluginAccount> {
        ToolCall::new(ToolRequest::LogoutAccount)
    }
    pub fn select_tab(id: String, generation: String, tab: String) -> ToolCall<Vec<Control>> {
        ToolCall::new(ToolRequest::SelectTab {
            id,
            generation,
            tab,
        })
    }
    pub fn panel(
        id: String,
        generation: String,
        action: Option<String>,
        remember: bool,
    ) -> ToolCall<Vec<Control>> {
        ToolCall::new(ToolRequest::Panel {
            id,
            generation,
            action,
            remember,
        })
    }
    pub fn uninstall(id: String, generation: String) -> ToolCall<()> {
        ToolCall::new(ToolRequest::Uninstall { id, generation })
    }
    pub fn set_enabled(id: String, generation: String, enabled: bool) -> ToolCall<()> {
        ToolCall::new(ToolRequest::SetEnabled {
            id,
            generation,
            enabled,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::PluginAccount;

    #[test]
    fn ownership_requires_a_signed_in_account_and_an_exact_manifest_id() {
        let mut account = PluginAccount {
            configured: true,
            email: Some("person@example.org".into()),
            owned_plugins: vec!["patina.notes".into()],
            ..Default::default()
        };
        assert!(account.owns_plugin("patina.notes"));
        for id in ["patina", "patina.notes-pro", "Patina.notes", ""] {
            assert!(!account.owns_plugin(id));
        }
        account.configured = false;
        assert!(!account.owns_plugin("patina.notes"));
        account.configured = true;
        account.pending = true;
        assert!(!account.owns_plugin("patina.notes"));
        account.pending = false;
        account.email = None;
        assert!(!account.owns_plugin("patina.notes"));
        assert!(account.authorized_plugins().is_empty());
    }
}

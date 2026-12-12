use crate::Release;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Installing,
    Failed,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Request {
    Status,
    Check,
    Recheck,
    Download,
}
/// The windows to reopen after an unattended installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundWindows {
    Tray,
    Mini { expanded: bool },
    Main { mini_expanded: Option<bool> },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub installed_version: String,
    #[serde(default)]
    pub automatic: bool,
    #[serde(default)]
    pub background_install_supported: bool,
    pub phase: Phase,
    pub release: Option<Release>,
    #[serde(rename = "received")]
    pub received_bytes: u64,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn idle(installed_version: &str) -> Self {
        Self {
            installed_version: installed_version.to_owned(),
            automatic: false,
            background_install_supported: false,
            phase: Phase::Idle,
            release: None,
            received_bytes: 0,
            error: None,
        }
    }
}

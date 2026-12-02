mod client;
mod features;
pub mod preview;
#[cfg(all(test, feature = "test-support"))]
mod test_support;
mod windows;

/// Windows groups and caches taskbar icons by this identifier.
pub const SHELL_APP_ID: &str = if cfg!(feature = "local-fix") {
    "Ceceliaee.Patina.LocalFix"
} else if !cfg!(feature = "distribution") {
    "Ceceliaee.Patina.Dev"
} else {
    patina_desktop_protocol::APP_ID
};

pub use client::run_if_requested;
pub use windows::mini::geometry::MINI_PANEL_SIZE_DIP;

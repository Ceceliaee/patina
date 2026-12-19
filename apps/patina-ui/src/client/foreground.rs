use super::{Client, WindowRequest};
use patina_desktop_protocol::tools::ToolRequest;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, GetForegroundWindow};

fn opens_browser(request: &WindowRequest) -> bool {
    matches!(
        request,
        WindowRequest::OpenExternal(_)
            | WindowRequest::Tools(ToolRequest::OpenAccount | ToolRequest::RegisterAccount)
    )
}

fn can_delegate(host: u32, main: Option<usize>, foreground: usize) -> bool {
    !matches!(host, 0 | u32::MAX)
        && host != std::process::id()
        && foreground != 0
        && main == Some(foreground)
}

impl Client {
    pub(super) fn allow_browser_launch(&self, request: &WindowRequest) {
        if !opens_browser(request) {
            return;
        }
        // The click belongs to the UI, but the resident host calls ShellExecuteW.
        // Delegate only to our pipe peer while the main window is still in front.
        let host = self.host_pid.get();
        let foreground = unsafe { GetForegroundWindow() }.0 as usize;
        if can_delegate(host, self.main_hwnd.get(), foreground) {
            let _ = unsafe { AllowSetForegroundWindow(host) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_browser_requests_can_delegate_foreground() {
        assert!(opens_browser(&WindowRequest::OpenExternal(
            "https://example.org/".into()
        )));
        assert!(opens_browser(&WindowRequest::Tools(
            ToolRequest::OpenAccount
        )));
        assert!(opens_browser(&WindowRequest::Tools(
            ToolRequest::RegisterAccount
        )));
        for request in [
            ToolRequest::CancelRegistration,
            ToolRequest::RequestLoginCode {
                email: String::new(),
            },
            ToolRequest::LoginAccount {
                email: String::new(),
                code: String::new(),
            },
            ToolRequest::AccountStatus,
            ToolRequest::RefreshAccount,
            ToolRequest::LogoutAccount,
            ToolRequest::OfficialStatus,
            ToolRequest::CheckOfficial,
        ] {
            assert!(!opens_browser(&WindowRequest::Tools(request)));
        }
        assert!(!opens_browser(&WindowRequest::Today));
    }

    #[test]
    fn only_the_foreground_main_window_can_delegate_to_its_host() {
        let host = if std::process::id() == 10 { 11 } else { 10 };
        assert!(can_delegate(host, Some(1), 1));
        assert!(!can_delegate(host, Some(1), 2));
        assert!(!can_delegate(host, None, 1));
        assert!(!can_delegate(host, Some(0), 0));
        for invalid in [0, u32::MAX, std::process::id()] {
            assert!(!can_delegate(invalid, Some(1), 1));
        }
    }
}

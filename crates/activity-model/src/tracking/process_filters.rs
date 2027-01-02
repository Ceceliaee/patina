use super::session_identity::WindowTrackingCandidate;

// Sorted for binary search across live sampling, imported facts and classification.
// Window titles and process-name heuristics need context and stay out of this list.
const EXCLUDED_EXECUTABLE_STEMS: &[&str] = &[
    "applicationframehost",
    "consent",
    "control",
    "csrss",
    "ctfmon",
    "dllhost",
    "dwm",
    "fontdrvhost",
    "gameinputsvc",
    "hrupdate",
    "lockapp",
    "logonui",
    "lsass",
    "mmc",
    "msiexec",
    "openwith",
    "pickerhost",
    "regedit",
    "runtimebroker",
    "searchapp",
    "searchhost",
    "searchindexer",
    "securityhealthsystray",
    "services",
    "shellexperiencehost",
    "shellhost",
    "sihost",
    "smartscreen",
    "smss",
    "startmenuexperiencehost",
    "svchost",
    "system",
    "taskhostw",
    "taskmgr",
    "textinputhost",
    "un",
    "un_a",
    "unins",
    "unins000",
    "uninstall",
    "userinit",
    "usoclient",
    "wininit",
    "winlogon",
    "wuauclt",
];

// These Windows components were filtered only during live sampling. Keep
// existing and imported facts visible, and match complete executable names.
const LIVE_ONLY_SYSTEM_EXES: &[&str] = &[
    "atbroker.exe",
    "backgroundtaskhost.exe",
    "browser_broker.exe",
    "cloudexperiencehostbroker.exe",
    "copilotlibrarybroker.exe",
    "credentialuibroker.exe",
    "dmnotificationbroker.exe",
    "filedialogbroker.exe",
    "peopleexperiencehost.exe",
    "pinenrollmentbroker.exe",
    "searchfilterhost.exe",
    "searchprotocolhost.exe",
    "searchui.exe",
    "searchuxhost.exe",
    "sensorruntimebroker.exe",
    "systemsettingsbroker.exe",
    "systray.exe",
    "uimgrbroker.exe",
    "useraccountbroker.exe",
    "wkspbroker.exe",
];

fn executable_file_name(canonical_name: &str) -> &str {
    canonical_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
}

pub(crate) fn is_excluded_executable(canonical_name: &str) -> bool {
    is_excluded_file_name(executable_file_name(canonical_name))
}

fn is_excluded_file_name(name: &str) -> bool {
    let stem = name.strip_suffix(".exe").unwrap_or(name);
    stem.is_empty() || EXCLUDED_EXECUTABLE_STEMS.binary_search(&stem).is_ok()
}

pub fn should_track(exe_name: &str) -> bool {
    let lower_name = crate::classification::canonical_exe(exe_name);
    let name = executable_file_name(&lower_name);
    if is_excluded_file_name(name) || LIVE_ONLY_SYSTEM_EXES.binary_search(&name).is_ok() {
        return false;
    }

    if is_temporary_executable_process(&lower_name) {
        return false;
    }

    if is_lifecycle_utility_process(&lower_name) {
        return false;
    }

    true
}

pub(super) fn is_trackable_explorer_window(window: WindowTrackingCandidate<'_>) -> bool {
    if window.exe_name.to_lowercase() != "explorer.exe" {
        return true;
    }

    matches!(
        window.window_class.to_lowercase().as_str(),
        "cabinetwclass" | "explorewclass"
    )
}

pub(super) fn is_desktop_shell_window(window: WindowTrackingCandidate<'_>) -> bool {
    let lower_name = window.exe_name.to_lowercase();
    let has_title = !window.title.trim().is_empty();
    if !has_title
        && matches!(
            lower_name.as_str(),
            "ui32.exe" | "wallpaper32.exe" | "wallpaper64.exe" | "wallpaperengine.exe"
        )
    {
        return true;
    }

    matches!(
        window.window_class.to_lowercase().as_str(),
        "progman"
            | "workerw"
            | "shelldll_defview"
            | "syslistview32"
            | "shell_traywnd"
            | "shell_secondarytraywnd"
    )
}

pub(super) fn is_lifecycle_utility_window(window: WindowTrackingCandidate<'_>) -> bool {
    if !is_lifecycle_metadata_candidate_executable(window.exe_name) {
        return false;
    }

    has_lifecycle_metadata_signal(window.title)
}

fn is_lifecycle_utility_process(lower_name: &str) -> bool {
    let normalized = lower_name.trim().trim_matches('"');
    let stem = normalized.strip_suffix(".exe").unwrap_or(normalized);

    if stem.is_empty() {
        return false;
    }

    if is_standalone_uninstaller_app_stem(stem) {
        return false;
    }

    if matches!(
        stem,
        "setup"
            | "install"
            | "installer"
            | "uninstall"
            | "uninstaller"
            | "unins"
            | "unins000"
            | "update"
            | "updater"
            | "upgrade"
            | "remove"
            | "maintenance"
            | "maintenancetool"
    ) {
        return true;
    }

    let mut tokens = stem
        .split(|ch: char| ch == '-' || ch == '_' || ch == '.' || ch.is_whitespace())
        .filter(|token| !token.is_empty());

    let first = tokens.next();
    let second = tokens.next();
    if first.is_none() || second.is_none() {
        return false;
    }

    std::iter::once(first.unwrap())
        .chain(std::iter::once(second.unwrap()))
        .chain(tokens)
        .any(|token| {
            matches!(
                token,
                "setup"
                    | "install"
                    | "installer"
                    | "uninstall"
                    | "uninstaller"
                    | "unins"
                    | "unins000"
                    | "update"
                    | "updater"
                    | "upgrade"
                    | "remove"
                    | "maintenance"
                    | "maintenancetool"
            )
        })
}

fn is_temporary_executable_process(lower_name: &str) -> bool {
    lower_name.trim().trim_matches('"').ends_with(".tmp")
}

fn is_standalone_uninstaller_app_stem(stem: &str) -> bool {
    let compact: String = stem
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect();

    matches!(
        compact.as_str(),
        "geek"
            | "geekuninstaller"
            | "revouninstaller"
            | "revouninstallerpro"
            | "iobituninstaller"
            | "hibituninstaller"
            | "bcuninstaller"
            | "bulkcrapuninstaller"
            | "uninstalr"
    )
}

fn is_lifecycle_metadata_candidate_executable(exe_name: &str) -> bool {
    let normalized = exe_name.trim().trim_matches('"').to_lowercase();
    let stem = normalized
        .strip_suffix(".exe")
        .unwrap_or(normalized.as_str());
    if stem.is_empty() {
        return false;
    }

    let tokens: Vec<&str> = stem
        .split(|ch: char| ch == '-' || ch == '_' || ch == '.' || ch.is_whitespace())
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.len() < 2 {
        return false;
    }

    let has_version = tokens.iter().any(|token| is_version_like_token(token));
    if !has_version {
        return false;
    }

    tokens.iter().any(|token| {
        matches!(
            *token,
            "win"
                | "windows"
                | "x64"
                | "x86"
                | "amd64"
                | "arm64"
                | "ia32"
                | "portable"
                | "release"
                | "latest"
                | "beta"
                | "alpha"
                | "nightly"
                | "stable"
                | "desktop"
                | "app"
        )
    })
}

fn is_version_like_token(token: &str) -> bool {
    let raw = token.trim();
    if raw.is_empty() {
        return false;
    }

    let version = raw.strip_prefix('v').unwrap_or(raw);
    if version.chars().all(|ch| ch.is_ascii_digit()) {
        return true;
    }

    let mut segment_count = 0usize;
    for segment in version.split('.') {
        if segment.is_empty() || !segment.chars().all(|ch| ch.is_ascii_digit()) {
            return false;
        }
        segment_count += 1;
    }

    (2..=6).contains(&segment_count)
}

fn has_lifecycle_metadata_signal(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }

    if trimmed.contains("安装")
        || trimmed.contains("卸载")
        || trimmed.contains("更新")
        || trimmed.contains("维护工具")
        || trimmed.contains("瀹夎")
        || trimmed.contains("鍗歌浇")
        || trimmed.contains("鏇存柊")
        || trimmed.contains("缁存姢宸ュ叿")
    {
        return true;
    }

    trimmed
        .to_lowercase()
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .any(|token| {
            matches!(
                token,
                "setup"
                    | "install"
                    | "installer"
                    | "installation"
                    | "installing"
                    | "uninstall"
                    | "uninstaller"
                    | "uninstallation"
                    | "uninstalling"
                    | "unins"
                    | "unins000"
                    | "update"
                    | "updater"
                    | "updating"
                    | "upgrade"
                    | "remove"
                    | "maintenance"
                    | "maintenancetool"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::should_track;
    use crate::activity_read_model::should_track_activity_fact;
    use crate::classification::{is_classifiable_app, ClassificationSnapshot};
    use crate::tracking::{is_trackable_window, WindowTrackingCandidate};

    #[test]
    fn excluded_processes_stay_out_of_sampling_reports_and_classification() {
        assert!(super::EXCLUDED_EXECUTABLE_STEMS.is_sorted());
        let snapshot = ClassificationSnapshot::default();
        for stem in super::EXCLUDED_EXECUTABLE_STEMS {
            for name in [
                stem.to_string(),
                format!("  \"{}.EXE\" ", stem.to_uppercase()),
                format!(r"C:\Windows\System32\{stem}.exe"),
            ] {
                assert!(!should_track(&name), "{name}");
                assert!(!should_track_activity_fact(&name, "App", ""), "{name}");
                assert!(!is_classifiable_app(&name), "{name}");
                assert!(snapshot.tracked_app_owner(&name).is_none(), "{name}");
            }
        }
        for name in [
            "csrss-helper.exe",
            r"C:\Apps\csrss.exe\editor.exe",
            "msiexec-tools.exe",
            "explorer.exe",
            "WindowsTerminal.exe",
            "conhost.exe",
            "chromium.exe",
            "obsidian-1.15.1.exe",
            "hipslog.exe",
        ] {
            assert!(should_track(name), "{name}");
            assert!(should_track_activity_fact(name, "App", ""), "{name}");
            assert!(is_classifiable_app(name), "{name}");
            assert!(snapshot.tracked_app_owner(name).is_some(), "{name}");
        }
    }

    #[test]
    fn system_components_require_an_exact_match_during_live_sampling() {
        assert!(super::LIVE_ONLY_SYSTEM_EXES.is_sorted());
        let snapshot = ClassificationSnapshot::default();
        for &exe in super::LIVE_ONLY_SYSTEM_EXES {
            let window = WindowTrackingCandidate::from_window_fields(exe, "", "Window", false);
            assert!(!is_trackable_window(Some(window)), "{exe}");
            let path = format!(r"C:\Windows\{}", exe.to_uppercase());
            assert!(!should_track(&path), "{path}");
            assert!(should_track_activity_fact(exe, "App", ""), "{exe}");
            assert!(is_classifiable_app(exe), "{exe}");
            assert!(snapshot.tracked_app_owner(exe).is_some(), "{exe}");
        }
        for exe in [
            "SearchMyFiles.exe",
            "SearchHostTools.exe",
            "TradeBroker.exe",
            "MonitorSysTray.exe",
            "MyTaskHost.exe",
            "EditorRuntimeHost.exe",
            "AfterFX.exe",
        ] {
            let window = WindowTrackingCandidate::from_window_fields(exe, "", "Window", false);
            assert!(is_trackable_window(Some(window)), "{exe}");
            assert!(should_track_activity_fact(exe, "App", ""), "{exe}");
            assert!(is_classifiable_app(exe), "{exe}");
            assert!(snapshot.tracked_app_owner(exe).is_some(), "{exe}");
        }
    }

    #[test]
    fn foreground_identity_distinguishes_windows_sharing_an_executable() {
        for (exe, class, title, foreground) in [
            ("explorer.exe", "CabinetWClass", "Folder", true),
            ("explorer.exe", "ExploreWClass", "", true),
            ("explorer.exe", "WorkerW", "Desktop", false),
            ("explorer.exe", "Progman", "", false),
            ("wallpaper64.exe", "Other", "", false),
            ("wallpaper64.exe", "Other", "Preferences", true),
            ("reader.exe", "WorkerW", "Desktop", false),
        ] {
            for name in [exe.to_owned(), exe.to_ascii_uppercase()] {
                for class_name in [class.to_owned(), class.to_ascii_lowercase()] {
                    for afk in [false, true] {
                        let window = WindowTrackingCandidate::from_window_fields(
                            &name,
                            title,
                            &class_name,
                            afk,
                        );
                        assert_eq!(
                            is_trackable_window(Some(window)),
                            foreground && !afk,
                            "{name} {class_name} {title:?} afk={afk}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn foreground_process_filters_preserve_the_boundary_across_ascii_case() {
        for (exe, trackable) in [
            ("SearchUI.exe", false),
            ("SearchFilterHost.exe", false),
            ("BackgroundTaskHost.exe", false),
            ("CredentialUIBroker.exe", false),
            ("Systray.exe", false),
            ("hrupdate.exe", false),
            ("openwith.exe", false),
            ("tool-setup.exe", false),
            ("package-3.4.tmp", false),
            ("geek-uninstaller.exe", true),
            ("reader.exe", true),
        ] {
            for i in 0..exe.len() {
                let mut name = exe.to_owned();
                name[i..].make_ascii_uppercase();
                assert_eq!(should_track(&name), trackable, "{name}");
            }
        }
    }

    #[test]
    fn application_frame_host_remains_untrackable() {
        assert!(!should_track("ApplicationFrameHost.exe"));
        assert!(!should_track("applicationframehost.exe"));
        assert!(should_track("WinStore.App.exe"));
    }
}

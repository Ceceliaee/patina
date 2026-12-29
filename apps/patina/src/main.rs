#![windows_subsystem = "windows"]

#[cfg(target_env = "msvc")]
mod delay_load;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
            &windows::core::HSTRING::from(patina_ui::SHELL_APP_ID),
        )?;
    }
    if let Some(result) = patina::run_child_if_requested() {
        return result;
    }
    let (send, actions) = async_channel::unbounded();
    let mut args = std::env::args_os().skip(1);
    let mut parent = None;
    let mut autostart = false;
    let mut resume = None;
    while let Some(arg) = args.next() {
        if arg == "--delete-app-data" && args.len() == 0 {
            return Ok(patina::delete_app_data()?);
        }
        if arg == "--setup-login" {
            let [parent] = args
                .collect::<Vec<_>>()
                .try_into()
                .map_err(|_| "invalid setup login arguments")?;
            return patina::enable_setup_login(
                (!parent.is_empty()).then(|| std::path::Path::new(&parent)),
            );
        }
        if (arg == "--remove-registration" || arg == "--remove-cli") && args.len() == 0 {
            return Ok(patina::remove_registration(arg == "--remove-registration")?);
        }
        if arg == "--handoff-tauri-login" {
            let [parent, previous] = args
                .collect::<Vec<_>>()
                .try_into()
                .map_err(|_| "invalid login handoff arguments")?;
            return patina::handoff_tauri_login(
                (!parent.is_empty()).then(|| std::path::Path::new(&parent)),
                previous.to_str().ok_or("invalid previous login identity")?,
            );
        }
        if arg == "--upgrade-tauri-profile" {
            let [profile_parent, roaming, key] = args
                .collect::<Vec<_>>()
                .try_into()
                .map_err(|_| "Invalid profile upgrade arguments")?;
            return patina::adopt_tauri_profile(
                (!profile_parent.is_empty()).then(|| std::path::Path::new(&profile_parent)),
                std::path::Path::new(&roaming),
                &key,
            );
        }
        if arg == "--autostart" {
            autostart = true;
            continue;
        }
        use patina_updater::BackgroundWindows;
        if let Some(windows) = match arg.to_str() {
            Some("--resume-tray") => Some(BackgroundWindows::Tray),
            Some("--resume-mini") => Some(BackgroundWindows::Mini { expanded: true }),
            Some("--resume-mini-collapsed") => Some(BackgroundWindows::Mini { expanded: false }),
            Some("--resume-main-minimized") => Some(BackgroundWindows::Main {
                mini_expanded: None,
            }),
            Some("--resume-main-minimized-mini") => Some(BackgroundWindows::Main {
                mini_expanded: Some(true),
            }),
            Some("--resume-main-minimized-mini-collapsed") => Some(BackgroundWindows::Main {
                mini_expanded: Some(false),
            }),
            _ => None,
        } {
            resume = Some(windows);
            continue;
        }
        if arg == "--profile-parent" || arg == "-a" {
            autostart |= arg == "-a";
            parent = Some(args.next().ok_or("missing profile parent")?.into());
            continue;
        }
        let action = if arg == "--main" {
            patina::Action::Main
        } else if arg == "--today" {
            patina::Action::Today
        } else if arg == "--mini" {
            patina::Action::Mini { focus: true }
        } else {
            return Err("Usage: patina [--main | --today | --mini]".into());
        };
        send.try_send(action)?;
    }
    patina::launch(send, actions, parent, true, autostart, resume)
}

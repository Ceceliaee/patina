use patina_activity::{ActivityError, DesktopBehaviorSettings};
use patina_desktop_protocol::RequestError;
use std::{io, path::Path};

/// Commit the installer opt-in without starting the recorder, tray or windows.
pub fn enable_setup_login(parent: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
    if patina_updater::Service::installation_directory(&std::env::current_exe()?).is_none() {
        return Err("login setup requires an installed copy of Patina".into());
    }
    let parent = parent
        .map(|p| p.components().collect())
        .or_else(crate::profile_parent_from_env);
    let root = crate::profile_root(parent.as_deref(), crate::ProfileUse::Launch)?;
    let entry = crate::login::LoginEntry::new(&root, parent.as_deref())?;
    enable_new_profile_login(&root, |enabled| {
        let entry = entry.desktop_entry()?;
        if enabled && entry.status() == patina_desktop_protocol::LoginStatus::DisabledByWindows {
            return Err(io::Error::other("startup disabled in Windows"));
        }
        let previous = entry.registered()?;
        entry.apply(enabled)?;
        Ok(previous)
    })
}

fn enable_new_profile_login(
    root: &Path,
    login: impl Fn(bool) -> io::Result<bool>,
) -> Result<(), Box<dyn std::error::Error>> {
    let _lock = crate::lock_profile(root)?;
    let database = root.join("patina.db");
    // Never apply a first-install choice to a restored, relocated or older profile.
    if !root.ends_with(crate::PROFILE_DIRECTORY)
        || database.try_exists()?
        || root.join("database-location.json").try_exists()?
    {
        return Err("use Settings to change startup for an existing profile".into());
    }
    let db = crate::DesktopDatabase::open(&database)?;
    db.runtime.block_on(async {
        let prefs =
            patina_activity::Preferences::new(db.pool.clone(), patina_activity::Locale::EnUs);
        let initial = prefs.preferences().await?;
        let mut edited = initial.clone();
        edited.desktop.launch_at_login = true;
        save(
            initial.desktop,
            initial.desktop,
            edited.desktop,
            login,
            |_| Ok(()),
            prefs.save_preferences(initial, edited),
        )
        .await?;
        Ok(())
    })
}

pub(super) async fn save(
    current: DesktopBehaviorSettings,
    original: DesktopBehaviorSettings,
    edited: DesktopBehaviorSettings,
    login: impl Fn(bool) -> io::Result<bool>,
    visibility: impl Fn(DesktopBehaviorSettings) -> io::Result<()>,
    persist: impl Future<Output = Result<(), ActivityError>>,
) -> Result<DesktopBehaviorSettings, RequestError> {
    if original != current && original != edited {
        return Err(RequestError::Conflict(
            "resident settings changed since loading".into(),
        ));
    }
    let desired = if original == edited { current } else { edited };
    let login_changed = desired.launch_at_login != current.launch_at_login;
    let previous_registration = login_changed
        .then(|| login(desired.launch_at_login))
        .transpose()
        .map_err(|e| e.to_string())?;
    let result = match visibility(desired) {
        Ok(()) => persist.await.map_err(super::activity_error),
        Err(error) => Err(RequestError::Rejected(error.to_string())),
    };
    if let Err(error) = result {
        let icon = visibility(current);
        let registration = previous_registration.map(login).transpose();
        if icon.is_err() || registration.is_err() {
            return Err(RequestError::Rejected(format!(
                "{error}; restore tray: {icon:?}, restore login: {registration:?}"
            )));
        }
        return Err(error);
    }
    Ok(desired)
}

#[cfg(test)]
mod tests {
    use super::*;
    use patina_activity::{Locale, Preferences, open_database};
    use std::cell::Cell;

    #[test]
    fn setup_opt_in_is_persistent_and_cannot_replace_existing_preferences() {
        let dir = tempfile::tempdir().unwrap();
        for allowed in [false, true] {
            let root = dir
                .path()
                .join(allowed.to_string())
                .join(crate::PROFILE_DIRECTORY);
            std::fs::create_dir_all(&root).unwrap();
            let registered = Cell::new(false);
            let result = enable_new_profile_login(&root, |value| {
                if !allowed {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                Ok(registered.replace(value))
            });
            assert_eq!(result.is_ok(), allowed);
            assert_eq!(registered.get(), allowed);
            assert!(enable_new_profile_login(&root, |_| panic!("replayed setup")).is_err());
            let db = crate::DesktopDatabase::open(&root.join("patina.db")).unwrap();
            let saved = db
                .runtime
                .block_on(patina_activity::load_app_preferences(db.pool.clone()))
                .unwrap();
            assert_eq!(saved.desktop.launch_at_login, allowed);
        }

        let relocated = dir.path().join(crate::PROFILE_DIRECTORY);
        std::fs::create_dir(&relocated).unwrap();
        std::fs::write(relocated.join("database-location.json"), b"{}").unwrap();
        assert!(enable_new_profile_login(&relocated, |_| panic!("relocated profile")).is_err());
        assert!(!relocated.join("patina.db").exists());
    }

    #[test]
    fn resident_settings_commit_and_compensate_with_the_real_database() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let pool = open_database(&dir.path().join("patina.db")).await.unwrap();
            let prefs = Preferences::new(pool.clone(), Locale::EnUs);
            let initial = prefs.preferences().await.unwrap();
            assert!(!initial.desktop.launch_at_login);
            let mut edited = initial.clone();
            edited.desktop.launch_at_login = !initial.desktop.launch_at_login;
            edited.desktop.show_tray_icon = !initial.desktop.show_tray_icon;
            let registered = Cell::new(initial.desktop.launch_at_login);
            let visible = Cell::new(initial.desktop);
            let login = |value| Ok(registered.replace(value));
            let visibility = |value| {
                visible.set(value);
                Ok(())
            };
            let commit = |old, next| prefs.save_preferences(old, next);

            let saved = save(
                initial.desktop,
                initial.desktop,
                edited.desktop,
                login,
                visibility,
                commit(initial.clone(), edited.clone()),
            )
            .await
            .unwrap();
            assert_eq!(saved, edited.desktop);
            assert_eq!(visible.get(), saved);
            assert_eq!(registered.get(), saved.launch_at_login);
            assert_eq!(prefs.preferences().await.unwrap().desktop, saved);

            let result = save(
                saved,
                initial.desktop,
                edited.desktop,
                |_| panic!("stale input applied"),
                |_| panic!("stale input applied"),
                async { panic!("stale input persisted") },
            )
            .await;
            assert!(matches!(result, Err(RequestError::Conflict(_))));

            // A second writer changed these preferences after the window took its snapshot.
            let mut competing = edited.clone();
            competing.desktop.start_minimized = !edited.desktop.start_minimized;
            commit(edited.clone(), competing.clone()).await.unwrap();
            let mut retry = initial.clone();
            retry.desktop.start_minimized = competing.desktop.start_minimized;
            let result = save(
                saved,
                edited.desktop,
                retry.desktop,
                login,
                visibility,
                commit(edited, retry),
            )
            .await;
            assert!(matches!(result, Err(RequestError::Conflict(_))));
            assert_eq!(visible.get(), saved);
            assert_eq!(registered.get(), saved.launch_at_login);
            assert_eq!(
                prefs.preferences().await.unwrap().desktop,
                competing.desktop
            );
            pool.close().await;
        });
    }

    #[test]
    fn tray_failure_restores_login_and_reports_a_failed_compensation() {
        let current = DesktopBehaviorSettings::default();
        let edited = DesktopBehaviorSettings {
            launch_at_login: !current.launch_at_login,
            ..current
        };
        let registered = Cell::new(current.launch_at_login);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let result = runtime.block_on(save(
            current,
            current,
            edited,
            |value| Ok(registered.replace(value)),
            |value| {
                Err(io::Error::other(if value == edited {
                    "apply failed"
                } else {
                    "restore failed"
                }))
            },
            async { panic!("must not persist when making the tray visible fails") },
        ));
        assert_eq!(registered.get(), current.launch_at_login);
        assert!(
            matches!(result, Err(RequestError::Rejected(message)) if message.contains("apply failed") && message.contains("restore failed"))
        );
    }
}

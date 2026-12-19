use crate::Action;
use patina_plugin_host::{Host, Manifest, OFFICIAL_PUBLISHER};
use std::{
    env, fs, io,
    io::Read,
    path::{Path, PathBuf},
    thread,
};

fn session() -> Option<PathBuf> {
    env::var_os("PATINA_DEV_SESSION").map(PathBuf::from)
}

pub(super) fn install_staged(host: &mut Host, manifest: &Manifest, locale: &str) {
    if let Some(session) = session()
        && let Err(error) =
            install_from_session(&session, host, manifest, OFFICIAL_PUBLISHER, locale)
    {
        eprintln!("Install development plugin {}: {error}", manifest.id);
    }
}

fn install_from_session(
    session: &Path,
    host: &mut Host,
    manifest: &Manifest,
    publisher: &str,
    locale: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let id = &manifest.id;
    let staged = session.join(format!("{id}.zip"));
    let pending = session.join(format!("{id}.installing.zip"));
    if staged.try_exists()? {
        fs::rename(&staged, &pending)?;
    } else if !pending.try_exists()? {
        return Ok(());
    }
    let preview = host.inspect(&pending)?;
    if preview.manifest.id != *id || preview.publisher != publisher {
        return Err("Staged plugin has a different identity or publisher".into());
    }
    if !preview
        .manifest
        .capabilities
        .iter()
        .all(|capability| manifest.capabilities.contains(capability))
    {
        return Err("Use the plugin store to approve additional capabilities".into());
    }
    host.install(&pending, &preview, locale)?;
    fs::remove_file(pending)?;
    Ok(())
}

pub(super) fn start(
    sender: &async_channel::Sender<Action>,
    actions: &async_channel::Receiver<Action>,
) -> io::Result<bool> {
    if session().is_none() {
        return Ok(false);
    }
    let previous = patina_ui::preview::PreviewWindows::load().unwrap_or_else(|error| {
        eprintln!("Read preview windows: {error}");
        Some(Default::default())
    });
    let mut tray_only = false;
    if let Some(previous) = previous {
        // Only CLI window requests have been queued at this point.
        while actions.try_recv().is_ok() {}
        tray_only = previous.main.is_none() && !previous.mini;
        if let Some(main) = previous.main {
            sender
                .try_send(Action::RestorePreview(main))
                .map_err(io::Error::other)?;
        }
        if previous.mini {
            sender
                .try_send(Action::RestoreMini {
                    foreground_input: previous.mini_foreground_input,
                })
                .map_err(io::Error::other)?;
        }
    }
    {
        let sender = sender.clone();
        thread::Builder::new()
            .name("dev-launcher".into())
            .spawn(move || {
                let _ = io::stdin().read(&mut [0]);
                let _ = sender.try_send(Action::Exit);
            })?;
    }
    Ok(tray_only)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundled_tools;

    #[test]
    fn staged_install_checks_identity_and_consumes_request()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let runtime = tokio::runtime::Runtime::new()?;
        let pool = runtime.block_on(patina_activity::open_database(&root.join("tracker.db")))?;
        let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
        let mut host = Host::open(root.join("tools"))?;
        bundled_tools::configure(&mut host, &storage)?;
        let key = ring::signature::Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
            .unwrap();
        let key = ring::signature::Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
        let mut focus = bundled_tools::package("patina.focus")?;
        focus.sign(&key)?;
        let staged = root.join("patina.focus.zip");
        bundled_tools::package("patina.reminders")?.write_zip(fs::File::create(&staged)?)?;
        let install = |host: &mut Host| {
            install_from_session(root, host, &focus.manifest, &focus.publisher, "zh-CN")
        };
        assert!(install(&mut host).is_err());
        assert!(host.list().is_empty());

        host.seed(focus.clone(), "zh-CN")?;
        let mut update = focus.clone();
        update.manifest.version = "1.2.3".into();
        update.sign(&key)?;
        update.write_zip(fs::File::create(&staged)?)?;
        install(&mut host)?;
        let installed = host.bound_installation("patina.focus").unwrap();
        assert_eq!(installed.manifest.version, "1.2.3");
        host.uninstall("patina.focus", &installed.generation)?;
        install(&mut host)?;
        assert!(host.list().is_empty());
        Ok(())
    }
}

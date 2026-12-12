#![cfg(all(windows, feature = "native-runtime", debug_assertions))]

use patina_updater::{BackgroundWindows, Config, Phase, Request, Service, Target, Transport};
use std::{
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

struct Feed {
    fetch: mpsc::Sender<String>,
    proceed: Mutex<mpsc::Receiver<()>>,
}

impl Transport for Feed {
    fn get(
        &self,
        url: &str,
        _: u64,
        output: &mut dyn Write,
        progress: &mut dyn FnMut(u64),
    ) -> patina_updater::Result<()> {
        let file = match url {
            "https://fixture.invalid/manifest" => "manifest.json",
            "https://fixture.invalid/setup.exe" => "payload.bin",
            _ => return Err(format!("Unexpected URL {url}")),
        };
        self.fetch.send(file.into()).unwrap();
        self.proceed
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let bytes = fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/feed")
                .join(file),
        )
        .unwrap();
        output.write_all(&bytes).unwrap();
        progress(bytes.len() as u64);
        Ok(())
    }
}

#[test]
fn manual_review_joins_the_check_and_hands_off_only_one_download() {
    for daily_first in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let (fetch, fetched) = mpsc::channel();
        let (proceed, gate) = mpsc::channel();
        let (changed, changes) = mpsc::channel();
        let config: Config =
            serde_json::from_slice(include_bytes!("fixtures/feed/config.json")).unwrap();
        let service = Service::new(
            "0.1.0",
            Target::X64,
            config,
            root.path().into(),
            Arc::new(Feed {
                fetch,
                proceed: Mutex::new(gate),
            }),
        )
        .unwrap()
        .on_change(move || {
            let _ = changed.send(());
        });
        let wait = || changes.recv_timeout(Duration::from_secs(5)).unwrap();
        service.set_automatic(true);
        wait();
        if daily_first {
            service.check_when_due();
        } else {
            service.request(Request::Check).unwrap();
        }
        wait();
        assert_eq!(
            fetched.recv_timeout(Duration::from_secs(5)).unwrap(),
            "manifest.json"
        );
        assert_eq!(
            service.request(Request::Check).unwrap().phase,
            Phase::Checking
        );
        proceed.send(()).unwrap();
        wait();
        assert_eq!(service.snapshot().phase, Phase::Available);
        assert_eq!(
            service.request(Request::Check).unwrap().phase,
            Phase::Available
        );
        service.set_automatic(false);
        wait();
        service.resume_background_download();
        assert_eq!(service.snapshot().phase, Phase::Available);
        service.set_automatic(true);
        wait();
        assert_eq!(service.snapshot().phase, Phase::Available);
        service.resume_background_download();
        wait();
        assert_eq!(
            fetched.recv_timeout(Duration::from_secs(5)).unwrap(),
            "payload.bin"
        );
        assert_eq!(
            service.request(Request::Check).unwrap().phase,
            Phase::Downloading
        );
        service.resume_background_download();
        proceed.send(()).unwrap();
        wait();
        assert_eq!(service.request(Request::Check).unwrap().phase, Phase::Ready);
        assert_eq!(
            service.request(Request::Download).unwrap().phase,
            Phase::Ready
        );
        assert!(fetched.try_recv().is_err());
        fs::write(root.path().join("patina-installation"), b"fixture").unwrap();
        let exe = root.path().join("patina.exe");
        let windows = BackgroundWindows::Main {
            mini_expanded: None,
        };
        assert!(
            !service
                .begin_background_install(&exe, windows, || false)
                .unwrap()
        );
        assert_eq!(service.snapshot().phase, Phase::Ready);
        service.set_automatic(false);
        assert!(
            service
                .begin_background_install(&exe, windows, || panic!("automatic updates are off"))
                .is_err()
        );
    }
}

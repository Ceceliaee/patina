//! The resident process owns both the opt-in and the sole database writer.
mod registration;
pub use registration::remove_cli_registration;

use crate::window_process::Event;
use patina_cli_protocol::{self as wire, Error, Message, Reply, Request, pipe::Endpoint};
use registration::Registration;
use std::{
    cell::{Cell, OnceCell, RefCell},
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::windows::named_pipe::NamedPipeServer,
    sync::{Semaphore, oneshot},
    task::JoinHandle,
    time::timeout,
};

type Events = async_channel::Sender<Event>;

#[test]
fn opt_in_fails_closed_and_rejects_revoked_generations() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let service = Service::new(dir.path());
        let (events, _) = async_channel::unbounded();
        service.start(events);
        assert!(!service.enabled());
        let exe = std::env::current_exe().unwrap();
        let endpoint = Endpoint::new(exe.parent().unwrap(), dir.path()).unwrap();
        let held = endpoint.listen(true).unwrap();
        assert!(service.change(true).is_err());
        assert!(!service.enabled());
        drop(held);
        let marker = dir.path().join("cli.enabled");
        std::fs::create_dir(&marker).unwrap();
        assert!(service.change(true).is_err());
        assert!(!service.enabled());
        std::fs::remove_dir(&marker).unwrap();
        service.change(true).unwrap();
        let old = service.generation.get();
        assert!(service.accepts(old));
        service.change(false).unwrap();
        tokio::task::yield_now().await;
        assert!(!service.accepts(old));
        assert!(!marker.exists());
        service.change(true).unwrap();
        assert!(!service.accepts(old));
        service.change(false).unwrap();
    });
}

pub(super) struct Call {
    pub generation: u64,
    pub request: Request,
    pub result: oneshot::Sender<Reply>,
}

pub(super) struct Service {
    pub profile: String,
    root: PathBuf,
    registration: Registration,
    events: OnceCell<Events>,
    generation: Cell<u64>,
    listener: RefCell<Option<JoinHandle<()>>>,
}

impl Service {
    pub fn new(root: &Path) -> Self {
        Self {
            profile: crate::profile_digest(root),
            root: root.to_owned(),
            registration: Registration::new(root),
            events: OnceCell::new(),
            generation: Cell::new(0),
            listener: RefCell::new(None),
        }
    }
    pub fn start(&self, events: Events) {
        let _ = self.events.set(events);
        if self.registration.enabled(&self.profile).unwrap_or(false)
            && let Err(e) = self.change(true)
        {
            eprintln!("CLI unavailable. Check installation and re-enable in Settings: {e}");
        }
    }
    pub fn enabled(&self) -> bool {
        self.listener
            .borrow()
            .as_ref()
            .is_some_and(|task| !task.is_finished())
    }
    pub fn accepts(&self, generation: u64) -> bool {
        self.generation.get() == generation && self.enabled()
    }
    pub fn change(&self, enabled: bool) -> io::Result<()> {
        let next = self.generation.get().wrapping_add(1);
        let prepared = if enabled {
            let exe = std::env::current_exe()?;
            let endpoint = Endpoint::new(exe.parent().ok_or(io::ErrorKind::NotFound)?, &self.root)?;
            let first = endpoint.listen(true)?;
            Some((
                endpoint,
                first,
                self.events
                    .get()
                    .ok_or(io::ErrorKind::NotConnected)?
                    .clone(),
            ))
        } else {
            None
        };
        self.registration.save(&self.profile, enabled)?;
        self.stop();
        self.generation.set(next);
        if let Some((endpoint, first, events)) = prepared {
            self.listener
                .replace(Some(tokio::spawn(listen(endpoint, first, events, next))));
        }
        Ok(())
    }
    pub fn stop(&self) {
        if let Some(task) = self.listener.take() {
            task.abort();
        }
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn listen(endpoint: Endpoint, mut pipe: NamedPipeServer, events: Events, generation: u64) {
    let connections = Arc::new(Semaphore::new(16));
    loop {
        let Ok(permit) = connections.clone().acquire_owned().await else {
            break;
        };
        if pipe.connect().await.is_err() {
            if pipe.disconnect().is_err() {
                break;
            }
            continue;
        }
        let Ok(next) = endpoint.listen(false) else {
            break;
        };
        let events = events.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let reply = match timeout(
                Duration::from_secs(5),
                wire::read::<Message>(&mut pipe, wire::MAX_REQUEST),
            )
            .await
            {
                Ok(Ok(msg)) if msg.protocol == wire::VERSION => {
                    let (result, answer) = oneshot::channel();
                    if events
                        .try_send(Event::Cli(Call {
                            generation,
                            request: msg.request,
                            result,
                        }))
                        .is_err()
                    {
                        return;
                    }
                    let Ok(reply) = answer.await else { return };
                    reply
                }
                Ok(Ok(_)) => Reply::fail(Error::Incompatible),
                _ => Reply::fail(Error::InvalidInput),
            };
            let Ok(mut bytes) = serde_json::to_vec(&reply) else {
                return;
            };
            if bytes.len() > wire::MAX_RESPONSE {
                bytes = serde_json::to_vec(&Reply::fail(Error::TooLarge)).unwrap();
            }
            let _ = timeout(Duration::from_secs(5), wire::write(&mut pipe, &bytes)).await;
        });
        pipe = next;
    }
}

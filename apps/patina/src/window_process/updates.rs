use super::{Action, Event, ToWindow, WindowProcess, foreground_belongs_to};
use async_executor::{LocalExecutor, Task};
use patina_updater::{BackgroundWindows, Phase, Service};
use std::{path::PathBuf, time::Duration};

type Events = async_channel::Sender<Event>;
type Inbox = async_channel::Receiver<Event>;

fn schedule(
    executor: &LocalExecutor<'_>,
    events: &Events,
    delay: Duration,
    event: Event,
) -> Task<()> {
    let events = events.clone();
    executor.spawn(async move {
        tokio::time::sleep(delay).await;
        let _ = events.send(event).await;
    })
}

pub(super) struct Updates {
    check: Task<()>,
    inspection: Option<Task<()>>,
    installed_exe: Option<PathBuf>,
    awaiting_download: bool,
    awaiting_install: bool,
    inspected: Option<(u64, u64)>,
}

impl Updates {
    pub(super) fn new(executor: &LocalExecutor<'_>, events: &Events, updater: &Service) -> Self {
        let installed_exe = std::env::current_exe().ok().filter(|exe| {
            !cfg!(feature = "local-fix")
                && patina_updater::Service::installation_directory(exe).is_some()
        });
        updater.set_background_install_supported(installed_exe.is_some());
        Self {
            check: schedule(
                executor,
                events,
                Duration::from_millis(3500),
                Event::Action(Action::CheckUpdates),
            ),
            inspection: None,
            installed_exe,
            awaiting_download: false,
            awaiting_install: false,
            inspected: None,
        }
    }
    pub(super) fn check(
        &mut self,
        executor: &LocalExecutor<'_>,
        events: &Events,
        updater: &Service,
    ) {
        self.check = schedule(
            executor,
            events,
            updater.check_when_due(),
            Event::Action(Action::CheckUpdates),
        );
    }
    pub(super) fn changed(&mut self, updater: &Service, worker: Option<&WindowProcess>) {
        let snapshot = updater.snapshot();
        self.awaiting_download =
            snapshot.can_update_automatically() && snapshot.phase == Phase::Available;
        self.awaiting_install = self.installed_exe.is_some()
            && snapshot.can_update_automatically()
            && snapshot.phase == Phase::Ready;
        if let Some(w) = worker {
            let _ = w.tx.send(ToWindow::UpdateChanged(Box::new(snapshot)));
        }
    }
    pub(super) fn cancel_inspection(&mut self) {
        self.inspected = None;
    }
    pub(super) fn take_inspection(&mut self, id: u64, serial: u64) -> bool {
        self.inspected.take() == Some((id, serial))
    }
    pub(super) fn inspect(
        &mut self,
        updater: &Service,
        worker: Option<&WindowProcess>,
        inbox: &Inbox,
    ) -> Option<BackgroundWindows> {
        self.inspection = None;
        self.inspected = None;
        if foreground_belongs_to(worker.map(|w| w.child.id())) {
            return None;
        }
        if self.awaiting_download && inbox.is_empty() {
            updater.resume_background_download();
        } else if self.awaiting_install {
            let Some(w) = worker else {
                return Some(BackgroundWindows::Tray);
            };
            if w.tx.send(ToWindow::InspectBackgroundWindows).is_ok() {
                self.inspected = Some((w.generation, w.serial));
            }
        }
        None
    }
    pub(super) async fn install(
        &mut self,
        updater: &Service,
        state: BackgroundWindows,
        worker: Option<&WindowProcess>,
        inbox: &Inbox,
    ) -> bool {
        if !self.awaiting_install || !inbox.is_empty() {
            return false;
        }
        let Some(exe) = self.installed_exe.clone() else {
            return false;
        };
        // A scheduled inspection must not veto a long signature check.
        self.inspection = None;
        let updater = updater.clone();
        let queued = inbox.clone();
        let ui_pid = worker.map(|w| w.child.id());
        blocking::unblock(move || {
            updater.begin_background_install(&exe, state, || {
                queued.is_empty() && !foreground_belongs_to(ui_pid)
            })
        })
        .await
        .unwrap_or_else(|error| {
            self.awaiting_install = false;
            eprintln!("start automatic update: {error}");
            false
        })
    }
    pub(super) fn reschedule(
        &mut self,
        executor: &LocalExecutor<'_>,
        events: &Events,
        worker: Option<&WindowProcess>,
    ) {
        if (self.awaiting_download || self.awaiting_install)
            && !worker.is_some_and(|w| w.main_active)
        {
            self.inspection.get_or_insert_with(|| {
                schedule(
                    executor,
                    events,
                    Duration::from_secs(2),
                    Event::InspectUpdate,
                )
            });
        } else {
            self.inspection = None;
            self.cancel_inspection();
        }
    }
}

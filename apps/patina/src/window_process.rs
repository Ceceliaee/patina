mod pending;
mod updates;

use crate::Action;
use crate::requests::{DesktopRequests, Dispatch, ExitAction, WindowCaller};
use patina_activity::RecordingControl;
use std::{
    io,
    os::windows::{
        io::{AsRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use patina_desktop_protocol::{
    FromWindow, MainNavigation, MainTarget, Target, ToWindow, WIRE_VERSION, handshake,
    read_messages, writer,
};

pub(super) enum Event {
    Cli(crate::cli::Call),
    ClassificationChanged,
    Action(Action),
    InspectUpdate,
    Message(u64, FromWindow),
    Disconnected(u64),
}

impl Event {
    fn stale_for(&self, current: Option<(u64, u64)>) -> bool {
        match self {
            Self::Message(id, FromWindow::Idle(serial)) => current != Some((*id, *serial)),
            Self::Message(id, _) | Self::Disconnected(id) => {
                current.is_none_or(|(generation, _)| *id != generation)
            }
            _ => false,
        }
    }
}

#[test]
fn late_idle_or_disconnect_cannot_retire_a_reopened_window() {
    let current = Some((2, 3));
    assert!(Event::Disconnected(1).stale_for(current));
    assert!(Event::Message(1, FromWindow::MainClosed).stale_for(current));
    assert!(Event::Message(2, FromWindow::Idle(2)).stale_for(current));
    assert!(!Event::Message(2, FromWindow::Idle(3)).stale_for(current));
    assert!(!Event::Disconnected(2).stale_for(current));
    assert!(Event::Disconnected(2).stale_for(None));
    assert!(!Event::Action(Action::Today).stale_for(None));
}

fn foreground_belongs_to(ui_pid: Option<u32>) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
    };
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() || unsafe { IsIconic(hwnd).as_bool() } {
        return false;
    }
    let mut foreground = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut foreground)) };
    Some(foreground) == ui_pid
}

struct WindowProcess {
    main_hwnd: Option<usize>,
    main_active: bool,
    child: Child,
    _job: OwnedHandle,
    generation: u64,
    serial: u64,
    tx: mpsc::Sender<ToWindow>,
}

impl WindowProcess {
    fn start(
        generation: u64,
        preferences: &patina_activity::AppPreferences,
        events: async_channel::Sender<Event>,
    ) -> io::Result<Self> {
        let job =
            patina_windows_integration::windows::job::kill_on_close().map_err(io::Error::other)?;
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args([
                "--role",
                "Patina UI",
                WIRE_VERSION,
                preferences.locale.tag(),
                preferences.theme.tag(),
            ])
            .args(&preferences.schemes)
            .arg(preferences.window_scale.to_string())
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = patina_windows_integration::windows::process::spawn(&mut command)?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let setup = (|| {
            use windows::Win32::{
                Foundation::HANDLE, System::JobObjects::AssignProcessToJobObject,
            };
            unsafe {
                AssignProcessToJobObject(
                    HANDLE(job.as_raw_handle()),
                    HANDLE(child.as_raw_handle()),
                )?;
            }

            let tx = writer(stdin)?;
            thread::Builder::new()
                .name("window-pipe-read".into())
                .spawn(move || {
                    if let Err(e) = handshake(stdout).and_then(|reader| {
                        read_messages(reader, |msg| {
                            events
                                .send_blocking(Event::Message(generation, msg))
                                .is_ok()
                        })
                    }) {
                        eprintln!("read window process: {e}");
                    }
                    let _ = events.send_blocking(Event::Disconnected(generation));
                })?;
            Ok::<_, io::Error>(tx)
        })();
        match setup {
            Ok(tx) => Ok(Self {
                child,
                _job: job,
                generation,
                serial: 0,
                main_hwnd: None,
                main_active: false,
                tx,
            }),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }
    fn open(
        &mut self,
        target: Target,
        navigation: MainNavigation,
        mini: Option<&patina_desktop_protocol::MiniPreferences>,
        recorder: &RecordingControl,
        revision: u64,
    ) -> io::Result<()> {
        if self.child.try_wait()?.is_some() {
            return Err(io::Error::other("window process has exited"));
        }
        let may_activate = match target {
            Target::Main(MainTarget::Minimized) => false,
            Target::Main(MainTarget::RestorePreview(saved)) => {
                !saved.minimized && saved.foreground_input.is_some()
            }
            Target::RestoreMini { foreground_input } => foreground_input.is_some(),
            _ => matches!(target, Target::Main(_) | Target::Mini { focus: true }),
        };
        if may_activate {
            // Forward the foreground permission granted by a user's tray action.
            let _ = unsafe {
                windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(self.child.id())
            };
        }
        self.serial += 1;
        self.tx
            .send(ToWindow::Open {
                host_pid: std::process::id(),
                serial: self.serial,
                revision,
                target,
                navigation,
                mini: mini.cloned().map(Box::new),
                activity: recorder.current_activity(),
                paused: recorder.paused(),
            })
            .map_err(|_| io::Error::other("window pipe closed"))
    }
}

impl Drop for WindowProcess {
    fn drop(&mut self) {
        let _ = self.tx.send(ToWindow::Exit);
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Windows {
    worker: Option<WindowProcess>,
    generation: u64,
    open: Arc<AtomicBool>,
    revision: Arc<AtomicU64>,
}
impl Windows {
    fn retire(&mut self) {
        self.worker = None;
        self.open.store(false, Ordering::Release);
    }
    async fn show(
        &mut self,
        target: Target,
        navigation: MainNavigation,
        requests: &DesktopRequests,
        events: &async_channel::Sender<Event>,
    ) {
        let recorder = &requests.recording;
        let mini = if matches!(
            target,
            Target::Mini { .. } | Target::RestoreMini { .. } | Target::BackgroundMini { .. }
        ) {
            match requests.preferences.mini().await {
                Ok(prefs) => Some(prefs),
                Err(error) => {
                    eprintln!("read Mini placement: {error}");
                    return;
                }
            }
        } else {
            None
        };
        if let Some(w) = self.worker.as_mut()
            && w.open(
                target,
                navigation,
                mini.as_ref(),
                recorder,
                self.revision.load(Ordering::Acquire),
            )
            .is_ok()
        {
            return;
        }
        drop(self.worker.take());
        self.generation += 1;
        self.open.store(true, Ordering::Release);
        match requests
            .preferences
            .preferences()
            .await
            .map_err(io::Error::other)
            .and_then(|preferences| {
                WindowProcess::start(self.generation, &preferences, events.clone())
            })
            .and_then(|mut w| {
                w.open(
                    target,
                    navigation,
                    mini.as_ref(),
                    recorder,
                    self.revision.load(Ordering::Acquire),
                )?;
                Ok(w)
            }) {
            Ok(w) => {
                self.worker = Some(w);
                self.open.store(true, Ordering::Release);
            }
            Err(e) => {
                self.open.store(false, Ordering::Release);
                eprintln!("start window process: {e}");
                if matches!(target, Target::Notice { .. }) {
                    let _ = requests
                        .tools
                        .request(
                            patina_desktop_protocol::tools::ToolRequest::DisplayFailed,
                            requests.preferences.locale().tag(),
                        )
                        .await;
                }
            }
        }
    }
}
/// The last-window notification only retires the process if it has handled the latest open request.
pub(super) async fn serve(
    executor: &async_executor::LocalExecutor<'_>,
    actions: async_channel::Receiver<Action>,
    windows_open: Arc<AtomicBool>,
    revision: Arc<AtomicU64>,
    requests: DesktopRequests,
) -> ExitAction {
    let requests = Rc::new(requests);
    let recorder = &requests.recording;
    let tray = &requests.tray;
    let tools = &requests.tools;
    let mut exit = ExitAction::Quit;
    let (events, inbox) = async_channel::unbounded();
    requests.cli.start(events.clone());
    let mut updates = updates::Updates::new(executor, &events, &requests.updater);
    let tray_events = events.clone();
    executor
        .spawn(async move {
            while let Ok(action) = actions.recv().await {
                if tray_events.send(Event::Action(action)).await.is_err() {
                    break;
                }
            }
        })
        .detach();
    {
        let mut saved_navigation = requests
            .preferences
            .main_navigation()
            .await
            .inspect_err(|error| {
                eprintln!("read main window navigation: {error}");
            })
            .ok();
        let mut navigation = saved_navigation.unwrap_or_default();
        let mut windows = Windows {
            worker: None,
            generation: 0,
            open: windows_open,
            revision,
        };
        let mut active = pending::Requests::default();
        while let Ok(event) = inbox.recv().await {
            if event.stale_for(windows.worker.as_ref().map(|w| (w.generation, w.serial))) {
                continue;
            }
            let mut background = None;
            let target = match event {
                Event::Action(Action::Exit) => break,
                Event::Cli(call) => {
                    active.cli(executor, &requests, &events, call).await;
                    None
                }
                Event::ClassificationChanged => {
                    if let Some(w) = &windows.worker {
                        let _ = w.tx.send(ToWindow::ClassificationChanged);
                    }
                    None
                }
                Event::InspectUpdate => {
                    background =
                        updates.inspect(&requests.updater, windows.worker.as_ref(), &inbox);
                    None
                }
                Event::Action(Action::CheckUpdates) => {
                    updates.check(executor, &events, &requests.updater);
                    None
                }
                Event::Action(Action::UpdateChanged) => {
                    updates.changed(&requests.updater, windows.worker.as_ref());
                    None
                }
                Event::Action(Action::ReconcileLogin) => {
                    if let Err(error) = requests
                        .login
                        .reconcile(tray.behavior.get().launch_at_login)
                    {
                        eprintln!("check login registration: {error}");
                    }
                    None
                }
                Event::Action(Action::Main) => Some(Target::Main(MainTarget::Resume)),
                Event::Action(Action::BackgroundMain) => Some(Target::Main(MainTarget::Minimized)),
                Event::Action(Action::RestorePreview(saved)) => {
                    Some(Target::Main(MainTarget::RestorePreview(saved)))
                }
                Event::Action(Action::Today) => Some(Target::Main(MainTarget::Today)),
                Event::Action(Action::ToolNotice { dialog }) => Some(Target::Notice { dialog }),
                Event::Action(Action::WakeTools) => {
                    tools.wake();
                    None
                }
                Event::Action(Action::ToolChanged { background }) => {
                    if let Some(w) = &windows.worker {
                        let _ = w.tx.send(ToWindow::ToolChanged { background });
                    }
                    None
                }
                Event::Action(Action::Mini { focus }) => Some(Target::Mini { focus }),
                Event::Action(Action::BackgroundMini { expanded }) => {
                    Some(Target::BackgroundMini { expanded })
                }
                Event::Action(Action::RestoreMini { foreground_input }) => {
                    Some(Target::RestoreMini { foreground_input })
                }
                Event::Action(action @ (Action::Refresh | Action::SetPaused(_))) => {
                    if let Action::SetPaused(paused) = action
                        && let Err(e) = recorder.set_paused(paused).await
                    {
                        eprintln!("tracking: {e}");
                    }
                    if let Err(e) = tray.update_recording(recorder.paused()) {
                        eprintln!("tray recording state: {e}");
                    }
                    if let Some(w) = &windows.worker {
                        let _ = w.tx.send(ToWindow::Changed {
                            revision: windows.revision.load(Ordering::Acquire),
                            activity: recorder.current_activity(),
                            paused: recorder.paused(),
                        });
                    }
                    None
                }
                Event::Message(id, msg) => {
                    let current = windows.worker.as_mut().unwrap();
                    match msg {
                        FromWindow::BackgroundWindows(serial, state) => {
                            if updates.take_inspection(id, serial) && current.serial == serial {
                                background = Some(state);
                            }
                            None
                        }
                        FromWindow::Open(target) => Some(target),
                        FromWindow::WindowScale(percent) => {
                            if let Err(error) =
                                requests.preferences.save_window_scale(percent).await
                            {
                                eprintln!("save main window scale: {error}");
                            }
                            None
                        }
                        FromWindow::Navigation(current) => {
                            navigation = current;
                            if saved_navigation != Some(current) {
                                match requests.preferences.save_main_navigation(current).await {
                                    Ok(()) => saved_navigation = Some(current),
                                    Err(error) => eprintln!("save main window navigation: {error}"),
                                }
                            }
                            None
                        }
                        FromWindow::MainOpened(hwnd) => {
                            current.main_hwnd = hwnd;
                            let _ = current.tx.send(ToWindow::UpdateChanged(Box::new(
                                requests.updater.snapshot(),
                            )));
                            if let Err(e) = tray.main_opened() {
                                eprintln!("apply tray visibility: {e}");
                            }
                            None
                        }
                        FromWindow::MainClosed => {
                            current.main_hwnd = None;
                            current.main_active = false;
                            if !tray.behavior.get().should_keep_running_in_background() {
                                break;
                            }
                            None
                        }
                        FromWindow::MainActive(active) => {
                            current.main_active = active;
                            updates.cancel_inspection();
                            None
                        }
                        FromWindow::Idle(_) => {
                            windows.retire();
                            requests.storage.release_idle_database_pages();
                            None
                        }
                        FromWindow::Request(request_id, request) => {
                            match active
                                .window(executor, &requests, current, request_id, *request)
                                .await
                            {
                                pending::Outcome::Scheduled => None,
                                pending::Outcome::Handled => continue,
                                pending::Outcome::Exit(next) => {
                                    exit = next;
                                    break;
                                }
                            }
                        }
                    }
                }
                Event::Disconnected(_) => {
                    windows.retire();
                    None
                }
            };
            if let Some(state) = background
                && active.idle()
                && updates
                    .install(&requests.updater, state, windows.worker.as_ref(), &inbox)
                    .await
            {
                break;
            }
            updates.reschedule(executor, &events, windows.worker.as_ref());
            if let Some(target) = target {
                windows.show(target, navigation, &requests, &events).await;
            }
        }
        #[cfg(debug_assertions)]
        if let Err(error) = patina_ui::preview::PreviewWindows::default().save() {
            eprintln!("Save background preview state: {error}");
        }
        // A live UI writes its window placements before exiting.
        windows.retire();
        requests.cli.stop();
        active.drain().await;
    }
    exit
}

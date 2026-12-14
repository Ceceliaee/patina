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
    let schedule = |delay, event| {
        let events = events.clone();
        executor.spawn(async move {
            tokio::time::sleep(delay).await;
            let _ = events.send(event).await;
        })
    };
    let next_check = |delay| schedule(delay, Event::Action(Action::CheckUpdates));
    let mut _update_timer = next_check(Duration::from_millis(3500));
    let mut install_timer = None;
    let installed_exe = std::env::current_exe().ok().filter(|exe| {
        !cfg!(feature = "local-fix")
            && patina_updater::Service::installation_directory(exe).is_some()
    });
    requests
        .updater
        .set_background_install_supported(installed_exe.is_some());
    let mut awaiting_download = false;
    let mut awaiting_install = false;
    let mut inspected = None;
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
        let mut worker: Option<WindowProcess> = None;
        let mut generation = 0;
        let mut active: Vec<async_executor::Task<()>> = Vec::new();
        while let Ok(event) = inbox.recv().await {
            let mut background = None;
            let target = match event {
                Event::Action(Action::Exit) => break,
                Event::Cli(call) => {
                    use patina_cli_protocol::{Error, Reply, Request};
                    active.retain(|task| !task.is_finished());
                    if !requests.cli.accepts(call.generation) || call.result.is_closed() {
                        let _ = call.result.send(Reply::fail(Error::Unavailable));
                    } else if active.len() >= patina_desktop_protocol::MAX_PENDING {
                        let _ = call.result.send(Reply::fail(Error::Busy));
                    } else if matches!(call.request, Request::Pause | Request::Resume) {
                        let _ = call.result.send(requests.handle_cli(call.request).await);
                    } else {
                        let requests = Rc::clone(&requests);
                        let notify =
                            matches!(call.request, Request::Apply { .. }).then(|| events.clone());
                        active.push(executor.spawn(async move {
                            let reply = requests.handle_cli(call.request).await;
                            if let Some(events) = notify
                                && reply.data["changes_history"] == true
                            {
                                let _ = events.try_send(Event::ClassificationChanged);
                            }
                            let _ = call.result.send(reply);
                        }));
                    }
                    None
                }
                Event::ClassificationChanged => {
                    if let Some(w) = &worker {
                        let _ = w.tx.send(ToWindow::ClassificationChanged);
                    }
                    None
                }
                Event::InspectUpdate => {
                    install_timer = None;
                    if foreground_belongs_to(worker.as_ref().map(|w| w.child.id())) {
                        inspected = None;
                    } else if awaiting_download {
                        if inbox.is_empty() {
                            requests.updater.resume_background_download();
                        }
                    } else if awaiting_install {
                        if let Some(w) = &worker {
                            if w.tx.send(ToWindow::InspectBackgroundWindows).is_ok() {
                                inspected = Some((w.generation, w.serial));
                            }
                        } else {
                            background = Some(patina_updater::BackgroundWindows::Tray);
                        }
                    }
                    None
                }
                Event::Action(Action::CheckUpdates) => {
                    _update_timer = next_check(requests.updater.check_when_due());
                    None
                }
                Event::Action(Action::UpdateChanged) => {
                    let snapshot = requests.updater.snapshot();
                    awaiting_download =
                        snapshot.automatic && snapshot.phase == patina_updater::Phase::Available;
                    awaiting_install = installed_exe.is_some()
                        && snapshot.automatic
                        && snapshot.phase == patina_updater::Phase::Ready;
                    if let Some(w) = &worker {
                        let _ = w.tx.send(ToWindow::UpdateChanged(Box::new(snapshot)));
                    }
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
                    if let Some(w) = &worker {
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
                    if let Some(w) = &worker {
                        let _ = w.tx.send(ToWindow::Changed {
                            revision: revision.load(Ordering::Acquire),
                            activity: recorder.current_activity(),
                            paused: recorder.paused(),
                        });
                    }
                    None
                }
                Event::Message(id, msg) if worker.as_ref().is_some_and(|w| w.generation == id) => {
                    let current = worker.as_mut().unwrap();
                    match msg {
                        FromWindow::BackgroundWindows(serial, state) => {
                            if inspected.take() == Some((id, serial)) && current.serial == serial {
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
                            inspected = None;
                            None
                        }
                        FromWindow::Idle(serial) => {
                            if serial == current.serial {
                                windows_open.store(false, Ordering::Release);
                                worker = None;
                                requests.storage.release_idle_database_pages();
                            }
                            None
                        }
                        FromWindow::Request(request_id, request) => {
                            let tx = current.tx.clone();
                            let caller = WindowCaller {
                                main_hwnd: current.main_hwnd,
                                pid: current.child.id(),
                            };
                            if let Err(error) = caller.authorize(&request) {
                                let _ = tx.send(ToWindow::answer(request_id, Err(error)));
                                continue;
                            }
                            let dispatch = Dispatch::for_request(&request);
                            if dispatch != Dispatch::Parallel {
                                if matches!(dispatch, Dispatch::ReplaceDatabase | Dispatch::Install)
                                    || matches!(
                                        *request,
                                        patina_desktop_protocol::WindowRequest::SavePreferences(..)
                                    )
                                {
                                    for task in active.drain(..) {
                                        task.await;
                                    }
                                }
                                let result = requests.handle(*request).await;
                                let next = dispatch.exit_after(&result);
                                let _ = tx.send(ToWindow::answer(request_id, result));
                                if let Some(next) = next {
                                    exit = next;
                                    break;
                                }
                                continue;
                            }
                            active.retain(|task| !task.is_finished());
                            if active.len() >= patina_desktop_protocol::MAX_PENDING {
                                let _ = tx.send(ToWindow::Answer(
                                    request_id,
                                    Err(patina_desktop_protocol::RequestError::Busy),
                                ));
                                continue;
                            }
                            let requests = Rc::clone(&requests);
                            active.push(executor.spawn(async move {
                                let result = requests.handle(*request).await;
                                let _ = tx.send(ToWindow::answer(request_id, result));
                            }));
                            None
                        }
                    }
                }
                Event::Disconnected(id) => {
                    if worker.as_ref().is_some_and(|w| w.generation == id) {
                        worker = None;
                        windows_open.store(false, Ordering::Release);
                    }
                    None
                }
                Event::Message(_, _) => None,
            };
            if let Some(state) = background
                && awaiting_install
                && inbox.is_empty()
                && active.iter().all(|task| task.is_finished())
                && let Some(exe) = installed_exe.clone()
            {
                // A scheduled inspection is not a user action and must not veto a long signature check.
                install_timer = None;
                let updater = requests.updater.clone();
                let queued = inbox.clone();
                let ui_pid = worker.as_ref().map(|w| w.child.id());
                match blocking::unblock(move || {
                    updater.begin_background_install(&exe, state, || {
                        queued.is_empty() && !foreground_belongs_to(ui_pid)
                    })
                })
                .await
                {
                    Ok(true) => break,
                    Ok(false) => {}
                    Err(error) => {
                        awaiting_install = false;
                        eprintln!("start automatic update: {error}");
                    }
                }
            }
            if (awaiting_download || awaiting_install)
                && !worker.as_ref().is_some_and(|w| w.main_active)
            {
                if install_timer.is_none() {
                    install_timer = Some(schedule(Duration::from_secs(2), Event::InspectUpdate));
                }
            } else {
                install_timer = None;
                inspected = None;
            }
            if let Some(target) = target {
                let mini = if matches!(
                    target,
                    Target::Mini { .. }
                        | Target::RestoreMini { .. }
                        | Target::BackgroundMini { .. }
                ) {
                    match requests.preferences.mini().await {
                        Ok(prefs) => Some(prefs),
                        Err(error) => {
                            eprintln!("read Mini placement: {error}");
                            continue;
                        }
                    }
                } else {
                    None
                };
                if let Some(w) = worker.as_mut()
                    && w.open(
                        target,
                        navigation,
                        mini.as_ref(),
                        recorder,
                        revision.load(Ordering::Acquire),
                    )
                    .is_ok()
                {
                    continue;
                }
                drop(worker.take());
                generation += 1;
                windows_open.store(true, Ordering::Release);
                match requests
                    .preferences
                    .preferences()
                    .await
                    .map_err(io::Error::other)
                    .and_then(|preferences| {
                        WindowProcess::start(generation, &preferences, events.clone())
                    })
                    .and_then(|mut w| {
                        w.open(
                            target,
                            navigation,
                            mini.as_ref(),
                            recorder,
                            revision.load(Ordering::Acquire),
                        )?;
                        Ok(w)
                    }) {
                    Ok(w) => {
                        worker = Some(w);
                        windows_open.store(true, Ordering::Release);
                    }
                    Err(e) => {
                        windows_open.store(false, Ordering::Release);
                        eprintln!("start window process: {e}");
                        if matches!(target, Target::Notice { .. }) {
                            let _ = tools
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
        #[cfg(debug_assertions)]
        if let Err(error) = patina_ui::preview::PreviewWindows::default().save() {
            eprintln!("Save background preview state: {error}");
        }
        // A live UI writes its window placements before exiting.
        drop(worker);
        windows_open.store(false, Ordering::Release);
        requests.cli.stop();
        for task in active {
            task.await;
        }
    }
    exit
}

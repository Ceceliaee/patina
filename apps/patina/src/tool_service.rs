mod catalog;
pub(super) mod official;
#[cfg(test)]
mod update_tests;

use patina_desktop_protocol::{Reply, RequestError};
#[cfg(test)]
use patina_plugin_host::test_fixtures::open as open_fixture_host;
use patina_plugin_host::{Host, now_ms};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::{path::PathBuf, sync::mpsc, time::Duration};

use crate::plugin_account::Account;
use patina_desktop_protocol::tools::{PluginAccount, ToolRequest};

type ResultValue = Result<Reply, RequestError>;
type Job = (ToolRequest, String, async_channel::Sender<ResultValue>);
enum Message {
    Job(Box<Job>),
    Ownership(Vec<String>, Option<i64>, mpsc::Sender<()>),
    Checked(official::Checked),
    Prepared(Box<official::Prepared>),
    Wake,
    Stop,
}

fn install_error(error: patina_plugin_host::InstallError) -> RequestError {
    match error {
        patina_plugin_host::InstallError::StalePreview => RequestError::Conflict(error.to_string()),
        patina_plugin_host::InstallError::Rejected(message) => RequestError::Rejected(message),
    }
}

struct Accounts {
    client: std::sync::Mutex<Account>,
    // Reads must not wait for an outstanding HTTP request or expose the device token.
    cached: std::sync::Mutex<PluginAccount>,
}

impl Accounts {
    fn status(&self) -> PluginAccount {
        match self.client.try_lock() {
            Ok(client) => client.status(),
            Err(_) => self.cached.lock().unwrap().clone(),
        }
    }
}

#[derive(Clone)]
pub(super) struct ToolService {
    jobs: Arc<mpsc::SyncSender<Message>>,
    dirty: Arc<AtomicBool>,
    accounts: Arc<Accounts>,
}

pub(super) struct ToolWorker(Arc<mpsc::SyncSender<Message>>, std::thread::JoinHandle<()>);
impl ToolWorker {
    pub fn stop(self) -> std::io::Result<()> {
        let _ = self.0.send(Message::Stop);
        self.1
            .join()
            .map_err(|_| std::io::Error::other("Tool worker terminated unexpectedly"))
    }
}

impl ToolService {
    pub fn start(
        root: PathBuf,
        storage: patina_activity::NativeToolData,
        mut language: String,
        actions: async_channel::Sender<crate::Action>,
        usage_active: Arc<AtomicBool>,
    ) -> std::io::Result<(Self, ToolWorker)> {
        let (jobs, queue) = mpsc::sync_channel::<Message>(16);
        // Restore the local session before starting any paid timers. No HTTP on startup.
        let account = Account::open(&root, actions.clone());
        let status = account.status();
        let mut owned_plugins = status.authorized_plugins().to_vec();
        let mut ownership_deadline = account.ownership_deadline();
        let accounts = Arc::new(Accounts {
            cached: std::sync::Mutex::new(status),
            client: std::sync::Mutex::new(account),
        });
        let jobs = Arc::new(jobs);
        // The receiver must not keep its own channel alive after shutdown.
        let downloads = Arc::downgrade(&jobs);
        let dirty = Arc::new(AtomicBool::new(true));
        let wake = dirty.clone();
        let worker = std::thread::Builder::new()
            .name("patina-tools".into())
            .spawn(move || {
                let mut pending = crate::bundled_tools::PLUGINS.iter().collect::<Vec<_>>();
                let mut bind_pending =
                    |host: &mut Host, locale: &str, official: &official::Official| {
                        pending.retain(|hint| {
                            if let Err(error) =
                                crate::bundled_tools::start(host, &storage, hint, locale, official)
                            {
                                eprintln!("Resume plugin tasks: {error}");
                                true
                            } else {
                                false
                            }
                        });
                    };
                let open = |owned: &[String]| {
                    #[cfg(not(test))]
                    let mut host = Host::open(root.clone())?;
                    #[cfg(test)]
                    let mut host = open_fixture_host(root.clone())?;
                    crate::bundled_tools::configure(&mut host, &storage)?;
                    host.set_owned_plugins(owned);
                    Ok::<_, String>(host)
                };
                let mut host = open(&owned_plugins);
                let mut official = official::Official::open(&root);
                let mut events = crate::tool_events::ToolEvents::default();
                if let Ok(h) = host.as_mut() {
                    bind_pending(h, &language, &official);
                }
                let mut display_failures = 0u8;
                let mut retry_display_at = None;
                let notify = |events: &mut crate::tool_events::ToolEvents, h: &Host| match events
                    .delivery(h, &storage)
                {
                    Ok(Some(dialog)) => {
                        let _ = actions.try_send(crate::Action::ToolNotice { dialog });
                    }
                    Ok(None) => (),
                    Err(e) => eprintln!("Tool notification: {e}"),
                };
                if let Ok(h) = &host {
                    notify(&mut events, h);
                }
                loop {
                    // Expiring a cached desktop session pauses paid tasks even
                    // offline. A new sign-in restores all unrefunded purchases.
                    if ownership_deadline.is_some_and(|at| at <= now_ms()) {
                        ownership_deadline = None;
                        owned_plugins.clear();
                        if let Ok(h) = &mut host {
                            h.set_owned_plugins(&[]);
                            notify(&mut events, h);
                        }
                        dirty.store(true, Ordering::Release);
                        let _ = actions.try_send(crate::Action::ToolChanged { background: true });
                    }
                    if retry_display_at.is_some_and(|at| at <= now_ms()) {
                        retry_display_at = None;
                        if let Ok(h) = &host {
                            notify(&mut events, h);
                        }
                    }
                    if let Ok(h) = &host
                        && (dirty.swap(false, Ordering::AcqRel)
                            || events.next_usage.is_some_and(|at| at <= now_ms()))
                    {
                        match events.evaluate(h, &storage) {
                            Ok(changed) => {
                                usage_active.store(events.next_usage.is_some(), Ordering::Release);
                                if changed {
                                    notify(&mut events, h);
                                }
                            }
                            Err(e) => {
                                eprintln!("Usage reminder: {e}");
                                events.next_usage = Some(now_ms() + 5000);
                            }
                        }
                    }
                    let deadline = host
                        .as_ref()
                        .ok()
                        .and_then(Host::next_deadline)
                        .into_iter()
                        .chain(events.next_usage)
                        .chain(ownership_deadline)
                        .chain(retry_display_at)
                        .min();
                    let next = match deadline {
                        Some(at) => {
                            let now = now_ms();
                            if ownership_deadline.is_some_and(|until| until <= now) {
                                continue;
                            }
                            if at <= now {
                                let h = host.as_mut().unwrap();
                                let failures = h.fire_due(now, &language);
                                if !failures.is_empty() {
                                    for (id, error) in failures {
                                        eprintln!("Tool timer {id}: {error}");
                                    }
                                }
                                notify(&mut events, h);
                                let _ = actions
                                    .try_send(crate::Action::ToolChanged { background: true });
                                match queue.try_recv() {
                                    Ok(job) => Some(job),
                                    Err(mpsc::TryRecvError::Empty) => continue,
                                    Err(mpsc::TryRecvError::Disconnected) => None,
                                }
                            } else {
                                match queue.recv_timeout(Duration::from_millis(
                                    (at - now).min(60_000) as u64,
                                )) {
                                    Ok(job) => Some(job),
                                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                                    Err(mpsc::RecvTimeoutError::Disconnected) => None,
                                }
                            }
                        }
                        None => queue.recv().ok(),
                    };
                    let (request, locale, reply) = match next {
                        Some(Message::Job(job)) => *job,
                        Some(Message::Ownership(ids, until, applied)) => {
                            owned_plugins = ids;
                            ownership_deadline = until;
                            if let Ok(h) = &mut host {
                                h.set_owned_plugins(&owned_plugins);
                            }
                            let _ = applied.send(());
                            if let Ok(h) = &host {
                                notify(&mut events, h);
                            }
                            dirty.store(true, Ordering::Release);
                            let _ =
                                actions.try_send(crate::Action::ToolChanged { background: true });
                            continue;
                        }
                        Some(Message::Checked(results)) => {
                            if let Ok(h) = &host {
                                official.finish(h, results);
                            }
                            continue;
                        }
                        Some(Message::Prepared(result)) => {
                            if let Ok(h) = &host {
                                official.prepared(h, *result);
                            }
                            continue;
                        }
                        Some(Message::Wake) => continue,
                        Some(Message::Stop) | None => break,
                    };
                    let background = matches!(&request, ToolRequest::Acknowledge(..));
                    let changed = matches!(
                        &request,
                        ToolRequest::Panel {
                            action: Some(_),
                            ..
                        } | ToolRequest::Submit { .. }
                            | ToolRequest::Install(..)
                            | ToolRequest::InstallOfficial(_)
                            | ToolRequest::Acknowledge(..)
                            | ToolRequest::SetEnabled { .. }
                            | ToolRequest::Uninstall { .. }
                    );
                    language.clone_from(&locale);
                    if host.is_err() {
                        host = open(&owned_plugins);
                    }
                    if matches!(request, ToolRequest::CheckOfficial) && host.is_ok() {
                        if let Err(error) = official.check(
                            &downloads,
                            reply.clone(),
                            patina_updater::WindowsHttp::without_redirects(),
                        ) {
                            let _ = reply.try_send(Err(error));
                        }
                        continue;
                    }
                    if let ToolRequest::InspectOfficial(id) = &request
                        && let Ok(h) = &host
                    {
                        if let Err(error) = official.prepare(
                            h,
                            id,
                            &downloads,
                            reply.clone(),
                            patina_updater::WindowsHttp::without_redirects(),
                        ) {
                            let _ = reply.try_send(Err(error));
                        }
                        continue;
                    }
                    let mut selected_section = None;
                    let result = (|| {
                        let host = host.as_mut().map_err(|e| e.clone())?;
                        bind_pending(host, &locale, &official);
                        let response = match request {
                            ToolRequest::AccountStatus
                            | ToolRequest::OpenAccount
                            | ToolRequest::RegisterAccount
                            | ToolRequest::CancelRegistration
                            | ToolRequest::RequestLoginCode { .. }
                            | ToolRequest::LoginAccount { .. }
                            | ToolRequest::RefreshAccount
                            | ToolRequest::LogoutAccount => {
                                return Err(RequestError::Rejected(
                                    "Unexpected account request".into(),
                                ));
                            }
                            ToolRequest::List => {
                                let tools = host.list();
                                let mut last = storage.last_section()?;
                                if let Some(id) = &last
                                    && !tools.iter().any(|t| !t.disabled && &t.manifest.id == id)
                                {
                                    storage.clear_section()?;
                                    last = None;
                                }
                                Reply::Tools((
                                    tools,
                                    display_failures > 0
                                        && !events.list(host, &storage)?.is_empty(),
                                    last,
                                ))
                            }
                            ToolRequest::DisplayFailed => {
                                display_failures = display_failures.saturating_add(1);
                                retry_display_at = (display_failures <= 3)
                                    .then(|| now_ms() + i64::from(display_failures) * 500);
                                Reply::Done
                            }
                            ToolRequest::RetryDisplay => {
                                display_failures = 0;
                                retry_display_at = None;
                                notify(&mut events, host);
                                Reply::Done
                            }
                            ToolRequest::Stopping(id, gen_id) => Reply::Stopping(
                                host.uninstall_impact_labels(&id, &gen_id, &locale)?,
                            ),
                            ToolRequest::RevealDirectory(id, generation) => {
                                let path = host.installation_directory(&id, &generation)?;
                                crate::requests::open_plugin_directory(&path)?;
                                Reply::Done
                            }
                            ToolRequest::Shortcuts => {
                                let mut items = Vec::new();
                                for (cap, kind) in [
                                    (
                                        patina_plugin_host::Capability::Focus,
                                        patina_activity::TaskKind::Focus,
                                    ),
                                    (
                                        patina_plugin_host::Capability::Reminders,
                                        patina_activity::TaskKind::Reminders,
                                    ),
                                ] {
                                    for tool in host.providers(cap) {
                                        let db = storage.plugin_tasks(&tool.manifest.id, kind)?;
                                        for mut item in db.shortcuts(
                                            kind == patina_activity::TaskKind::Focus,
                                            kind == patina_activity::TaskKind::Reminders,
                                            &locale,
                                            now_ms(),
                                        )? {
                                            item.target =
                                                item.target.for_installation(&tool.generation);
                                            items.push(item);
                                        }
                                    }
                                }
                                Reply::Shortcuts(items)
                            }
                            // Older clients cannot bypass the market preview and confirmation.
                            ToolRequest::Restore(_) => {
                                return Err(RequestError::Rejected(
                                    "Reinstall through the plugin market".into(),
                                ));
                            }
                            ToolRequest::Notices(dialog) => Reply::Notices(
                                if events.delivery(host, &storage)? == Some(dialog) {
                                    events.for_display(host, &storage, &locale)?
                                } else {
                                    vec![]
                                },
                            ),
                            ToolRequest::Preferences => {
                                Reply::NoticePreferences(storage.preferences()?)
                            }
                            ToolRequest::SavePreferences(p) => {
                                Reply::NoticePreferences(storage.save_preferences(p)?)
                            }
                            ToolRequest::Presented(n) => {
                                events.present(&n, host, &storage)?;
                                display_failures = 0;
                                retry_display_at = None;
                                Reply::Done
                            }
                            ToolRequest::Submit {
                                id,
                                generation,
                                button,
                                fields,
                            } => Reply::Panel(host.submit(
                                &id,
                                &generation,
                                button,
                                fields,
                                &locale,
                            )?),
                            ToolRequest::Acknowledge(n, choice) => {
                                events.acknowledge(&n, &choice, host, &storage, &locale)?;
                                Reply::Done
                            }
                            ToolRequest::SelectTab {
                                id,
                                generation,
                                tab,
                            } => Reply::Panel(host.select_tab(&id, &generation, tab, &locale)?),
                            ToolRequest::OfficialStatus => return official.status(host),
                            ToolRequest::CheckOfficial => unreachable!("handled before dispatch"),
                            ToolRequest::InspectOfficial(_) => {
                                unreachable!("handled before dispatch")
                            }
                            ToolRequest::InstallOfficial(preview) => Reply::Installed(
                                official.install(host, &storage, &preview, &locale, &events)?,
                            ),
                            ToolRequest::Inspect(_) | ToolRequest::Install(..)
                                if cfg!(feature = "distribution") =>
                            {
                                return Err(RequestError::Rejected(
                                    "Local plugin installation disabled".into(),
                                ));
                            }
                            ToolRequest::Inspect(path) => Reply::Preview(host.inspect(&path)?),
                            ToolRequest::Install(path, preview) => Reply::Installed(
                                host.install(&path, &preview, &locale)
                                    .map_err(install_error)?,
                            ),
                            ToolRequest::Panel {
                                id,
                                generation,
                                action,
                                remember,
                            } => {
                                let panel =
                                    host.dispatch_panel_event(&id, &generation, action, &locale)?;
                                if remember {
                                    selected_section = Some(id);
                                }
                                Reply::Panel(panel)
                            }
                            ToolRequest::SetEnabled {
                                id,
                                generation,
                                enabled,
                            } => {
                                host.set_enabled(&id, &generation, enabled, &locale)?;
                                if !enabled {
                                    events.forget_installation(&generation);
                                }
                                Reply::Done
                            }
                            ToolRequest::Uninstall { id, generation } => {
                                host.uninstall(&id, &generation)?;
                                events.forget_installation(&generation);
                                Reply::Done
                            }
                        };
                        Ok(response)
                    })();
                    if changed && result.is_ok() {
                        dirty.store(true, Ordering::Release);
                        let _ = actions.try_send(crate::Action::ToolChanged { background });
                        if let Ok(h) = &host {
                            notify(&mut events, h);
                        }
                    }
                    let _ = reply.try_send(result);
                    // A ready panel need not wait for the preference write. Keep it on this
                    // worker so the next list, switch or shutdown observes the same order.
                    if let Some(id) = selected_section
                        && let Err(error) = storage.remember_section(&id)
                    {
                        eprintln!("Save selected tool: {error}");
                    }
                }
            })?;
        Ok((
            Self {
                jobs: jobs.clone(),
                dirty: wake,
                accounts,
            },
            ToolWorker(jobs, worker),
        ))
    }

    pub fn wake(&self) {
        if !self.dirty.swap(true, Ordering::AcqRel) {
            let _ = self.jobs.try_send(Message::Wake);
        }
    }

    // Credential store and HTTP work must never run on the timer/notification thread.
    async fn account(
        &self,
        action: impl FnOnce(&mut Account) -> Result<PluginAccount, String> + Send + 'static,
    ) -> Result<PluginAccount, RequestError> {
        let service = self.clone();
        blocking::unblock(move || {
            let mut client = service
                .accounts
                .client
                .try_lock()
                .map_err(|_| RequestError::Busy)?;
            service.apply_account(&mut client, action)
        })
        .await
    }

    fn apply_account(
        &self,
        client: &mut Account,
        action: impl FnOnce(&mut Account) -> Result<PluginAccount, String>,
    ) -> Result<PluginAccount, RequestError> {
        let before = client.status();
        let before_deadline = client.ownership_deadline();
        let status = action(client)?;
        if before.email != status.email
            || before_deadline != client.ownership_deadline()
            || before.authorized_plugins() != status.authorized_plugins()
        {
            // A successful logout must also cover any already queued timer work.
            let (applied, wait) = mpsc::channel();
            self.jobs
                .send(Message::Ownership(
                    status.authorized_plugins().to_vec(),
                    client.ownership_deadline(),
                    applied,
                ))
                .map_err(|_| RequestError::Disconnected)?;
            wait.recv().map_err(|_| RequestError::Disconnected)?;
        }
        // Transient UI errors and local demonstration codes never enter the catalog.
        *self.accounts.cached.lock().unwrap() = client.status();
        Ok(status)
    }

    pub async fn request(&self, request: ToolRequest, locale: &str) -> ResultValue {
        match request {
            ToolRequest::AccountStatus => return Ok(Reply::PluginAccount(self.accounts.status())),
            ToolRequest::RegisterAccount => {
                let service = self.clone();
                return self
                    .account(move |account| {
                        account.register(move |state, code| {
                            // This single-use callback runs on the loopback thread. A
                            // concurrent status read must not discard the browser grant.
                            let mut client = service.accounts.client.lock().ok()?;
                            service
                                .apply_account(&mut client, |host| {
                                    host.complete_registration(state, code)
                                })
                                .ok()?
                                .email?;
                            client.registration_landing()
                        })
                    })
                    .await
                    .map(Reply::PluginAccount);
            }
            ToolRequest::CancelRegistration => {
                return self
                    .account(Account::cancel_registration)
                    .await
                    .map(Reply::PluginAccount);
            }
            ToolRequest::RequestLoginCode { email } => {
                return self
                    .account(move |account| account.sign_in(&email, None))
                    .await
                    .map(Reply::PluginAccount);
            }
            ToolRequest::LoginAccount { email, code } => {
                return self
                    .account(move |account| account.sign_in(&email, Some(&code)))
                    .await
                    .map(Reply::PluginAccount);
            }
            ToolRequest::OpenAccount => {
                return self
                    .account(Account::launch)
                    .await
                    .map(Reply::PluginAccount);
            }
            ToolRequest::RefreshAccount => {
                return self
                    .account(Account::refresh)
                    .await
                    .map(Reply::PluginAccount);
            }
            ToolRequest::LogoutAccount => {
                return self
                    .account(Account::logout)
                    .await
                    .map(Reply::PluginAccount);
            }
            _ => {}
        }
        let (reply, receiver) = async_channel::bounded(1);
        self.jobs
            .try_send(Message::Job(Box::new((request, locale.to_owned(), reply))))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => RequestError::Busy,
                mpsc::TrySendError::Disconnected(_) => RequestError::Disconnected,
            })?;
        let mut result = receiver
            .recv()
            .await
            .map_err(|_| RequestError::Disconnected)??;
        if let Reply::OfficialStatus(status) = &mut result {
            status.account = self.accounts.status();
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "measure real plugin requests in an isolated tool service"]
    fn panel_request_latency() -> Result<(), Box<dyn std::error::Error>> {
        use std::time::Instant;
        // Run the empty-cache measurement in a child that exits before we
        // reopen its profile. Only the signed files, cache and database survive.
        const CHILD_PROFILE: &str = "PATINA_PANEL_TEST_CHILD_PROFILE";
        let tmp;
        let (profile, phase) = if let Some(path) = std::env::var_os(CHILD_PROFILE) {
            let path = std::path::PathBuf::from(path);
            assert!(std::fs::read_dir(&path)?.next().is_none());
            (path, "cold")
        } else {
            tmp = tempfile::tempdir()?;
            let status = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--ignored",
                    "--exact",
                    "--nocapture",
                    "tool_service::tests::panel_request_latency",
                ])
                .env(CHILD_PROFILE, tmp.path())
                .status()?;
            assert!(status.success());
            (tmp.path().to_owned(), "restart")
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let pool = runtime.block_on(patina_activity::open_database(&profile.join("db")))?;
        let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
        let root = profile.join("tools");
        let ids = ["patina.reminders", "patina.focus"];
        if phase == "cold" {
            let mut host = open_fixture_host(root.clone())?;
            for id in ids {
                host.seed(crate::bundled_tools::package(id)?, "zh-CN")?;
            }
        } else {
            #[cfg(windows)]
            for id in ids {
                assert!(root.join(format!("wasm-cache/plugin-{id}.bin")).is_file());
            }
        }
        let mark = |event: &str| {
            eprintln!(
                "panel_latency phase={phase} event={event} epoch_ms={}",
                now_ms()
            );
        };
        storage.remember_section(ids[0])?;
        let (sender, _receiver) = async_channel::unbounded();
        mark("start");
        let (tools, worker) = ToolService::start(
            root.clone(),
            storage.clone(),
            "zh-CN".into(),
            sender,
            Arc::new(AtomicBool::new(false)),
        )?;
        let request = |q| runtime.block_on(tools.request(q, "zh-CN"));
        // Wait for startup without opening either guest.
        assert!(matches!(
            request(ToolRequest::Shortcuts)?,
            Reply::Shortcuts(_)
        ));
        mark("baseline");
        std::thread::sleep(Duration::from_millis(1500));

        mark("first_begin");
        let start = Instant::now();
        let Reply::Tools((items, _, last)) = request(ToolRequest::List)? else {
            panic!("expected installed plugins")
        };
        let list = start.elapsed();
        assert_eq!(last.as_deref(), Some(ids[0]));
        let panel = |index: usize, remember| -> Result<Duration, RequestError> {
            let tool = items.iter().find(|t| t.manifest.id == ids[index]).unwrap();
            let started = Instant::now();
            let response = request(ToolRequest::Panel {
                id: ids[index].into(),
                generation: tool.generation.clone(),
                action: None,
                remember,
            })?;
            let elapsed = started.elapsed();
            assert!(matches!(response, Reply::Panel(controls) if !controls.is_empty()));
            Ok(elapsed)
        };
        let first = panel(0, false)?;
        let total = start.elapsed();
        eprintln!(
            "panel_latency phase={phase} event=first_end epoch_ms={} total_us={} list_us={} panel_us={}",
            now_ms(),
            total.as_micros(),
            list.as_micros(),
            first.as_micros()
        );
        std::thread::sleep(Duration::from_secs(1));

        mark("switch_begin");
        let switched = panel(1, true)?;
        eprintln!(
            "panel_latency phase={phase} event=switch_end epoch_ms={} total_us={}",
            now_ms(),
            switched.as_micros()
        );

        mark("warm_begin");
        let mut warm = [Duration::ZERO; 60];
        for (index, elapsed) in warm.iter_mut().enumerate() {
            std::thread::sleep(Duration::from_millis(16));
            *elapsed = panel(index % 2, true)?;
        }
        warm.sort_unstable();
        eprintln!(
            "panel_latency phase={phase} event=warm_end epoch_ms={} count={} mean_us={} p50_us={} p95_us={} max_us={}",
            now_ms(),
            warm.len(),
            warm.iter().sum::<Duration>().as_micros() / warm.len() as u128,
            warm[29].as_micros(),
            warm[56].as_micros(),
            warm[59].as_micros()
        );

        // Drain the last selection write before sampling idle resources.
        assert!(matches!(
            request(ToolRequest::List)?,
            Reply::Tools((_, _, Some(last))) if last == ids[1]
        ));
        mark("idle");
        std::thread::sleep(Duration::from_secs(2));
        mark("stop");
        worker.stop()?;
        mark("stopped");
        Ok(())
    }

    #[test]
    fn panel_replies_before_saving_the_selection_in_worker_order()
    -> Result<(), Box<dyn std::error::Error>> {
        use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};

        let tmp = tempfile::tempdir()?;
        let runtime = tokio::runtime::Runtime::new()?;
        let path = tmp.path().join("db");
        let pool = runtime.block_on(patina_activity::open_database(&path))?;
        let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
        let root = tmp.path().join("tools");
        let id = "patina.focus";
        let mut host = open_fixture_host(root.clone())?;
        host.seed(crate::bundled_tools::package(id)?, "en-US")?;
        let generation = host.list().pop().unwrap().generation;
        drop(host);
        let (sender, _receiver) = async_channel::unbounded();
        let (tools, worker) = ToolService::start(
            root,
            storage.clone(),
            "en-US".into(),
            sender,
            Arc::new(AtomicBool::new(false)),
        )?;
        let request = |q| runtime.block_on(tools.request(q, "en-US"));
        let panel = |generation: &str, remember| ToolRequest::Panel {
            id: id.into(),
            generation: generation.into(),
            action: None,
            remember,
        };
        assert!(matches!(
            request(panel(&generation, false))?,
            Reply::Panel(_)
        ));
        assert!(request(panel("stale", true)).is_err());
        assert!(matches!(
            request(ToolRequest::List)?,
            Reply::Tools((_, _, None))
        ));

        // A separate writer lets the warm panel read tasks but blocks saving the selection.
        let mut writer = runtime.block_on(SqliteConnection::connect_with(
            &SqliteConnectOptions::new().filename(&path),
        ))?;
        runtime.block_on(sqlx::query("BEGIN IMMEDIATE").execute(&mut writer))?;
        let response = runtime.block_on(async {
            tokio::time::timeout(
                Duration::from_secs(3),
                tools.request(panel(&generation, true), "en-US"),
            )
            .await
        });
        runtime.block_on(sqlx::query("ROLLBACK").execute(&mut writer))?;
        assert!(matches!(response??, Reply::Panel(_)));
        assert!(matches!(
            request(ToolRequest::List)?,
            Reply::Tools((_, _, Some(last))) if last == id
        ));

        // Losing the caller must not let shutdown skip a successful selection.
        storage.clear_section()?;
        let (reply, receiver) = async_channel::bounded(1);
        drop(receiver);
        let job = (panel(&generation, true), "en-US".into(), reply);
        tools.jobs.send(Message::Job(Box::new(job)))?;
        worker.stop()?;
        assert_eq!(storage.last_section()?.as_deref(), Some(id));
        Ok(())
    }

    #[test]
    fn clean_profile_stays_empty_after_browsing_and_restart()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let runtime = tokio::runtime::Runtime::new()?;
        let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
        let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
        let root = tmp.path().join("tools");
        for _ in 0..2 {
            let (sender, _receiver) = async_channel::unbounded();
            let (tools, worker) = ToolService::start(
                root.clone(),
                storage.clone(),
                "en-US".into(),
                sender,
                Arc::new(AtomicBool::new(false)),
            )?;
            let request = |q| runtime.block_on(tools.request(q, "en-US"));
            let Reply::OfficialStatus(status) = request(ToolRequest::OfficialStatus)? else {
                panic!("expected plugin catalog")
            };
            assert!(status.official_installed.is_empty());
            assert_eq!(status.available.len(), 2);
            assert!(status.available.iter().all(|entry| !entry.requires_service));
            assert!(status.last_checked_ms.is_none());
            assert!(matches!(
                request(ToolRequest::Restore("patina.focus".into())),
                Err(RequestError::Rejected(_))
            ));
            assert!(matches!(
                request(ToolRequest::List)?,
                Reply::Tools((entries, false, None)) if entries.is_empty()
            ));
            assert!(matches!(
                request(ToolRequest::Shortcuts)?,
                Reply::Shortcuts(rows) if rows.is_empty()
            ));
            worker.stop()?;
            assert!(!root.join("tools.json").exists());
            assert!(std::fs::read_dir(root.join("plugins"))?.next().is_none());
        }
        Ok(())
    }

    #[test]
    fn upgrade_preserves_one_disabled_plugin_and_its_tasks()
    -> Result<(), Box<dyn std::error::Error>> {
        use serde_json::{Value, json};
        let tmp = tempfile::tempdir()?;
        let runtime = tokio::runtime::Runtime::new()?;
        let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
        let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
        let root = tmp.path().join("tools");
        let id = "patina.focus";
        let mut host = open_fixture_host(root.clone())?;
        crate::bundled_tools::configure(&mut host, &storage)?;
        host.seed(crate::bundled_tools::package(id)?, "en-US")?;
        let previous = host.bound_installation(id).unwrap();
        let now = now_ms();
        storage.focus().apply(
            json!({"kind":"free","action":{
                "kind":"save","label":"Reading","restMode":"fixed","restMinutes":5,"restRatio":5
            }}),
            now,
        )?;
        host.set_enabled(id, &previous.generation, false, "en-US")?;
        drop(host);
        let before = storage.focus().read("en-US", now, &Value::Null)?;
        assert_eq!(before["free"].as_array().unwrap().len(), 1);
        let registry = std::fs::read(root.join("tools.json"))?;
        let (sender, _receiver) = async_channel::unbounded();
        let (tools, worker) = ToolService::start(
            root.clone(),
            storage.clone(),
            "en-US".into(),
            sender,
            Arc::new(AtomicBool::new(false)),
        )?;
        let Reply::Tools((items, _, _)) =
            runtime.block_on(tools.request(ToolRequest::List, "en-US"))?
        else {
            panic!("expected installed plugins")
        };
        assert_eq!(items.len(), 1);
        assert!(items[0].disabled);
        assert_eq!(items[0].manifest, previous.manifest);
        assert_eq!(items[0].generation, previous.generation);
        worker.stop()?;
        assert_eq!(std::fs::read(root.join("tools.json"))?, registry);
        assert_eq!(storage.focus().read("en-US", now, &Value::Null)?, before);
        Ok(())
    }

    #[test]
    #[ignore = "requires the two compiled Rust counter packages"]
    fn replaced_package_returns_a_desktop_conflict() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let pool = runtime.block_on(patina_activity::open_database(
            &tmp.path().join("patina.db"),
        ))?;
        let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
        let (sender, _receiver) = async_channel::unbounded();
        let (tools, worker) = ToolService::start(
            tmp.path().join("tools"),
            storage,
            "en-US".into(),
            sender,
            Arc::new(AtomicBool::new(false)),
        )?;
        let file = tmp.path().join("counter.zip");
        std::fs::copy(std::env::var("PATINA_COUNTER_PACKAGE")?, &file)?;
        let Reply::Preview(preview) =
            runtime.block_on(tools.request(ToolRequest::Inspect(file.clone()), "en-US"))?
        else {
            panic!("missing inspect response")
        };
        std::fs::copy(std::env::var("PATINA_COUNTER_UPDATE")?, &file)?;
        assert!(matches!(
            runtime.block_on(tools.request(ToolRequest::Install(file, preview), "en-US")),
            Err(RequestError::Conflict(_))
        ));
        worker.stop()?;
        Ok(())
    }

    #[test]
    fn interrupted_focus_disable_replays_the_original_pause_before_enable()
    -> Result<(), Box<dyn std::error::Error>> {
        use serde_json::{Value, json};
        let tmp = tempfile::tempdir()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
        let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
        let root = tmp.path().join("tools");
        let id = "patina.focus";
        let mut host = open_fixture_host(root.clone())?;
        host.seed(crate::bundled_tools::package(id)?, "en-US")?;
        let generation = host.list().pop().unwrap().generation;
        let start = now_ms() - 120_000;
        storage.focus().apply(
            json!({"kind":"free","action":{
                "kind":"save","label":"Reading","restMode":"fixed","restMinutes":5,"restRatio":5
            }}),
            start,
        )?;
        let tasks = storage.focus().read("en-US", start, &Value::Null)?;
        storage.focus().apply(
            json!({"kind":"free","action":{"kind":"resume","id":tasks["free"][0]["id"]}}),
            start,
        )?;

        host.set_data_provider(Box::new(|_| Err("Task database unavailable".into())))?;
        host.set_enabled(id, &generation, false, "en-US")?;
        assert!(host.list()[0].disabled);
        assert!(host.bound_installation(id).is_none());
        assert!(storage.focus().has_running_session()?);
        assert!(host.set_enabled(id, &generation, true, "en-US").is_err());
        assert!(host.list()[0].disabled);
        drop(host);

        // Use a fixed earlier instant to distinguish replay from a new pause.
        let registry = root.join("tools.json");
        let mut pending: Value = serde_json::from_slice(&std::fs::read(&registry)?)?;
        assert!(pending[id]["pending_focus_pause_at"].is_i64());
        pending[id]["pending_focus_pause_at"] = (start + 30_000).into();
        for _ in 0..2 {
            // The second replay models losing only the final registry write.
            std::fs::write(&registry, serde_json::to_vec(&pending)?)?;
            let mut host = open_fixture_host(root.clone())?;
            crate::bundled_tools::configure(&mut host, &storage)?;
            assert!(host.list()[0].disabled);
            let paused = storage.focus().read("en-US", now_ms(), &Value::Null)?;
            assert_eq!(paused["free"][0]["status"], "paused");
            assert_eq!(paused["free"][0]["elapsed_ms"], 30_000);
        }
        let mut host = open_fixture_host(root)?;
        crate::bundled_tools::configure(&mut host, &storage)?;
        host.set_enabled(id, &generation, true, "en-US")?;
        assert!(host.bound_installation(id).is_some());
        assert!(!storage.focus().has_running_session()?);
        Ok(())
    }

    #[test]
    fn disabling_tools_pauses_focus_and_hides_reminders_without_deleting_tasks()
    -> Result<(), Box<dyn std::error::Error>> {
        use serde_json::{Value, json};
        let tmp = tempfile::tempdir()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let pool = runtime.block_on(patina_activity::open_database(&tmp.path().join("db")))?;
        let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
        let now = now_ms();
        storage.focus().apply(
            json!({"kind":"free","action":{
                "kind":"save","label":"Reading","restMode":"fixed","restMinutes":5,"restRatio":5
            }}),
            now,
        )?;
        let tasks = storage.focus().read("en-US", now, &Value::Null)?;
        storage.focus().apply(
            json!({"kind":"free","action":{"kind":"resume", "id":tasks["free"][0]["id"]}}),
            now,
        )?;
        for (label, at) in [("Pending", now - 60_000), ("Later", now + 3_600_000)] {
            storage.reminders().apply(
                json!({"kind":"create","at":at,"label":label,"recurrence":null}),
                now - 120_000,
            )?;
        }
        storage.reminders().apply(json!({"kind":"due"}), now)?;
        storage.remember_section("patina.reminders")?;
        {
            let mut host = open_fixture_host(tmp.path().join("tools"))?;
            for id in ["patina.focus", "patina.reminders"] {
                host.seed(crate::bundled_tools::package(id)?, "en-US")?;
            }
        }
        let (sender, _receiver) = async_channel::unbounded();
        let (tools, worker) = ToolService::start(
            tmp.path().join("tools"),
            storage.clone(),
            "en-US".into(),
            sender,
            Arc::new(AtomicBool::new(false)),
        )?;
        let request = |q| runtime.block_on(tools.request(q, "en-US"));
        let Reply::Tools((installed, _, last)) = request(ToolRequest::List)? else {
            panic!("expected plugin list")
        };
        assert_eq!(last.as_deref(), Some("patina.reminders"));
        let toggle = |id: &str, enabled| ToolRequest::SetEnabled {
            id: id.into(),
            generation: installed
                .iter()
                .find(|t| t.manifest.id == id)
                .unwrap()
                .generation
                .clone(),
            enabled,
        };
        assert!(
            matches!(request(ToolRequest::Shortcuts)?, Reply::Shortcuts(rows) if rows.len() == 2)
        );
        request(toggle("patina.focus", false))?;
        assert!(!storage.focus().has_running_session()?);
        let paused = storage.focus().read("en-US", now, &Value::Null)?;
        assert_eq!(paused["free"][0]["status"], "paused");
        assert_eq!(paused["free"][0]["label"], "Reading");
        request(toggle("patina.reminders", false))?;
        assert!(
            matches!(request(ToolRequest::List)?, Reply::Tools((tools, _, None))
            if tools.len() == installed.len() && tools.iter().all(|t| t.disabled))
        );
        assert_eq!(storage.last_section()?, None);
        assert!(
            matches!(request(ToolRequest::Shortcuts)?, Reply::Shortcuts(rows) if rows.is_empty())
        );
        for dialog in [true, false] {
            assert!(
                matches!(request(ToolRequest::Notices(dialog))?, Reply::Notices(rows) if rows.is_empty())
            );
        }
        assert_eq!(storage.reminders().pending()?.len(), 1);
        request(toggle("patina.reminders", true))?;
        assert!(
            matches!(request(ToolRequest::Shortcuts)?, Reply::Shortcuts(rows)
            if rows.len() == 1 && rows[0].label == "Later")
        );
        let dialog = storage.preferences()?.delivery == patina_activity::NoticeDelivery::Dialog;
        assert!(
            matches!(request(ToolRequest::Notices(dialog))?, Reply::Notices(rows)
            if rows.len() == 1 && rows[0].label == "Pending")
        );
        worker.stop()?;
        Ok(())
    }

    #[test]
    fn delivery_is_sticky_and_failed_presentation_can_retry()
    -> Result<(), Box<dyn std::error::Error>> {
        use patina_activity::{
            NoticeDelivery as D, NoticePreferencesPatch as Patch, NoticeSound as S,
        };
        let tmp = tempfile::tempdir()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let pool = runtime.block_on(patina_activity::open_database(
            &tmp.path().join("patina.db"),
        ))?;
        let storage = patina_activity::NativeToolData::new(pool, runtime.handle().clone());
        storage.save_preferences(Patch {
            delivery: Some(D::Dialog),
            sound: Some(S::None),
        })?;
        let past = now_ms() - 120000;
        storage.reminders().apply(serde_json::json!({"kind":"create","at":past+60000,"label":"Pending","recurrence":null}),past)?;
        open_fixture_host(tmp.path().join("tools"))?
            .seed(crate::bundled_tools::package("patina.reminders")?, "en-US")?;
        let (sender, receiver) = async_channel::unbounded();
        let (tools, worker) = ToolService::start(
            tmp.path().join("tools"),
            storage,
            "en-US".into(),
            sender,
            Arc::new(AtomicBool::new(false)),
        )?;
        let request = |q| runtime.block_on(tools.request(q, "en-US"));
        let wait_dialog = || -> Result<(), Box<dyn std::error::Error>> {
            runtime.block_on(async {
                tokio::time::timeout(Duration::from_secs(10), async {
                    while !matches!(
                        receiver.recv().await?,
                        crate::Action::ToolNotice { dialog: true }
                    ) {}
                    Ok::<_, async_channel::RecvError>(())
                })
                .await??;
                Ok(())
            })
        };
        wait_dialog()?;
        request(ToolRequest::SavePreferences(Patch {
            delivery: Some(D::Notification),
            sound: None,
        }))?;
        assert!(matches!(request(ToolRequest::Notices(false))?, Reply::Notices(n) if n.is_empty()));
        let mut notices: Vec<patina_desktop_protocol::tools::Notice> =
            patina_desktop_protocol::FromReply::from_reply(request(ToolRequest::Notices(true))?)?;
        let notice = notices.pop().unwrap();
        for _ in 0..3 {
            request(ToolRequest::DisplayFailed)?;
            wait_dialog()?;
        }
        request(ToolRequest::DisplayFailed)?;
        assert!(matches!(
            request(ToolRequest::List)?,
            Reply::Tools((_, true, _))
        ));
        request(ToolRequest::RetryDisplay)?;
        wait_dialog()?;
        request(ToolRequest::Presented(notice.clone()))?;
        request(ToolRequest::Presented(notice.clone()))?;
        let content = notice.content.as_ref().unwrap();
        assert_eq!(content.title, "Pending");
        assert_eq!(content.choices.as_ref().unwrap().options[0].1, "In 5 min");
        assert!(request(ToolRequest::Acknowledge(notice.clone(), "start".into())).is_err());
        request(ToolRequest::Acknowledge(notice.clone(), "snooze-5".into()))?;
        assert!(request(ToolRequest::Acknowledge(notice, "snooze-5".into())).is_err());
        assert!(matches!(
            request(ToolRequest::List)?,
            Reply::Tools((_, false, _))
        ));
        worker.stop()?;
        Ok(())
    }
}

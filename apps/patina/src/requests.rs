mod cli;
pub(super) mod settings;

use crate::{login::LoginEntry, tool_service::ToolService, tray::Tray};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use patina_activity::{
    ActivityError, ActivityQueries, Classification, Preferences, RecordingControl,
    StorageOperations, StorageRequest,
};
use patina_desktop_protocol::{Reply, RequestError, WindowRequest};

pub(super) struct BackgroundQueries {
    runtime: tokio::runtime::Handle,
    queries: std::sync::Arc<ActivityQueries>,
}

impl BackgroundQueries {
    pub fn new(runtime: tokio::runtime::Handle, queries: ActivityQueries) -> Self {
        Self {
            runtime,
            queries: std::sync::Arc::new(queries),
        }
    }

    async fn run<T, F>(
        &self,
        query: impl FnOnce(std::sync::Arc<ActivityQueries>) -> F,
    ) -> Result<T, RequestError>
    where
        F: std::future::Future<Output = Result<T, String>> + Send + 'static,
        T: Send + 'static,
    {
        let result = self
            .runtime
            .spawn(query(self.queries.clone()))
            .await
            .map_err(|error| RequestError::Rejected(error.to_string()))?;
        result.map_err(RequestError::Rejected)
    }
}

pub(super) struct DesktopRequests {
    pub cli: crate::cli::Service,
    pub queries: BackgroundQueries,
    pub classification: Classification,
    pub preferences: Preferences,
    pub storage: StorageOperations,
    pub recording: RecordingControl,
    pub tools: ToolService,
    pub tray: Tray,
    pub login: LoginEntry,
    pub updater: patina_updater::Service,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ExitAction {
    Quit,
    Restart,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Dispatch {
    Parallel,
    Serial,
    Install,
    ReplaceDatabase,
}

impl Dispatch {
    pub fn for_request(request: &WindowRequest) -> Self {
        match request {
            WindowRequest::InstallUpdate => Self::Install,
            WindowRequest::Storage(StorageRequest::Move(_) | StorageRequest::Restore { .. }) => {
                Self::ReplaceDatabase
            }
            WindowRequest::Update(_)
            | WindowRequest::SetAutomaticUpdates(_)
            | WindowRequest::DetailZoom(_)
            | WindowRequest::SaveMini(_)
            | WindowRequest::HistoryZoom(_)
            | WindowRequest::HistoryModes(_)
            | WindowRequest::RepairLogin
            | WindowRequest::SavePreferences(..) => Self::Serial,
            WindowRequest::OpenExternal(_)
            | WindowRequest::Storage(_)
            | WindowRequest::Tools(_)
            | WindowRequest::HistoryMinimum(..)
            | WindowRequest::Rules
            | WindowRequest::ClassificationAppUsage
            | WindowRequest::ClassificationWebUsage(_)
            | WindowRequest::ClassificationMode(_)
            | WindowRequest::DeleteApplication(..)
            | WindowRequest::DeleteWebsite(..)
            | WindowRequest::SaveRules(..)
            | WindowRequest::Preferences
            | WindowRequest::LoginStatus
            | WindowRequest::Trends(..)
            | WindowRequest::TitleUsage(..)
            | WindowRequest::BlockedTitles
            | WindowRequest::BlockedTitleHistory(_)
            | WindowRequest::EditTitleRule { .. }
            | WindowRequest::TitleIntervals { .. }
            | WindowRequest::History { .. }
            | WindowRequest::Today
            | WindowRequest::Recent
            | WindowRequest::Icons(_)
            | WindowRequest::Edit(..) => Self::Parallel,
        }
    }
    pub fn exit_after(self, result: &Result<Reply, RequestError>) -> Option<ExitAction> {
        if result.is_err() {
            return None;
        }
        match self {
            Self::Install => Some(ExitAction::Quit),
            Self::ReplaceDatabase => Some(ExitAction::Restart),
            _ => None,
        }
    }
}

pub(super) struct WindowCaller {
    pub main_hwnd: Option<usize>,
    pub pid: u32,
}

impl WindowCaller {
    pub fn authorize(&self, request: &WindowRequest) -> Result<(), RequestError> {
        if matches!(
            request,
            WindowRequest::InstallUpdate | WindowRequest::SetAutomaticUpdates(_)
        ) && self.main_hwnd.is_none()
        {
            return Err("Open the main window to manage update installation".into());
        }
        if let WindowRequest::Storage(StorageRequest::DavReveal(hwnd)) = request {
            use windows::Win32::{
                Foundation::HWND,
                UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
            };
            let handle = HWND(*hwnd as _);
            let mut pid = 0;
            let foreground = unsafe {
                GetWindowThreadProcessId(handle, Some(&mut pid));
                GetForegroundWindow()
            };
            if self.main_hwnd != Some(*hwnd) || pid != self.pid || foreground != handle {
                return Err("Open the main Settings window to reveal this password".into());
            }
        }
        Ok(())
    }
}

fn activity_error(error: ActivityError) -> RequestError {
    match error {
        ActivityError::Conflict(message) => RequestError::Conflict(message),
        ActivityError::Rejected(message) => RequestError::Rejected(message),
    }
}

impl DesktopRequests {
    pub async fn handle(&self, request: WindowRequest) -> Result<Reply, RequestError> {
        let prefs = &self.preferences;
        let locale = prefs.locale();
        Ok(match request {
            WindowRequest::OpenExternal(url) => {
                open_external(&url)?;
                Reply::Done
            }
            WindowRequest::Update(command) => Reply::Update(self.updater.request(command)?),
            WindowRequest::SetAutomaticUpdates(enabled) => {
                prefs.set_automatic_updates(enabled).await?;
                self.updater.set_automatic(enabled);
                Reply::Update(self.updater.snapshot())
            }
            WindowRequest::InstallUpdate if cfg!(feature = "local-fix") => {
                return Err("The local fix cannot install a production update".into());
            }
            WindowRequest::InstallUpdate => {
                let updater = self.updater.clone();
                blocking::unblock(move || {
                    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                    updater.begin_install(&exe)
                })
                .await?;
                Reply::Done
            }
            WindowRequest::Storage(request) => Reply::Storage(
                self.storage
                    .request(request)
                    .await
                    .map_err(activity_error)?,
            ),
            WindowRequest::Tools(request) => {
                return self.tools.request(request, locale.tag()).await;
            }
            WindowRequest::DetailZoom(hours) => Reply::Zoom(prefs.detail_zoom(hours).await?),
            WindowRequest::SaveMini(mini) => {
                prefs.save_mini(&mini).await?;
                Reply::Done
            }
            WindowRequest::HistoryModes(modes) => {
                Reply::HistoryModes(prefs.history_modes(modes).await?)
            }
            WindowRequest::HistoryZoom(hours) => Reply::Zoom(prefs.history_zoom(hours).await?),
            WindowRequest::HistoryMinimum(detail, seconds) => {
                prefs.set_history_minimum(detail, seconds).await?;
                Reply::Done
            }
            WindowRequest::Rules => Reply::Rules(
                self.classification
                    .load_classification_rules()
                    .await
                    .map_err(activity_error)?,
            ),
            WindowRequest::ClassificationAppUsage => {
                let last = self.recording.last_successful_sample_ms();
                Reply::ClassificationUsage(
                    self.queries
                        .run(|q| async move { q.classification_app_usage(last).await })
                        .await?,
                )
            }
            WindowRequest::ClassificationWebUsage(owners) => Reply::ClassificationUsage(
                self.queries
                    .run(|q| async move { q.classification_web_usage(owners).await })
                    .await?,
            ),
            WindowRequest::ClassificationMode(web) => {
                self.classification
                    .remember_classification_mode(web)
                    .await
                    .map_err(activity_error)?;
                Reply::Done
            }
            WindowRequest::SaveRules(apps, websites, links, categories) => {
                self.classification
                    .save_classification_rules(apps, websites, links, categories)
                    .await
                    .map_err(activity_error)?;
                Reply::Done
            }
            WindowRequest::DeleteApplication(exe, confirmed) => {
                let apply = confirmed.is_some();
                let impact = self
                    .classification
                    .delete_application(exe, confirmed)
                    .await
                    .map_err(activity_error)?;
                if apply {
                    self.tools.wake();
                }
                Reply::Deletion(impact)
            }
            WindowRequest::DeleteWebsite(identity, confirmed) => {
                let apply = confirmed.is_some();
                let impact = self
                    .classification
                    .delete_website(identity, confirmed)
                    .await
                    .map_err(activity_error)?;
                if apply {
                    self.tools.wake();
                }
                Reply::Deletion(impact)
            }
            WindowRequest::Preferences => {
                let mut view = prefs.preferences().await.map_err(activity_error)?;
                view.cli_enabled = self.cli.enabled();
                Reply::Preferences(view)
            }
            WindowRequest::LoginStatus => Reply::Login(self.login.desktop_status()),
            WindowRequest::RepairLogin => {
                if self.tray.behavior.get().launch_at_login
                    && let Err(error) = self.login.reconcile(true)
                {
                    eprintln!("repair login registration: {error}");
                    if self.login.desktop_status()
                        != patina_desktop_protocol::LoginStatus::DisabledByWindows
                    {
                        return Err(RequestError::Rejected(error.to_string()));
                    }
                }
                Reply::Login(self.login.desktop_status())
            }
            WindowRequest::SavePreferences(mut old, mut next) => {
                let before = self.cli.enabled();
                let changed = old.cli_enabled != next.cli_enabled;
                if changed && before != old.cli_enabled {
                    return Err(RequestError::Conflict("Reload CLI settings".into()));
                }
                if changed {
                    self.cli.change(next.cli_enabled).map_err(|_| RequestError::Rejected(
                        "Check patina.com and user PATH permissions, then retry CLI registration".into()))?;
                }
                old.cli_enabled = false;
                next.cli_enabled = false;
                let desired = settings::save(
                    self.tray.behavior.get(),
                    old.desktop,
                    next.desktop,
                    |enabled| {
                        let entry = self.login.desktop_entry()?;
                        entry.migrate_previous(self.tray.behavior.get().launch_at_login)?;
                        let previous = entry.registered()?;
                        entry.apply(enabled)?;
                        Ok(previous)
                    },
                    |state| {
                        self.tray
                            .apply_visibility(state)
                            .map_err(std::io::Error::other)
                    },
                    prefs.save_preferences(old, next),
                )
                .await
                .map_err(|error| {
                    if changed && self.cli.change(before).is_err() {
                        return RequestError::Rejected(
                            "Restart Patina and re-save CLI settings to repair user PATH".into(),
                        );
                    }
                    error
                })?;
                self.tray.behavior.set(desired);
                Reply::Done
            }
            WindowRequest::TitleUsage(range) => {
                let last = self.recording.last_successful_sample_ms();
                Reply::TitleUsage(
                    self.queries
                        .run(|q| async move { q.title_usage(range, locale, last).await })
                        .await?,
                )
            }
            WindowRequest::BlockedTitles => Reply::BlockedTitles(
                self.queries
                    .run(|q| async move { q.blocked_titles(locale).await })
                    .await?,
            ),
            WindowRequest::BlockedTitleHistory(keys) => Reply::BlockedTitleHistory(
                self.queries
                    .run(|q| async move { q.blocked_title_history(keys).await })
                    .await?,
            ),
            WindowRequest::EditTitleRule { app, title, edit } => {
                let recording = self.recording.clone();
                self.queries
                    .run(|q| async move { recording.edit_title_rule(&q, &app, &title, edit).await })
                    .await?;
                Reply::Done
            }
            WindowRequest::TitleIntervals {
                range,
                app,
                title,
                last_sample,
            } => {
                let last = self
                    .recording
                    .last_successful_sample_ms()
                    .zip(last_sample)
                    .map(|(current, shown)| current.min(shown));
                Reply::TitleIntervals(
                    self.queries
                        .run(|q| async move {
                            q.title_intervals(range, &app, &title, locale, last).await
                        })
                        .await?,
                )
            }
            WindowRequest::Trends(range, kind) => Reply::Trends(
                self.queries
                    .run(|queries| async move { queries.trends(range, kind, locale).await })
                    .await?,
            ),
            WindowRequest::History {
                day,
                app,
                titles,
                web,
            } => {
                let last_sample = self.recording.last_successful_sample_ms();
                Reply::History(
                    self.queries
                        .run(|queries| async move {
                            queries
                                .history_source(day, app, titles, web, locale, last_sample)
                                .await
                        })
                        .await?,
                )
            }
            WindowRequest::Today => Reply::Today(
                self.queries
                    .run(|queries| async move { queries.load_today_summary(locale).await })
                    .await?,
            ),
            WindowRequest::Recent => {
                let last_sample = self.recording.last_successful_sample_ms();
                Reply::Recent(
                    self.queries
                        .run(|queries| async move { queries.recent(locale, last_sample).await })
                        .await?,
                )
            }
            WindowRequest::Icons(keys) => Reply::Icons(
                self.queries
                    .run(|queries| async move {
                        Ok(queries
                            .icons(keys)
                            .await?
                            .into_iter()
                            .map(|(key, bytes)| (key, STANDARD.encode(bytes)))
                            .collect())
                    })
                    .await?,
            ),
            WindowRequest::Edit(key, edit) => {
                self.classification
                    .edit_app(key, edit)
                    .await
                    .map_err(activity_error)?;
                Reply::Done
            }
        })
    }
}

pub(crate) fn open_plugin_account(url: &url::Url) -> Result<(), RequestError> {
    #[cfg(all(debug_assertions, not(feature = "distribution")))]
    if crate::plugin_account::debug_account_page(url) {
        return open_browser(url.as_str());
    }
    open_external(url.as_str())
}

fn open_external(url: &str) -> Result<(), RequestError> {
    if !url.starts_with("https://") || url.contains('\0') {
        return Err("Invalid external link".into());
    }
    open_browser(url)
}

fn open_browser(url: &str) -> Result<(), RequestError> {
    shell_open(
        windows::core::w!("open"),
        &windows::core::HSTRING::from(url),
    )
}

pub(super) fn open_plugin_directory(path: &std::path::Path) -> Result<(), RequestError> {
    shell_open(
        windows::core::w!("explore"),
        &windows::core::HSTRING::from(path.as_os_str()),
    )
}

fn shell_open(
    verb: windows::core::PCWSTR,
    target: &windows::core::HSTRING,
) -> Result<(), RequestError> {
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let result = unsafe { ShellExecuteW(None, verb, target, None, None, SW_SHOWNORMAL) };
    if result.0 as isize <= 32 {
        return Err("Could not open external target".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_aggregation_runs_on_the_existing_runtime_worker() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let root = tempfile::tempdir().unwrap();
        let pool = runtime
            .block_on(patina_activity::open_database(
                &root.path().join("patina.db"),
            ))
            .unwrap();
        let queries =
            BackgroundQueries::new(runtime.handle().clone(), ActivityQueries::new(pool.clone()));
        let caller = std::thread::current().id();
        let (worker, total) = runtime
            .block_on(queries.run(|queries| async move {
                let summary = queries
                    .load_today_summary(patina_activity::Locale::EnUs)
                    .await?;
                Ok((std::thread::current().id(), summary.total_duration_ms))
            }))
            .unwrap();
        assert_ne!(worker, caller);
        assert_eq!(total, 0);
        runtime.block_on(pool.close());
    }

    #[test]
    fn only_database_replacement_drains_and_restarts() {
        let cases = [
            (WindowRequest::Today, Dispatch::Parallel, None),
            (WindowRequest::HistoryZoom(Some(6.)), Dispatch::Serial, None),
            (
                WindowRequest::InstallUpdate,
                Dispatch::Install,
                Some(ExitAction::Quit),
            ),
            (
                WindowRequest::Storage(StorageRequest::Restore {
                    hash: String::new(),
                    replace: true,
                }),
                Dispatch::ReplaceDatabase,
                Some(ExitAction::Restart),
            ),
        ];
        for (request, expected, exit) in cases {
            let dispatch = Dispatch::for_request(&request);
            assert_eq!(dispatch, expected);
            assert_eq!(dispatch.exit_after(&Ok(Reply::Done)), exit);
            assert_eq!(
                dispatch.exit_after(&Err(RequestError::Rejected("failed".into()))),
                None
            );
        }
    }

    #[test]
    fn main_window_privileges_require_a_live_window_identity() {
        let caller = WindowCaller {
            main_hwnd: None,
            pid: std::process::id(),
        };
        assert!(caller.authorize(&WindowRequest::Today).is_ok());
        assert!(matches!(
            caller.authorize(&WindowRequest::InstallUpdate),
            Err(RequestError::Rejected(_))
        ));
        assert!(matches!(
            caller.authorize(&WindowRequest::Storage(StorageRequest::DavReveal(0))),
            Err(RequestError::Rejected(_))
        ));
    }
}

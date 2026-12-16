mod caption;
pub(crate) mod eyedropper;
pub(crate) mod main;
pub(crate) mod mini;
pub(crate) mod notice;
pub(crate) mod placement;

use crate::{windows::main::MainWindow, windows::mini::Mini};
use gpui_kit::{
    AnyWindowHandle, App, AsyncApp, GraphicalEnvironment, WeakEntity, WindowingRequest,
};

use patina_desktop_protocol::MainTarget;
use std::rc::Rc;

pub(crate) fn double_click_interval() -> std::time::Duration {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
    std::time::Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }))
}

pub(crate) fn last_input() -> Option<u32> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut input = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetLastInputInfo(&mut input) }
        .as_bool()
        .then_some(input.dwTime)
}

#[derive(Default)]
pub(crate) struct AppWindows {
    main: Option<(AnyWindowHandle, WeakEntity<MainWindow>)>,
    mini: Option<(AnyWindowHandle, WeakEntity<Mini>)>,
    notice: Option<(
        AnyWindowHandle,
        WeakEntity<crate::windows::notice::ToolNotice>,
    )>,
}

impl AppWindows {
    pub(crate) fn background_update_state(
        &self,
        cx: &mut App,
    ) -> Option<patina_updater::BackgroundWindows> {
        use patina_updater::BackgroundWindows;
        let open = cx.windows();
        let mut has_main = false;
        let mut mini_expanded = None;
        for handle in open {
            if let Some((_, main)) = self.main.as_ref().filter(|(h, _)| *h == handle) {
                let quiet = handle
                    .update(cx, |_, win, cx| {
                        !MainWindow::foreground_for_updates(win)
                            && main
                                .upgrade()
                                .is_some_and(|m| m.read(cx).can_background_install(cx))
                    })
                    .ok()?;
                if !quiet {
                    return None;
                }
                has_main = true;
            } else if let Some((_, mini)) = self.mini.as_ref().filter(|(h, _)| *h == handle) {
                mini_expanded = Some(
                    handle
                        .update(cx, |_, win, cx| {
                            mini.upgrade()?.read(cx).background_update_state(win)
                        })
                        .ok()??,
                );
            } else {
                return None;
            }
        }
        Some(if has_main {
            BackgroundWindows::Main { mini_expanded }
        } else if let Some(expanded) = mini_expanded {
            BackgroundWindows::Mini { expanded }
        } else {
            BackgroundWindows::Tray
        })
    }

    #[cfg(debug_assertions)]
    pub(crate) fn save_preview(&self, cx: &mut App) {
        if std::env::var_os("PATINA_DEV_SESSION").is_none() {
            return;
        }
        let mut native = |handle: AnyWindowHandle| {
            handle
                .update(cx, |_, win, _| placement::hwnd(win).ok())
                .ok()
                .flatten()
        };
        let main = self.main.as_ref().and_then(|(h, _)| native(*h));
        let mini = self.mini.as_ref().and_then(|(h, _)| native(*h));
        if let Err(error) = crate::preview::PreviewWindows::capture(main, mini).save() {
            eprintln!("Save preview windows: {error}");
        }
    }

    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn with_test_main(main: (AnyWindowHandle, WeakEntity<MainWindow>)) -> Self {
        Self {
            main: Some(main),
            ..Default::default()
        }
    }

    pub(crate) fn refresh_tools(&self, cx: &mut App) {
        if let Some((_, view)) = &self.main {
            let _ = view.update(cx, |w, cx| w.refresh_tools(cx));
        }
    }
    pub(crate) fn update_changed(&self, snapshot: patina_updater::Snapshot, cx: &mut App) {
        if let Some((window, view)) = &self.main {
            let _ = window.update(cx, |_, win, cx| {
                view.update(cx, |w, cx| w.update_changed(snapshot, win, cx))
            });
        }
    }
    pub(crate) async fn show_dialog(
        &mut self,
        client: &Rc<crate::client::Client>,
        cx: &AsyncApp,
    ) -> bool {
        if self
            .main
            .as_ref()
            .is_none_or(|(_, v)| cx.update(|_| v.upgrade().is_none()))
        {
            self.open_main(client, MainTarget::Resume, cx).await;
        }
        if let Some((w, v)) = &self.main {
            return cx.update(|cx| {
                w.update(cx, |_, win, cx| {
                    v.update(cx, |v, cx| v.show_notice(win, cx))
                })
                .is_ok()
            });
        }
        false
    }
    pub(crate) fn refresh_notices(&self, cx: &mut App) {
        if let Some((_, n)) = &self.notice {
            let _ = n.update(cx, |n, cx| n.refresh(cx));
        }
        if let Some((_, v)) = &self.main {
            let _ = v.update(cx, |v, cx| v.refresh_notice(cx));
        }
    }
    pub(crate) async fn show_notice(
        &mut self,
        client: &Rc<crate::client::Client>,
        cx: &AsyncApp,
    ) -> bool {
        if let Some((_, view)) = &self.notice
            && cx.update(|cx| view.update(cx, |notice, cx| notice.refresh(cx)).is_ok())
        {
            return true;
        }
        if attach_graphics(cx).await {
            self.notice = cx.update(|cx| {
                crate::windows::notice::ToolNotice::open(client.clone(), cx)
                    .map_err(|e| eprintln!("Open tool notification: {e}"))
                    .ok()
            });
        }
        self.notice
            .as_ref()
            .is_some_and(|(_, v)| cx.update(|_| v.upgrade().is_some()))
    }
    pub(crate) async fn open_mini(
        &mut self,
        focus: impl Fn() -> bool,
        expanded: bool,
        preferences: patina_activity_model::views::mini::MiniPreferences,
        client: &Rc<crate::client::Client>,
        cx: &AsyncApp,
    ) {
        if let Some((handle, entity)) = &self.mini {
            let reopened = cx.update(|cx| {
                handle
                    .update(cx, |_, window, cx| {
                        let Some(view) = entity.upgrade() else {
                            return false;
                        };
                        view.update(cx, |mini, cx| mini.reopen(focus(), window, cx));
                        true
                    })
                    .unwrap_or(false)
            });
            if reopened {
                return;
            }
        }
        if !attach_graphics(cx).await {
            return;
        }
        cx.update(|cx| {
            self.mini = match Mini::open(cx, client.clone(), focus(), expanded, preferences) {
                Ok(window) => Some(window),
                Err(error) => {
                    eprintln!("open Mini: {error:#}");

                    None
                }
            };
        });
    }

    pub(crate) async fn open_main(
        &mut self,
        client: &Rc<crate::client::Client>,
        target: MainTarget,
        cx: &AsyncApp,
    ) {
        if let Some((handle, view)) = &self.main
            && cx
                .update(|cx| {
                    handle.update(cx, |_, window, cx| {
                        view.update(cx, |main, cx| main.reopen(target, window, cx))
                    })
                })
                .is_ok_and(|updated| updated.is_ok())
        {
            return;
        }
        let start = main::MainWindowOpen::prepare(client, target);
        if !attach_graphics(cx).await {
            return;
        }
        self.main = cx.update(|cx| {
            MainWindow::open_prepared(cx, client.clone(), start)
                .inspect_err(|error| eprintln!("open main window: {error:#}"))
                .ok()
        });
    }

    pub(crate) fn classification_changed(&self, cx: &mut App) {
        if let Some((_, view)) = &self.main {
            let _ = view.update(cx, |main, cx| main.classification_changed(cx));
        }
    }
    pub(crate) fn pause_changed(&self, cx: &mut App) {
        if let Some((handle, view)) = &self.main {
            let _ = handle.update(cx, |_, window, cx| {
                if window.is_window_active() {
                    let _ = view.update(cx, |main, cx| main.refresh(cx));
                }
            });
        }
        self.recording_changed(cx);
    }

    pub(crate) fn recording_changed(&self, cx: &mut App) {
        if let Some((_, view)) = &self.mini {
            let _ = view.update(cx, |mini, cx| mini.recording_changed(cx));
        }
    }
}

pub(crate) fn handle_close(window: &gpui_kit::Window, cx: &App) {
    // GPUI revokes its OLE drop target during teardown. Let it do so before Win32 destroys the HWND.
    window.on_window_should_close(cx, |window, _| {
        window.remove_window();
        false
    });
}

async fn attach_graphics(cx: &AsyncApp) -> bool {
    let attach = cx.update(|cx| {
        cx.graphical_environment().is_none().then(|| {
            cx.request_windowing(WindowingRequest::Windowed(GraphicalEnvironment::detect()))
        })
    });
    if let Some(task) = attach
        && let Err(error) = task.await
    {
        eprintln!("attach graphics: {error:#}");
        return false;
    }
    true
}

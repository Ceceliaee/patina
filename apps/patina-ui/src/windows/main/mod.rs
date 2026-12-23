mod navigation;
mod save_toast;
pub(crate) mod scale;
#[cfg(any(feature = "local-fix", not(feature = "distribution")))]
mod taskbar;
#[cfg(all(test, feature = "test-support"))]
mod tests;

use self::navigation::{LeaveTarget, PendingNavigation, PressedNavigation};
use crate::features::{
    about::{About, TitlebarAction},
    classification::{Classification, ClassificationCache},
    data::{DataCache, DataPage},
    history::{History, HistoryCache},
    page_controls::logo,
    settings::Settings,
    today::{Today, TodaySnapshot},
    tools::Tools,
};
use gpui_kit::{prelude::*, *};
pub(crate) use patina_activity_model::views::preferences::MainSection as Section;
use patina_desktop_protocol::MainTarget;
use patina_i18n::text;
pub(crate) use quietpro::MainLayout;
use quietpro::{Icon, IconControl, NavigationItemState, SIDEBAR_WIDTH, outer_frame};
use std::rc::Rc;

enum Page {
    Opening(Section),
    Tools(Entity<Tools>),
    About(Entity<About>),
    Settings(Entity<Settings>),
    Classification(Entity<Classification>),
    Today(Entity<Today>),
    History(Entity<History>),
    Data(Entity<DataPage>),
}

pub(super) struct MainWindowOpen {
    minimized: bool,
    section: Section,
    preview: Option<patina_desktop_protocol::PreviewPlacement>,
    tool_target: Option<patina_activity_model::ToolTarget>,
    data_cache: DataCache,
    classification_cache: ClassificationCache,
}

impl MainWindowOpen {
    fn new(client: &crate::client::Client, target: MainTarget) -> Self {
        let (section, tool_target) = match target {
            MainTarget::Resume | MainTarget::Minimized | MainTarget::RestorePreview(_) => {
                (client.navigation.get().section, None)
            }
            MainTarget::Today => (Section::Today, None),
            MainTarget::Tool(tool) => (Section::Tools, Some(tool)),
        };
        Self {
            minimized: matches!(target, MainTarget::Minimized),
            section,
            preview: if let MainTarget::RestorePreview(saved) = target {
                Some(saved)
            } else {
                None
            },
            tool_target,
            data_cache: Default::default(),
            classification_cache: Default::default(),
        }
    }

    pub(super) fn prepare(client: &crate::client::Client, target: MainTarget) -> Self {
        let mut start = Self::new(client, target);
        if start.section != Section::Data {
            start.data_cache.prepare_first_visit(client);
        }
        if start.section != Section::Classification {
            start.classification_cache.prepare_first_visit(client);
        }
        start
    }
}
impl Page {
    fn section(&self) -> Section {
        match self {
            Self::Opening(section) => *section,
            Self::Tools(_) => Section::Tools,
            Self::Classification(_) => Section::Classification,
            Self::Settings(_) => Section::Settings,
            Self::About(_) => Section::About,
            Self::Today(_) => Section::Today,
            Self::History(_) => Section::History,
            Self::Data(_) => Section::Data,
        }
    }
}
#[derive(Clone)]
pub(crate) struct Feedback(pub String);

pub(crate) struct Saved {
    pub show_toast: bool,
}

pub(crate) struct MainWindow {
    minimized_on_open: bool,
    awaiting_first_frame: bool,
    preview: Option<patina_desktop_protocol::PreviewPlacement>,
    save_toast: Option<save_toast::SaveToast>,
    notice: Option<Entity<crate::windows::notice::ToolNotice>>,
    tool_target: Option<patina_activity_model::ToolTarget>,
    pending: Option<PendingNavigation>,
    page_subscription: Option<Subscription>,
    edit_observer: Option<Subscription>,
    feedback_subscription: Option<Subscription>,
    had_unsaved_changes: bool,
    page: Page,
    update_status: Option<patina_updater::Snapshot>,
    update_dialog: Option<Entity<About>>,
    today_snapshot: Option<TodaySnapshot>,
    history_cache: HistoryCache,
    data_cache: DataCache,
    classification_cache: ClassificationCache,
    pressed: Option<PressedNavigation>,
    opening_page: Option<(Page, Subscription)>,
    client: Rc<crate::client::Client>,
}

impl MainWindow {
    pub(super) fn foreground_for_updates(win: &Window) -> bool {
        win.is_window_active() && win.is_visible()
    }

    fn report_foreground(&mut self, win: &Window) {
        let foreground = Self::foreground_for_updates(win);
        self.client.main_active(foreground);
        if !foreground {
            self.pressed = None;
        }
    }

    pub(super) fn can_background_install(&self, cx: &App) -> bool {
        !self.awaiting_first_frame
            && self.pending.is_none()
            && self.opening_page.is_none()
            && self
                .notice
                .as_ref()
                .is_none_or(|n| !n.read(cx).is_presented())
            && match &self.page {
                Page::Opening(_) => false,
                Page::About(v) => v.read(cx).can_background_install(),
                Page::Today(v) => v.read(cx).can_background_install(),
                Page::History(v) => v.read(cx).can_background_install(),
                Page::Data(v) => v.read(cx).can_background_install(),
                Page::Settings(v) => v.read(cx).can_background_install(cx),
                Page::Classification(v) => v.read(cx).can_background_install(cx),
                Page::Tools(v) => v.read(cx).can_background_install(),
            }
    }

    pub(crate) fn update_changed(
        &mut self,
        snapshot: patina_updater::Snapshot,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Page::About(view) = &self.page {
            view.update(cx, |about, cx| about.background_status(&snapshot, win, cx));
        }
        if let Some(view) = &self.update_dialog {
            view.update(cx, |about, cx| about.background_status(&snapshot, win, cx));
        }
        self.update_status = Some(snapshot);
        cx.notify();
    }

    fn cached_about_status(&self) -> Option<&patina_updater::Snapshot> {
        use patina_updater::Phase;
        self.update_status.as_ref().filter(|s| {
            matches!(
                s.phase,
                Phase::Idle | Phase::Current | Phase::Available | Phase::Ready
            )
        })
    }

    fn open_update(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some()
            || self.update_dialog.is_some()
            || matches!(self.page, Page::Opening(_) | Page::About(_))
        {
            return;
        }
        self.cancel_opening_page(cx);
        self.pressed = None;
        let Some(status) = self.update_status.clone().filter(|s| s.release.is_some()) else {
            return;
        };
        let dialog = cx.new(|cx| About::from_titlebar(self.client.clone(), status, win, cx));
        cx.subscribe_in(
            &dialog,
            win,
            |this, _, action: &TitlebarAction, win, cx| match action {
                TitlebarAction::Dismiss => {
                    this.update_dialog = None;
                    cx.notify();
                }
                TitlebarAction::Install => this.request_leave(LeaveTarget::InstallUpdate, win, cx),
            },
        )
        .detach();
        self.update_dialog = Some(dialog);
        cx.notify();
    }
    pub fn refresh_tools(&self, cx: &mut App) {
        match (&self.opening_page, &self.page) {
            (Some((Page::Tools(tools), _)), _) | (_, Page::Tools(tools)) => {
                tools.update(cx, |t, cx| t.tools_changed(cx));
            }
            _ => (),
        }
    }
    pub fn show_notice(&mut self, win: &Window, cx: &mut Context<Self>) {
        if let Some(n) = &self.notice {
            n.update(cx, |n, cx| n.refresh(cx));
        } else {
            self.notice = Some(cx.new(|cx| {
                crate::windows::notice::ToolNotice::embedded(self.client.clone(), win, cx)
            }));
        }
        cx.notify();
    }
    pub fn refresh_notice(&self, cx: &mut App) {
        if let Some(n) = &self.notice {
            n.update(cx, |n, cx| n.refresh(cx));
        }
    }
    fn show_after_frame(&self, win: &mut Window, cx: &mut Context<Self>) {
        let section = self.page.section();
        let view = cx.weak_entity();
        win.refresh();
        win.on_next_frame(move |win, cx| {
            // GPUI runs frame callbacks before drawing. Reveal after this frame's present.
            win.spawn(cx, async move |cx| {
                let _ = view.update_in(cx, |main, win, _| {
                    if !main.awaiting_first_frame
                        || main.page.section() != section
                        || main.opening_page.is_some()
                    {
                        return;
                    }
                    main.awaiting_first_frame = false;
                    if let Some(saved) = main.preview.take() {
                        if let Ok(hwnd) = super::placement::hwnd(win)
                            && let Err(error) = crate::preview::present(hwnd, saved)
                        {
                            eprintln!("Restore preview window: {error}");
                        }
                    } else if main.minimized_on_open {
                        use windows::Win32::UI::WindowsAndMessaging::{
                            SW_SHOWMINNOACTIVE, ShowWindow,
                        };
                        if let Ok(hwnd) = super::placement::hwnd(win) {
                            let _ = unsafe { ShowWindow(hwnd, SW_SHOWMINNOACTIVE) };
                        }
                    } else {
                        win.activate_window();
                    }
                });
            })
            .detach();
        });
        if let Ok(hwnd) = super::placement::hwnd(win)
            && let Err(error) = gpui_kit::platform::request_frame_before_show(hwnd)
        {
            eprintln!("Request first main window frame: {error}");
        }
    }
    pub(crate) fn classification_changed(&self, cx: &mut App) {
        if let Page::Classification(view) = &self.page {
            view.update(cx, |v, cx| v.external_change(cx));
        } else {
            self.refresh(cx);
        }
    }
    pub(crate) fn refresh(&self, cx: &mut App) {
        match &self.page {
            Page::Opening(_) => (),
            Page::Today(v) => v.update(cx, |v, cx| v.refresh(true, cx)),
            Page::History(v) => v.update(cx, |v, cx| v.refresh(cx)),
            Page::Data(v) => v.update(cx, |v, cx| v.refresh(cx)),
            Page::About(_) => (),
            Page::Tools(_) => (),
            Page::Settings(_) => (),
            Page::Classification(_) => (),
        }
    }
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn open(
        cx: &mut App,
        client: Rc<crate::client::Client>,
    ) -> Result<(AnyWindowHandle, WeakEntity<Self>)> {
        Self::open_at(cx, client, MainTarget::Resume)
    }
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn open_at(
        cx: &mut App,
        client: Rc<crate::client::Client>,
        target: MainTarget,
    ) -> Result<(AnyWindowHandle, WeakEntity<Self>)> {
        let start = MainWindowOpen::new(&client, target);
        Self::open_prepared(cx, client, start)
    }
    pub(super) fn open_prepared(
        cx: &mut App,
        client: Rc<crate::client::Client>,
        start: MainWindowOpen,
    ) -> Result<(AnyWindowHandle, WeakEntity<Self>)> {
        let MainWindowOpen {
            minimized,
            section,
            preview,
            tool_target,
            data_cache,
            classification_cache,
        } = start;
        let options = WindowOptions {
            show: false,
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(scale::WIDTH, scale::HEIGHT)
                    .map(|n| px(f32::from(n) * f32::from(client.window_scale.get()) / 100.)),
                cx,
            ))),
            titlebar: None,
            app_id: Some(crate::SHELL_APP_ID.into()),
            ..Default::default()
        };
        let (handle, view) = gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("Patina");
            #[cfg(any(feature = "local-fix", not(feature = "distribution")))]
            if let Ok(hwnd) = super::placement::hwnd(window)
                && let Err(error) = taskbar::set_window_icons(hwnd)
            {
                eprintln!("Set Patina taskbar icon: {error}");
            }
            window
                .observe_window_appearance(|_, cx| cx.refresh_windows())
                .detach();
            client.main_opened(window);
            let view = cx.new(|_| Self {
                minimized_on_open: minimized,
                awaiting_first_frame: true,
                preview,
                page: Page::Opening(section),
                update_status: None,
                update_dialog: None,
                today_snapshot: None,
                history_cache: HistoryCache::default(),
                data_cache,
                opening_page: None,
                classification_cache,
                pressed: None,
                pending: None,
                page_subscription: None,
                edit_observer: None,
                feedback_subscription: None,
                had_unsaved_changes: false,
                tool_target,
                notice: None,
                save_toast: None,
                client,
            });
            view.update(cx, |_, cx| {
                // A minimized window can stay active when there is no other
                // window to activate. Windows then reports only a visibility change.
                cx.observe_window_activation(window, |main, win, _| main.report_foreground(win))
                    .detach();
                cx.observe_window_visibility(window, |main, _, win, _| main.report_foreground(win))
                    .detach();
            });
            let close = view.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                let _ = close.update(cx, |main, cx| {
                    main.request_leave(LeaveTarget::Close, window, cx)
                });
                false
            });
            view.update(cx, |main, cx| main.switch(section, window, cx));
            view
        })?;
        handle.update(cx, |_, win, cx| {
            let result = view.update(cx, |main, cx| main.observe_window_scale(win, cx));
            if result.is_err() {
                win.remove_window();
            }
            result
        })??;
        Ok((handle, view.downgrade()))
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.client.palette(window);
        let label = |key| text(self.client.locale.get(), key);
        let client = self.client.clone();
        let scale = MainLayout::for_window(window).scale;
        let scaled = |value: f32| px(value * scale);
        let zoom = if window.is_maximized() {
            ("accessibility.titleBar.restore", Icon::Minimize2)
        } else {
            ("accessibility.titleBar.maximize", Icon::Maximize2)
        };
        let caption_button = |id, key, icon| {
            super::caption::Caption::Main(scale).button(id, label(key), icon, colors)
        };
        let shortcuts = self.client.shortcut_buttons(colors, scale);
        let titlebar = div()
            .relative()
            .h(scaled(super::caption::MAIN_TITLEBAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .pl(scaled(12.))
            .gap(scaled(8.))
            .text_size(scaled(14.))
            .child(
                div()
                    .h_full()
                    .flex()
                    .items_center()
                    .window_control_area(WindowControlArea::Drag)
                    .gap(scaled(8.))
                    .font_weight(FontWeight::BOLD)
                    .child(logo(scaled(18.), window, cx))
                    .child("Patina"),
            )
            .when(
                !matches!(self.page, Page::About(_))
                    && self.update_status.as_ref().is_some_and(|s| {
                        s.release.is_some()
                            && (!s.can_update_automatically()
                                || s.phase == patina_updater::Phase::Failed)
                    }),
                |bar| {
                    let caption = label("update.sidebarEntry");
                    bar.child(
                        gpui_kit::base::Button::new("titlebar-update")
                            .accessibility_label(caption.clone())
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(scaled(4.))
                            .h(scaled(24.))
                            .px(scaled(8.))
                            .rounded(scaled(5.))
                            .text_size(scaled(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.accent)
                            .bg(colors.accent.opacity(0.10))
                            .hover(move |b| b.bg(colors.accent.opacity(0.17)))
                            .active(move |b| b.bg(colors.accent.opacity(0.22)))
                            .focus_visible(move |b| b.border_1().border_color(colors.secondary))
                            .child(
                                quietpro::glyph(Icon::CircleArrowUp, colors.accent)
                                    .size(scaled(14.)),
                            )
                            .child(caption)
                            .on_click(cx.listener(|this, _, win, cx| this.open_update(win, cx))),
                    )
                },
            )
            .child(
                div()
                    .h_full()
                    .flex_1()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                quietpro::icon_actions()
                    .when(!shortcuts.is_empty(), |actions| {
                        actions.children(shortcuts).child(
                            quietpro::vertical_divider(colors)
                                .id("titlebar-shortcut-divider")
                                .role(Role::Splitter)
                                .aria_orientation(Orientation::Vertical)
                                .h(scaled(24.))
                                .mx(scaled(4.)),
                        )
                    })
                    .child(
                        caption_button("mini", "miniWindow.open", Icon::AppWindow).on_click(
                            move |_, _, _| {
                                client.open(patina_desktop_protocol::Target::Mini { focus: true });
                            },
                        ),
                    )
                    .child(
                        caption_button("minimize", "accessibility.titleBar.minimize", Icon::Minus)
                            .on_click(|_, win, _| win.minimize_window()),
                    )
                    .child(
                        caption_button("zoom", zoom.0, zoom.1)
                            .on_click(|_, win, _| win.zoom_window()),
                    )
                    .child(
                        caption_button("close", "accessibility.titleBar.close", Icon::X)
                            .on_mouse_down(MouseButton::Left, |_, win, _| win.prevent_default())
                            .on_click(cx.listener(|this, _, win, cx| {
                                this.request_leave(LeaveTarget::Close, win, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(1.))
                    .bg(colors.border),
            );
        let labels = self.client.navigation.get().sidebar_labels;
        let rail = quietpro::navigation_rail(scale)
            .on_key_down(|event, window, cx| {
                let key = &event.keystroke;
                if key.key == "tab"
                    && !key.modifiers.control
                    && !key.modifiers.alt
                    && !key.modifiers.platform
                {
                    if key.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                    cx.stop_propagation();
                }
            })
            .child(
                div()
                    .h(scaled(56.))
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(scaled(8.))
                    .child(logo(scaled(28.), window, cx)),
            )
            .children(
                [
                    (Section::Today, "dashboard.title", Icon::Monitor),
                    (Section::History, "history.title", Icon::Clock),
                    (Section::Data, "data.title", Icon::ChartSpline),
                    (Section::Classification, "mapping.title", Icon::Shapes),
                    (Section::Tools, "tools.title", Icon::ToolCase),
                    (Section::Settings, "settings.title", Icon::Settings2),
                    (Section::About, "about.title", Icon::Info),
                ]
                .map(|(section, k, icon)| {
                    let state = if self.page.section() == section {
                        NavigationItemState::Selected
                    } else if self
                        .opening_page
                        .as_ref()
                        .is_some_and(|(page, _)| page.section() == section)
                    {
                        NavigationItemState::Opening
                    } else {
                        NavigationItemState::Idle
                    };
                    quietpro::navigation_item(k, label(k), icon, labels, state, colors, scale)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |main, _, win, cx| {
                                if main.dirty(cx) {
                                    win.prevent_default();
                                } else if state == NavigationItemState::Idle {
                                    main.prepare_on_press(section, win, cx);
                                }
                            }),
                        )
                        .when(state == NavigationItemState::Idle, |button| {
                            button
                                .on_mouse_up_out(
                                    MouseButton::Left,
                                    cx.listener(move |main, _, _, _| main.cancel_press(section)),
                                )
                                .on_mouse_exit(
                                    cx.listener(move |main, _, _, _| main.cancel_press(section)),
                                )
                        })
                        .on_click(
                            cx.listener(move |this, _, win, cx| this.select(section, win, cx)),
                        )
                }),
            )
            .child(div().flex_1())
            .child(
                IconControl::new(
                    "nav-labels",
                    label("accessibility.sidebar.navigationLabels"),
                    Icon::Menu,
                )
                .scaled(scale)
                .with_tooltip_text(label(if labels {
                    "accessibility.sidebar.hideNavigationLabels"
                } else {
                    "accessibility.sidebar.showNavigationLabels"
                }))
                .toggle(colors, labels, {
                    let view = cx.weak_entity();
                    move |next, _, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.client.remember_navigation(
                                patina_desktop_protocol::MainNavigation {
                                    sidebar_labels: next,
                                    ..this.client.navigation.get()
                                },
                            );
                            cx.notify();
                        });
                    }
                }),
            );
        let shell = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.chrome)
            .text_color(colors.text)
            .text_size(px(14.))
            .child(titlebar)
            .child(
                quietpro::shell_content(scale)
                    .child(
                        outer_frame(colors)
                            .w(scaled(SIDEBAR_WIDTH))
                            .flex_none()
                            .child(rail),
                    )
                    .child(outer_frame(colors).flex_1().child(match &self.page {
                        Page::Opening(_) => div().into_any_element(),
                        Page::Today(v) => v.clone().into_any_element(),
                        Page::History(v) => v.clone().into_any_element(),
                        Page::Data(v) => v.clone().into_any_element(),
                        Page::About(v) => v.clone().into_any_element(),
                        Page::Settings(v) => v.clone().into_any_element(),
                        Page::Classification(v) => v.clone().into_any_element(),
                        Page::Tools(v) => v.clone().into_any_element(),
                    })),
            );
        if let Some(prompt) = &self.pending {
            use gpui_kit::base::TestSupportExt;
            let weak = cx.weak_entity();
            use quietpro::heading;
            let editable = !self.saving(cx);
            let actions = quietpro::scaled_dialog_actions(scale)
                .child(
                    quietpro::scaled_text_button(
                        "keep-editing",
                        label("common.cancel"),
                        colors,
                        true,
                        scale,
                    )
                    .on_click(cx.listener(|t, _, win, cx| t.keep_editing(win, cx))),
                )
                .child(
                    quietpro::scaled_text_button(
                        "discard-edits",
                        label("app.discardChanges"),
                        colors,
                        editable,
                        scale,
                    )
                    .on_click(cx.listener(|t, _, win, cx| t.discard(win, cx))),
                )
                .child(
                    quietpro::scaled_text_button(
                        "save-before-switch",
                        label("common.save"),
                        colors,
                        match &self.page {
                            Page::Settings(view) => view.read(cx).can_save(),
                            _ => editable,
                        },
                        scale,
                    )
                    .on_click(cx.listener(|t, _, win, cx| t.save_before_leaving(win, cx))),
                );
            let content = quietpro::scaled_dialog_surface(colors, window.viewport_size(), scale)
                .id("unsaved-confirmation")
                .test_support()
                .max_w(
                    (window.viewport_size().width - scaled(2. * quietpro::DIALOG_WINDOW_MARGIN))
                        .min(scaled(480.)),
                )
                .child(heading(label("app.unsavedConfirmTitle")).text_size(scaled(16.)))
                .child(label("app.unsavedConfirmBody"))
                .child(actions);
            return shell.child(quietpro::modal_dialog(
                label("app.unsavedConfirmTitle"),
                prompt.dialog_focus.clone(),
                content,
                move |win, cx| {
                    let _ = weak.update(cx, |t, cx| t.keep_editing(win, cx));
                },
                cx,
            ));
        }
        shell
            .children(self.render_save_toast(colors, scale, cx))
            .children(self.update_dialog.clone())
            .children(self.notice.clone())
    }
}

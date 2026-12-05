use crate::features::{
    about::{About, StatusRead, TitlebarAction},
    classification::{Classification, ClassificationCache, PressedClassification},
    data::{DataCache, DataPage, OpenHistoryDay},
    history::{History, HistoryCache, PressedHistory},
    page_controls::logo,
    settings::{PreferencesRead, Settings},
    today::{PressedToday, Today, TodaySnapshot},
    tools::Tools,
};

use gpui_kit::{prelude::*, *};
pub(crate) use patina_activity_model::views::preferences::MainSection as Section;
use patina_desktop_protocol::MainTarget;
use patina_i18n::text;
use quietpro::{Icon, IconControl, NavigationItemState};
use std::rc::Rc;
#[cfg(all(test, feature = "test-support"))]
mod tests;

use quietpro::{SHELL_PADDING, SIDEBAR_WIDTH, outer_frame};

pub(crate) fn page_width(viewport_width: Pixels) -> Pixels {
    viewport_width - px(2. * SHELL_PADDING + SIDEBAR_WIDTH + quietpro::CARD_GAP)
}

enum Page {
    Opening(Section),
    Tools(Entity<Tools>),
    About(Entity<About>),
    Settings(Entity<Settings>),
    Classification(Entity<crate::features::classification::Classification>),
    Today(Entity<Today>),
    History(Entity<History>),
    Data(Entity<crate::features::data::DataPage>),
}

enum PressedNavigation {
    Today(PressedToday),
    History(PressedHistory),
    Classification(PressedClassification),
    Settings(PreferencesRead),
    About(StatusRead),
}

impl PressedNavigation {
    fn section(&self) -> Section {
        match self {
            Self::Today(_) => Section::Today,
            Self::History(_) => Section::History,
            Self::Classification(_) => Section::Classification,
            Self::Settings(_) => Section::Settings,
            Self::About(_) => Section::About,
        }
    }
}

pub(super) struct MainWindowOpen {
    section: Section,
    preview: Option<patina_desktop_protocol::PreviewPlacement>,
    tool_target: Option<patina_activity_model::ToolTarget>,
    data_cache: DataCache,
    classification_cache: ClassificationCache,
}

impl MainWindowOpen {
    fn new(client: &crate::client::Client, target: MainTarget) -> Self {
        let (section, tool_target) = match target {
            MainTarget::Resume | MainTarget::RestorePreview(_) => {
                (client.navigation.get().section, None)
            }
            MainTarget::Today => (Section::Today, None),
            MainTarget::Tool(tool) => (Section::Tools, Some(tool)),
        };
        Self {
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
mod save_toast;
pub(crate) mod scale;
#[cfg(any(feature = "local-fix", not(feature = "distribution")))]
mod taskbar;
#[derive(Clone, Copy)]
enum LeaveTarget {
    Page(Section),
    Close,
    InstallUpdate,
}
struct PendingNavigation {
    target: LeaveTarget,
    waiting_for_save: bool,
    dialog_focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
}
pub(crate) struct MainWindow {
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
            || matches!(self.page, Page::Opening(_))
        {
            return;
        }
        self.cancel_opening_page(cx);
        self.pressed = None;
        if let Page::About(view) = &self.page {
            view.update(cx, |about, cx| about.open_update(win, cx));
            return;
        }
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
                tools.update(cx, |t, cx| t.background_refresh(cx));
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
    pub(crate) fn reopen(&mut self, target: MainTarget, win: &mut Window, cx: &mut Context<Self>) {
        if matches!(target, MainTarget::RestorePreview(_)) {
            return;
        }
        self.preview = None;
        if !matches!(self.page, Page::Opening(_)) {
            win.activate_window();
        }
        match target {
            MainTarget::Resume | MainTarget::RestorePreview(_) => {}
            MainTarget::Today => {
                self.tool_target = None;
                self.select(Section::Today, win, cx);
            }
            MainTarget::Tool(tool) => {
                self.tool_target = Some(tool);
                if matches!(self.opening_page, Some((Page::Tools(_), _))) {
                    self.cancel_opening_page(cx);
                }
                if self.page.section() == Section::Tools {
                    self.switch(Section::Tools, win, cx);
                } else {
                    self.select(Section::Tools, win, cx);
                }
            }
        }
    }
    fn dirty(&self, cx: &App) -> bool {
        match &self.page {
            Page::Classification(v) => v.read(cx).dirty(cx),
            Page::Settings(v) => v.read(cx).dirty(),
            _ => false,
        }
    }
    fn prepare_on_press(&mut self, section: Section, win: &mut Window, cx: &mut Context<Self>) {
        if self.dirty(cx)
            || self.pending.is_some()
            || self.opening_page.is_some()
            || self
                .pressed
                .as_ref()
                .is_some_and(|p| p.section() == section)
        {
            return;
        }
        self.pressed = match section {
            Section::Today => {
                Today::prepare_on_press(self.client.clone(), self.today_snapshot.as_ref(), cx)
                    .map(PressedNavigation::Today)
            }
            Section::History => History::prepare_on_press(
                self.client.clone(),
                &self.history_cache,
                chrono::Local::now().timestamp_millis(),
                cx,
            )
            .map(PressedNavigation::History),
            Section::Classification => self
                .classification_cache
                .prepare_on_press(self.client.clone(), win, cx)
                .map(PressedNavigation::Classification),
            Section::Settings => Some(PressedNavigation::Settings(Box::pin(
                self.client.preferences(),
            ))),
            Section::About if self.cached_about_status().is_none() => {
                Some(PressedNavigation::About(Box::pin(
                    self.client.update(patina_updater::Request::Status),
                )))
            }
            _ => None,
        };
    }

    fn cancel_press(&mut self, section: Section) {
        if self
            .pressed
            .as_ref()
            .is_some_and(|p| p.section() == section)
        {
            self.pressed = None;
        }
    }
    pub(crate) fn select(&mut self, section: Section, win: &mut Window, cx: &mut Context<Self>) {
        if self
            .pressed
            .as_ref()
            .is_some_and(|p| p.section() != section)
        {
            self.pressed = None;
        }
        if let Some((page, _)) = &self.opening_page {
            if section == page.section() {
                return;
            }
            self.cancel_opening_page(cx);
        }
        if self.page.section() == section && !matches!(self.page, Page::Opening(_)) {
            return;
        }
        self.request_leave(LeaveTarget::Page(section), win, cx);
    }
    fn request_leave(&mut self, target: LeaveTarget, win: &mut Window, cx: &mut Context<Self>) {
        if self.dirty(cx) {
            self.pressed = None;
            if self.pending.is_none() {
                let previous_focus = win.focused(cx);
                let dialog_focus = cx.focus_handle();
                win.focus(&dialog_focus, cx);
                self.pending = Some(PendingNavigation {
                    target,
                    waiting_for_save: self.saving(cx),
                    dialog_focus,
                    previous_focus,
                });
                cx.notify();
            }
            return;
        }
        self.finish_leave(target, win, cx);
    }
    fn finish_leave(&mut self, target: LeaveTarget, win: &mut Window, cx: &mut Context<Self>) {
        match target {
            LeaveTarget::Page(section) => self.switch(section, win, cx),
            LeaveTarget::Close => self.client.close_main(win),
            LeaveTarget::InstallUpdate => {
                if let Some(view) = &self.update_dialog {
                    view.update(cx, |about, cx| about.install(win, cx));
                }
                cx.notify();
            }
        }
    }
    fn saving(&self, cx: &App) -> bool {
        match &self.page {
            Page::Settings(view) => view.read(cx).saving(),
            Page::Classification(view) => view.read(cx).saving(),
            _ => false,
        }
    }
    fn discard(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.saving(cx) {
            return;
        }
        if let Some(prompt) = self.pending.take() {
            match &self.page {
                Page::Settings(v) => v.update(cx, |v, cx| v.reset(win, cx)),
                Page::Classification(v) => v.update(cx, |v, cx| v.discard(cx)),
                _ => (),
            }
            self.finish_leave(prompt.target, win, cx);
        }
    }
    fn save_before_leaving(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = &mut self.pending {
            prompt.waiting_for_save = true;
        }
        match &self.page {
            Page::Settings(v) => v.update(cx, |v, cx| v.save(cx)),
            Page::Classification(v) => v.update(cx, |v, cx| v.save(cx)),
            _ => (),
        }
        if !self.saving(cx) {
            self.keep_editing(win, cx);
        }
    }
    fn refresh_leave_prompt(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = &self.pending {
            if prompt.waiting_for_save && !self.saving(cx) && self.dirty(cx) {
                self.keep_editing(win, cx);
            } else {
                cx.notify();
            }
        }
    }
    fn keep_editing(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = self.pending.take() {
            self.tool_target = None;
            if let Some(previous) = prompt.previous_focus {
                win.focus(&previous, cx);
            }
            cx.notify();
        }
    }
    fn leave_page(&mut self, cx: &mut Context<Self>) {
        self.page_subscription = None;
        self.edit_observer = None;
        self.feedback_subscription = None;
        self.update_edit_toast(false, cx);
        if let Page::About(view) = &self.page {
            self.update_status = view.read(cx).status().cloned();
        }
        if let Page::Today(view) = &self.page {
            self.today_snapshot = view.update(cx, |today, _| today.snapshot.take());
        }
        if let Page::History(view) = &self.page {
            self.history_cache = view.update(cx, |history, _| history.take_cache());
        }
        if let Page::Data(view) = &self.page {
            self.data_cache = view.update(cx, |data, _| data.take_cache());
        }
        if let Page::Classification(view) = &self.page {
            self.classification_cache = view.update(cx, |v, _| v.take_cache());
        }
    }
    fn cancel_opening_page(&mut self, cx: &mut Context<Self>) {
        if let Some((page, _)) = self.opening_page.take() {
            match page {
                Page::History(view) => self.history_cache = view.update(cx, |v, _| v.take_cache()),
                Page::Data(view) => self.data_cache = view.update(cx, |v, _| v.take_cache()),
                Page::Classification(view) => {
                    self.classification_cache = view.update(cx, |v, _| v.take_cache())
                }
                _ => {}
            }
            cx.notify();
        }
    }
    fn open_history(&mut self, date: i64, win: &mut Window, cx: &mut Context<Self>) {
        self.pressed = None;
        self.open_history_after_press(date, None, win, cx);
    }
    fn open_history_after_press(
        &mut self,
        date: i64,
        press: Option<PressedHistory>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_opening_page(cx);
        let view = press
            .and_then(|p| p.into_history(&self.client, date, &mut self.history_cache, win, cx))
            .unwrap_or_else(|| {
                cx.new(|cx| {
                    History::new(self.client.clone(), date, None, win, cx)
                        .with_cache(std::mem::take(&mut self.history_cache))
                })
            });
        self.open_when_ready(view, History::ready_to_present, Page::History, win, cx);
    }
    fn open_when_ready<T: 'static>(
        &mut self,
        view: Entity<T>,
        ready: fn(&T) -> bool,
        page: fn(Entity<T>) -> Page,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ready(view.read(cx)) {
            self.present_page(page(view), win, cx);
            return;
        }
        let subscription = cx.observe_in(&view, win, move |this, view, win, cx| {
            if ready(view.read(cx)) {
                this.present_page(page(view), win, cx);
            }
        });
        self.opening_page = Some((page(view), subscription));
        cx.notify();
    }
    fn present_page(&mut self, page: Page, win: &mut Window, cx: &mut Context<Self>) {
        if self.dirty(cx) {
            self.cancel_opening_page(cx);
            return;
        }
        self.opening_page = None;
        self.leave_page(cx);
        if let Page::About(view) = &page {
            self.feedback_subscription =
                Some(cx.subscribe(view, |this, _, event: &Feedback, cx| {
                    this.show_result(event.0.clone(), cx);
                }));
        }
        if let Page::Settings(view) = &page {
            self.edit_observer = Some(cx.observe_in(view, win, |this, view, win, cx| {
                this.update_edit_toast(view.read(cx).dirty(), cx);
                this.refresh_leave_prompt(win, cx);
            }));
            self.feedback_subscription =
                Some(cx.subscribe(view, |this, _, event: &Feedback, cx| {
                    this.show_result(event.0.clone(), cx);
                }));
            self.page_subscription = Some(cx.subscribe_in(view, win, Self::page_saved));
        }
        if let Page::Classification(view) = &page {
            self.edit_observer = Some(cx.observe_in(view, win, |this, view, win, cx| {
                this.update_edit_toast(view.read(cx).has_unsaved_changes(cx), cx);
                this.refresh_leave_prompt(win, cx);
            }));
            self.feedback_subscription =
                Some(cx.subscribe(view, |this, _, event: &Feedback, cx| {
                    this.show_result(event.0.clone(), cx);
                }));
            self.page_subscription = Some(cx.subscribe_in(view, win, Self::page_saved));
        }
        if let Page::Data(view) = &page {
            self.page_subscription =
                Some(
                    cx.subscribe_in(view, win, |this, _, event: &OpenHistoryDay, win, cx| {
                        this.open_history(event.0, win, cx);
                    }),
                );
        }
        let show_window = matches!(self.page, Page::Opening(section) if section != Section::Today);
        self.client
            .remember_navigation(patina_desktop_protocol::MainNavigation {
                section: page.section(),
                ..self.client.navigation.get()
            });
        self.page = page;
        cx.notify();
        if let Some(saved) = self.preview.take() {
            if let Ok(hwnd) = super::placement::hwnd(win)
                && let Err(error) = crate::preview::present(hwnd, saved)
            {
                eprintln!("Restore preview window: {error}");
            }
        } else if show_window {
            win.activate_window();
        }
    }
    fn page_saved<T>(
        &mut self,
        _: &Entity<T>,
        event: &Saved,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.show_toast {
            self.show_save_toast(cx);
        }
        if let Some(prompt) = self.pending.take() {
            self.finish_leave(prompt.target, win, cx);
        }
    }
    fn switch(&mut self, section: Section, win: &mut Window, cx: &mut Context<Self>) {
        let pressed = self.pressed.take();
        match section {
            Section::Tools => {
                self.cancel_opening_page(cx);
                let view =
                    cx.new(|cx| Tools::new(self.client.clone(), self.tool_target.take(), cx));
                self.open_when_ready(view, Tools::ready_to_present, Page::Tools, win, cx);
            }
            Section::About => {
                self.cancel_opening_page(cx);
                let read = match pressed {
                    Some(PressedNavigation::About(read)) => Some(read),
                    _ => None,
                };
                let view = cx.new(|cx| {
                    About::new(
                        self.client.clone(),
                        self.cached_about_status().cloned(),
                        read,
                        win,
                        cx,
                    )
                });
                self.open_when_ready(view, About::ready_to_present, Page::About, win, cx);
            }
            Section::Settings => {
                self.cancel_opening_page(cx);
                let read = match pressed {
                    Some(PressedNavigation::Settings(read)) => read,
                    _ => Box::pin(self.client.preferences()),
                };
                let view = cx.new(|cx| Settings::new(self.client.clone(), read, win, cx));
                self.open_when_ready(view, Settings::ready_to_present, Page::Settings, win, cx);
            }
            Section::Classification => {
                self.cancel_opening_page(cx);
                let view = match pressed {
                    Some(PressedNavigation::Classification(press)) => {
                        press.into_page(&self.client, win, cx)
                    }
                    _ => None,
                }
                .unwrap_or_else(|| {
                    cx.new(|cx| {
                        Classification::new(
                            self.client.clone(),
                            std::mem::take(&mut self.classification_cache),
                            win,
                            cx,
                        )
                    })
                });
                self.open_when_ready(
                    view,
                    Classification::ready_to_present,
                    Page::Classification,
                    win,
                    cx,
                );
            }
            Section::History => {
                let read = match pressed {
                    Some(PressedNavigation::History(read)) => Some(read),
                    _ => None,
                };
                self.open_history_after_press(
                    chrono::Local::now().timestamp_millis(),
                    read,
                    win,
                    cx,
                );
            }
            Section::Today => {
                self.cancel_opening_page(cx);
                let read = match pressed {
                    Some(PressedNavigation::Today(read)) => Some(read),
                    _ => None,
                };
                let snapshot = self.today_snapshot.take();
                let view = read
                    .and_then(|p| p.into_today(&self.client, win, cx))
                    .unwrap_or_else(|| {
                        cx.new(|cx| Today::new(win, self.client.clone(), snapshot, cx))
                    });
                if matches!(self.page, Page::Opening(Section::Today)) {
                    self.present_page(Page::Today(view), win, cx);
                } else {
                    self.open_when_ready(view, Today::ready_to_present, Page::Today, win, cx);
                }
            }
            Section::Data => {
                self.cancel_opening_page(cx);
                let view = cx.new(|cx| {
                    DataPage::new(
                        self.client.clone(),
                        std::mem::take(&mut self.data_cache),
                        win,
                        cx,
                    )
                });
                self.open_when_ready(view, DataPage::ready_to_present, Page::Data, win, cx);
            }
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
            section,
            preview,
            tool_target,
            data_cache,
            classification_cache,
        } = start;
        let options = WindowOptions {
            show: preview.is_none() && section == Section::Today,
            focus: preview.is_none() && section == Section::Today,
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
                cx.observe_window_activation(window, |main, win, _| {
                    if !win.is_window_active() {
                        main.pressed = None;
                    }
                })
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
        let zoom = if window.is_maximized() {
            ("accessibility.titleBar.restore", Icon::Minimize2)
        } else {
            ("accessibility.titleBar.maximize", Icon::Maximize2)
        };
        let caption_button =
            |id, key, icon| super::caption::Caption::Main.button(id, label(key), icon, colors);
        let shortcuts = self.client.shortcut_buttons(colors);
        let titlebar = div()
            .relative()
            .h(px(super::caption::MAIN_TITLEBAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .pl(px(12.))
            .gap(px(8.))
            .child(
                div()
                    .h_full()
                    .flex()
                    .items_center()
                    .window_control_area(WindowControlArea::Drag)
                    .gap(px(8.))
                    .font_weight(FontWeight::BOLD)
                    .child(logo(px(18.), window, cx))
                    .child("Patina"),
            )
            .when(
                self.update_status
                    .as_ref()
                    .is_some_and(|s| s.release.is_some()),
                |bar| {
                    let caption = label("update.sidebarEntry");
                    bar.child(
                        gpui_kit::base::Button::new("titlebar-update")
                            .accessibility_label(caption.clone())
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .h(px(24.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.accent)
                            .bg(colors.accent.opacity(0.10))
                            .hover(move |b| b.bg(colors.accent.opacity(0.17)))
                            .active(move |b| b.bg(colors.accent.opacity(0.22)))
                            .focus_visible(move |b| b.border_1().border_color(colors.secondary))
                            .child(quietpro::glyph(Icon::CircleArrowUp, colors.accent))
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
                                .h(px(24.))
                                .mx(px(4.)),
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
        let rail = quietpro::navigation_rail()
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
                    .h(px(56.))
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(px(8.))
                    .child(logo(px(28.), window, cx)),
            )
            .children(
                [
                    (Section::Today, "dashboard.title", Icon::Monitor),
                    (Section::History, "history.title", Icon::Clock),
                    (Section::Data, "data.title", Icon::ChartSpline),
                    (Section::Classification, "mapping.title", Icon::Sparkles),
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
                    quietpro::navigation_item(k, label(k), icon, labels, state, colors)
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
                quietpro::shell_content()
                    .child(
                        outer_frame(colors)
                            .w(px(SIDEBAR_WIDTH))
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
            let actions = quietpro::dialog_actions()
                .child(
                    quietpro::text_button("keep-editing", label("common.cancel"), colors, true)
                        .on_click(cx.listener(|t, _, win, cx| t.keep_editing(win, cx))),
                )
                .child(
                    quietpro::text_button(
                        "discard-edits",
                        label("app.discardChanges"),
                        colors,
                        editable,
                    )
                    .on_click(cx.listener(|t, _, win, cx| t.discard(win, cx))),
                )
                .child(
                    quietpro::text_button(
                        "save-before-switch",
                        label("common.save"),
                        colors,
                        editable,
                    )
                    .on_click(cx.listener(|t, _, win, cx| t.save_before_leaving(win, cx))),
                );
            let content = quietpro::dialog_surface(colors, window.viewport_size())
                .id("unsaved-confirmation")
                .test_support()
                .max_w((window.viewport_size().width - px(48.)).min(px(480.)))
                .child(heading(label("app.unsavedConfirmTitle")))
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
            .children(self.render_save_toast(colors, cx))
            .children(self.update_dialog.clone())
            .children(self.notice.clone())
    }
}

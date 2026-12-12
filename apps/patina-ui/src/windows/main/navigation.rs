use super::{Feedback, MainWindow, Page, Saved, Section};
use crate::features::{
    about::{About, StatusRead},
    classification::{Classification, PressedClassification},
    data::{DataPage, OpenHistoryDay},
    history::{History, PressedHistory},
    settings::{PreferencesRead, Settings},
    today::{PressedToday, Today},
    tools::Tools,
};
use gpui_kit::{prelude::*, *};
use patina_desktop_protocol::MainTarget;

pub(super) enum PressedNavigation {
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

#[derive(Clone, Copy)]
pub(super) enum LeaveTarget {
    Page(Section),
    Close,
    InstallUpdate,
}
pub(super) struct PendingNavigation {
    target: LeaveTarget,
    waiting_for_save: bool,
    pub(super) dialog_focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
}

impl MainWindow {
    pub(crate) fn reopen(&mut self, target: MainTarget, win: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            target,
            MainTarget::RestorePreview(_) | MainTarget::Minimized
        ) {
            return;
        }
        self.preview = None;
        self.minimized_on_open = false;
        if !self.awaiting_first_frame {
            win.activate_window();
        }
        match target {
            MainTarget::Resume | MainTarget::Minimized | MainTarget::RestorePreview(_) => {}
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
    pub(super) fn dirty(&self, cx: &App) -> bool {
        match &self.page {
            Page::Classification(v) => v.read(cx).dirty(cx),
            Page::Settings(v) => v.read(cx).dirty(),
            _ => false,
        }
    }
    pub(super) fn prepare_on_press(
        &mut self,
        section: Section,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn cancel_press(&mut self, section: Section) {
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
            if self.awaiting_first_frame {
                self.show_after_frame(win, cx);
            }
            return;
        }
        self.request_leave(LeaveTarget::Page(section), win, cx);
    }
    pub(super) fn request_leave(
        &mut self,
        target: LeaveTarget,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
    pub(super) fn saving(&self, cx: &App) -> bool {
        match &self.page {
            Page::Settings(view) => view.read(cx).saving(),
            Page::Classification(view) => view.read(cx).saving(),
            _ => false,
        }
    }
    pub(super) fn discard(&mut self, win: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn save_before_leaving(&mut self, win: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn keep_editing(&mut self, win: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn cancel_opening_page(&mut self, cx: &mut Context<Self>) {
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
        self.client
            .remember_navigation(patina_desktop_protocol::MainNavigation {
                section: page.section(),
                ..self.client.navigation.get()
            });
        self.page = page;
        cx.notify();
        if self.awaiting_first_frame {
            self.show_after_frame(win, cx);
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
    pub(super) fn switch(&mut self, section: Section, win: &mut Window, cx: &mut Context<Self>) {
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
                let ready = if matches!(self.page, Page::Opening(_)) {
                    view.update(cx, Settings::wait_for_restore);
                    Settings::ready_to_restore
                } else {
                    Settings::ready_to_present
                };
                self.open_when_ready(view, ready, Page::Settings, win, cx);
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
                self.open_when_ready(view, Today::ready_to_present, Page::Today, win, cx);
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
}

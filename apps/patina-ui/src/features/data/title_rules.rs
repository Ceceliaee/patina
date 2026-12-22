use super::*;
use gpui_kit::base::{Button, TestSupportExt};
use patina_activity_model::window_titles::{BlockedTitle, TitleRuleEdit};
use quietpro::Palette;

mod app_actions;
mod manager;

enum Screen {
    Manage,
    Purge(BlockedTitle, TitleRuleEdit),
}

enum ReadFailure {
    List,
    History,
}

pub(super) struct RuleControls {
    screen: Option<Screen>,
    rows: Option<Vec<BlockedTitle>>,
    reading: Option<Task<()>>,
    history: Option<Task<()>>,
    read_failure: Option<ReadFailure>,
    save_failed: bool,
    saving: bool,
    focus: FocusHandle,
    confirm_focus: FocusHandle,
    close: FocusHandle,
    cancel: FocusHandle,
    manager: FocusHandle,
    purge_focus: FocusHandle,
    last_purge: Option<(String, String, TitleRuleEdit)>,
    capture_action: FocusHandle,
    block_action: FocusHandle,
    scroll: ScrollHandle,
    flyout: Option<(String, String)>,
    pointer_in_card: bool,
    pointer_on_icon: bool,
    opening: Option<((String, String), Task<()>)>,
    closing: Option<Task<()>>,
}

impl RuleControls {
    pub(super) fn can_background_install(&self) -> bool {
        self.screen.is_none() && !self.saving
    }

    pub(super) fn block_failed(&self) -> bool {
        self.save_failed && self.screen.is_none()
    }

    pub(super) fn cancel_pending_open(&mut self) -> bool {
        self.screen.is_none() && self.reading.take().is_some()
    }

    fn close_actions(&mut self) {
        self.opening = None;
        self.closing = None;
        self.flyout = None;
    }

    pub(super) fn listed_apps(&self) -> impl Iterator<Item = &str> {
        self.rows.iter().flatten().map(|row| row.app.as_str())
    }

    pub(super) fn new(cx: &mut Context<DataPage>) -> Self {
        Self {
            screen: None,
            rows: None,
            reading: None,
            history: None,
            read_failure: None,
            save_failed: false,
            saving: false,
            focus: cx.focus_handle(),
            confirm_focus: cx.focus_handle(),
            close: cx.focus_handle(),
            cancel: cx.focus_handle(),
            manager: cx.focus_handle(),
            purge_focus: cx.focus_handle(),
            last_purge: None,
            capture_action: cx.focus_handle(),
            block_action: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            flyout: None,
            pointer_in_card: false,
            pointer_on_icon: false,
            opening: None,
            closing: None,
        }
    }
}

impl DataPage {
    pub(super) fn title_manager_button(
        &self,
        c: Palette,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Button {
        quietpro::IconControl::new(
            "blocked-titles",
            text(self.client.locale.get(), "data.blockedTitles"),
            quietpro::Icon::CircleSlash,
        )
        .scaled(scale)
        .with_tooltip()
        .track_focus(&self.titles.rules.manager)
        .disabled(self.titles.rules.saving)
        .button(c)
        .selected(self.titles.rules.reading.is_some() && self.titles.rules.screen.is_none())
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" && this.titles.rules.cancel_pending_open() {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_click(cx.listener(|this, _, win, cx| {
            cx.stop_propagation();
            if this.titles.rules.reading.is_none() {
                this.read_blocked_titles(win, cx);
            }
        }))
    }

    fn read_blocked_titles(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let opening = self.titles.rules.screen.is_none();
        // Each list owns its own history request, even if the next list has identical keys.
        self.titles.rules.history = None;
        if self.titles.rules.rows.is_some() {
            self.titles.rules.read_failure = None;
        }
        let query = self.client.blocked_titles();
        self.titles.rules.reading = Some(cx.spawn_in(win, async move |view, cx| {
            let result = query.await;
            let icons = view.update_in(cx, |this, win, cx| {
                if opening {
                    if this.client.navigation.get().data_view != DataView::Titles
                        || this.titles.rules.screen.is_some()
                        || !this.titles.rules.manager.is_focused(win)
                    {
                        return None;
                    }
                    this.show_title_rule(Screen::Manage, win, cx);
                }
                let icons = match result {
                    Ok(rows) => {
                        let icons = this.prepare_blocked_title_icons(&rows, cx);
                        this.titles.rules.read_failure = None;
                        this.titles.rules.rows = Some(rows);
                        this.check_blocked_title_history(cx);
                        icons
                    }
                    Err(_) => {
                        this.titles.rules.read_failure = Some(ReadFailure::List);
                        None
                    }
                };
                cx.notify();
                icons
            });
            if let Ok(Some(icons)) = icons {
                icons.await;
            }
            let _ = view.update(cx, |this, cx| {
                this.titles.rules.reading = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn check_blocked_title_history(&mut self, cx: &mut Context<Self>) {
        let rules = &mut self.titles.rules;
        if rules.history.is_some() || rules.saving {
            return;
        }
        let keys: Vec<_> = rules
            .rows
            .iter()
            .flatten()
            .filter(|row| row.has_records.is_none())
            .map(|row| (row.app.clone(), row.title.clone()))
            .collect();
        if keys.is_empty() {
            return;
        }
        let query = self.client.blocked_title_history(keys);
        rules.read_failure = None;
        rules.history = Some(cx.spawn(async move |view, cx| {
            let result = query.await;
            let _ = view.update(cx, |this, cx| {
                let rules = &mut this.titles.rules;
                rules.history = None;
                if this.client.navigation.get().data_view != DataView::Titles
                    || rules.screen.is_none()
                {
                    return;
                }
                match result {
                    Ok(hits) => {
                        for row in rules.rows.iter_mut().flatten() {
                            if row.has_records.is_none() {
                                row.has_records =
                                    Some(hits.contains(&(row.app.clone(), row.title.clone())));
                            }
                        }
                    }
                    Err(_) => rules.read_failure = Some(ReadFailure::History),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn show_title_rule(&mut self, screen: Screen, win: &mut Window, cx: &mut Context<Self>) {
        let rules = &mut self.titles.rules;
        rules.close_actions();
        win.focus(
            match &screen {
                Screen::Manage => &rules.close,
                Screen::Purge(..) => &rules.cancel,
            },
            cx,
        );
        rules.screen = Some(screen);
        rules.save_failed = false;
        cx.notify();
    }

    fn dismiss_title_rule(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let rules = &mut self.titles.rules;
        if rules.saving {
            return;
        }
        if matches!(rules.screen, Some(Screen::Purge(..))) {
            let trigger = rules.purge_focus.clone();
            self.show_title_rule(Screen::Manage, win, cx);
            win.focus(&trigger, cx);
            return;
        }
        win.focus(&rules.manager, cx);
        rules.screen = None;
        let had_list = rules.rows.take().is_some();
        rules.reading = None;
        rules.history = None;
        rules.read_failure = None;
        rules.save_failed = false;
        if had_list {
            self.retain_data_icons();
        }
        cx.notify();
    }

    fn write_title_rule(
        &mut self,
        app: String,
        title: String,
        edit: TitleRuleEdit,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.titles.rules.saving {
            return;
        }
        self.titles.rules.saving = true;
        self.titles.rules.save_failed = false;
        self.titles.rules.reading = None;
        let trigger = win.focused(cx);
        self.titles.pending = None;
        let request = self.client.edit_title_rule(
            app.clone(),
            title.clone(),
            edit,
            self.titles.displayed_revision.clone(),
        );
        cx.spawn_in(win, async move |view, cx| {
            let result = request.await;
            let _ = view.update_in(cx, |this, win, cx| {
                this.titles.rules.saving = false;
                if result.is_err() {
                    this.titles.rules.save_failed = true;
                    // A second edit may have cancelled the refresh after a previous write.
                    if this.titles.rules.read_failure.is_none() {
                        this.check_blocked_title_history(cx);
                    }
                } else if matches!(edit, TitleRuleEdit::Block { .. }) {
                    this.titles.remove_blocked_title(&app, &title);
                    if this.client.navigation.get().data_view == DataView::Titles
                        && trigger.is_some_and(|handle| handle.is_focused(win))
                    {
                        win.focus(&this.titles.rules.manager, cx);
                    }
                } else {
                    if edit == TitleRuleEdit::ClearHistoryAndDisableAppTitles {
                        this.titles.update_app_capture(&app, false);
                        if let Some(rows) = &mut this.titles.rules.rows {
                            rows.retain(|row| row.app != app);
                        }
                    } else if let Some(rows) = &mut this.titles.rules.rows {
                        if edit == TitleRuleEdit::Unblock {
                            rows.retain(|row| row.app != app || row.title != title);
                        } else if let Some(row) = rows
                            .iter_mut()
                            .find(|row| row.app == app && row.title == title)
                        {
                            row.has_records = Some(false);
                        }
                    }
                    this.show_title_rule(Screen::Manage, win, cx);
                    this.read_blocked_titles(win, cx);
                }
                if this.client.navigation.get().data_view == DataView::Titles {
                    this.titles.pending = None;
                    this.load_panel(true, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn blocked_title_identity(&self, row: &BlockedTitle, c: Palette) -> Div {
        let scale = self.layout_scale;
        div()
            .flex()
            .items_center()
            .gap(px(8. * scale))
            .min_w_0()
            .child(
                quietpro::unframed_app_icon(
                    "rule-app",
                    row.name.clone(),
                    self.cache
                        .icons
                        .app(&row.app)
                        .and_then(|icon| Some(icon.raster()?.pixels.clone())),
                    quietpro::Icon::AppWindow,
                    c,
                )
                .size(px(quietpro::UNFRAMED_APP_ICON_SIZE * scale)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        label(row.title.clone())
                            .test_support()
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        label(row.name.clone())
                            .test_support()
                            .text_size(px(12. * scale))
                            .text_color(c.secondary),
                    ),
            )
    }

    pub(super) fn title_rule_dialogs(
        &self,
        c: Palette,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(quietpro::ModalDialog, Option<quietpro::ModalDialog>)> {
        let screen = self.titles.rules.screen.as_ref()?;
        let managing = matches!(screen, Screen::Manage);
        let manager = self.title_rule_layer(&Screen::Manage, managing, c, win, cx);
        let confirmation = (!managing).then(|| self.title_rule_layer(screen, true, c, win, cx));
        Some((manager, confirmation))
    }

    fn title_rule_layer(
        &self,
        screen: &Screen,
        topmost: bool,
        c: Palette,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> quietpro::ModalDialog {
        let scale = self.layout_scale;
        let rules = &self.titles.rules;
        let locale = self.client.locale.get();
        let tr = move |key| text(locale, key);
        let busy = rules.saving;
        let title = tr(match screen {
            Screen::Manage => "data.blockedTitles",
            Screen::Purge(_, TitleRuleEdit::ClearHistoryAndDisableAppTitles) => {
                "data.confirmClearAndDisableTitle"
            }
            Screen::Purge(..) => "data.confirmDeleteTitleRecords",
        });
        let danger = Palette {
            secondary: c.danger,
            text: c.danger,
            ..c
        };
        let header = div();
        #[cfg(feature = "native-tests")]
        let header = header.id((
            "title-rule-header",
            matches!(screen, Screen::Manage) as usize,
        ));
        let mut header = header
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8. * scale))
            .child(
                heading(title.clone())
                    .text_size(px(16. * scale))
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .test_support(),
            );
        if matches!(screen, Screen::Manage) {
            #[cfg(feature = "native-tests")]
            if rules.rows.is_some() && rules.reading.is_none() {
                header = header
                    .role(Role::Group)
                    .accessibility_id("blocked-icons-ready");
            }
            if matches!(rules.read_failure, Some(ReadFailure::History)) {
                header = header.child(
                    quietpro::IconControl::new(
                        "title-history-retry",
                        format!("{} {}", tr("data.titleError"), tr("common.retry")),
                        quietpro::Icon::RefreshCw,
                    )
                    .scaled(scale)
                    .with_tooltip()
                    .disabled(busy)
                    .button(danger)
                    .on_click(cx.listener(|this, _, win, cx| {
                        win.focus(&this.titles.rules.close, cx);
                        this.check_blocked_title_history(cx);
                    })),
                );
            }
            header = header.child(
                quietpro::IconControl::new(
                    "title-rules-close",
                    tr("common.close"),
                    quietpro::Icon::X,
                )
                .scaled(scale)
                .track_focus(&rules.close)
                .disabled(busy)
                .button(c)
                .on_click(cx.listener(|this, _, win, cx| this.dismiss_title_rule(win, cx))),
            );
        }
        let (surface_id, width) = match screen {
            Screen::Manage => ("title-rules-surface", 520.),
            Screen::Purge(..) => ("title-rule-confirm-surface", 370.),
        };
        let mut surface = quietpro::scaled_dialog_surface(c, win.viewport_size(), scale)
            .id(surface_id)
            .test_support()
            .w(px(width * scale))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, win, cx| {
                if topmost && event.keystroke.key == "escape" {
                    this.dismiss_title_rule(win, cx);
                    cx.stop_propagation();
                }
            }))
            .child(header);
        if matches!(screen, Screen::Manage) {
            if let Some(rows) = &rules.rows {
                if rows.is_empty() {
                    surface = surface.child(
                        label(tr("data.noBlockedTitles"))
                            .test_support()
                            .text_color(c.secondary),
                    );
                } else {
                    surface = surface.child(self.blocked_title_list(rows, c, win, cx));
                }
            }
        } else if let Screen::Purge(row, edit) = screen {
            let app = row.app.clone();
            let title = row.title.clone();
            let edit = *edit;
            surface = surface.child(
                div()
                    .id("title-rule-object")
                    .test_support()
                    .min_h_0()
                    .max_h((win.viewport_size().height - px(190. * scale)).max(px(56. * scale)))
                    .overflow_y_scroll()
                    .child(self.blocked_title_identity(row, c)),
            );
            surface = surface.child(
                quietpro::scaled_dialog_actions(scale)
                    .child(
                        quietpro::scaled_text_button(
                            "title-rule-cancel",
                            tr("common.cancel"),
                            c,
                            !busy,
                            scale,
                        )
                        .track_focus(&rules.cancel)
                        .on_click(cx.listener(|this, _, win, cx| this.dismiss_title_rule(win, cx))),
                    )
                    .child(
                        quietpro::scaled_text_button(
                            "title-rule-confirm",
                            tr("common.confirm"),
                            danger,
                            !busy,
                            scale,
                        )
                        .on_click(cx.listener(move |this, _, win, cx| {
                            this.write_title_rule(app.clone(), title.clone(), edit, win, cx)
                        })),
                    ),
            );
        }
        if topmost && rules.save_failed {
            surface = surface.child(
                label(tr("data.titleRuleSaveFailed"))
                    .test_support()
                    .text_color(c.danger),
            );
        }
        if topmost
            && matches!(screen, Screen::Manage)
            && matches!(rules.read_failure, Some(ReadFailure::List))
        {
            surface = surface
                .child(
                    label(tr("data.titleError"))
                        .test_support()
                        .text_color(c.danger),
                )
                .child(
                    quietpro::scaled_text_button(
                        "title-rules-retry",
                        tr("common.retry"),
                        c,
                        !busy && rules.reading.is_none(),
                        scale,
                    )
                    .on_click(cx.listener(|this, _, win, cx| {
                        win.focus(&this.titles.rules.close, cx);
                        this.read_blocked_titles(win, cx);
                    })),
                );
        }
        let view = cx.weak_entity();
        let (layer, focus) = match screen {
            Screen::Manage => (0, &rules.focus),
            Screen::Purge(..) => (1, &rules.confirm_focus),
        };
        quietpro::modal_dialog(
            title,
            focus.clone(),
            surface,
            move |win, cx| {
                let _ = view.update(cx, |this, cx| this.dismiss_title_rule(win, cx));
            },
            cx,
        )
        .layer(layer, topmost)
        .close_on_backdrop_press(topmost && !busy)
        .close_on_escape(false)
    }
}

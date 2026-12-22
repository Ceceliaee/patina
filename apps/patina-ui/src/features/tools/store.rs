use super::{Confirm, InstallSource, Installed, PanelRequest, Tools, settings, tool_name};
use gpui_kit::{base::TestSupportExt, prelude::*, *};
use patina_desktop_protocol::{
    FromReply, RequestError,
    tools::{OfficialListing, OfficialStatus, ToolCall, call, now_ms},
};
use patina_i18n::text;
use quietpro::{ButtonSizeExt, ControlSize, Icon, IconControl};

mod actions;
mod market;
#[cfg(all(test, feature = "test-support"))]
mod tests;

// Only the market's automatic refresh uses this clock. The host separately
// validates the release before downloading or installing a package.
fn market_refresh_due(last_checked_ms: Option<i64>, now: i64) -> bool {
    const INTERVAL_MS: i64 = 5 * 60 * 1_000;
    last_checked_ms.is_none_or(|last| last <= 0 || last > now || now - last >= INTERVAL_MS)
}

// The registry can change during installation. The return path belongs to
// the original opener even when the first plugin is now installed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    Header,
    NoPlugins,
    AllDisabled,
}

#[derive(Default)]
enum Route {
    #[default]
    Manager,
    Grid,
    Detail(String),
}

#[derive(Default)]
pub(super) struct Catalog {
    status: Option<OfficialStatus>,
    fetch: Option<Task<()>>,
    menu: Option<actions::Menu>,
    manager_scroll: ScrollHandle,
    detail_opener: Option<String>,
    route: Route,
    focus_card: Option<String>,
    sample_tab: usize,
    checking: bool,
    reload_on_browse: bool,
    failure: Option<&'static str>,
}

impl Catalog {
    pub(super) fn fetching(&self) -> bool {
        self.checking || self.fetch.is_some()
    }

    pub(super) fn open_browser(&mut self) {
        self.route = Route::Grid;
        self.detail_opener = None;
        self.failure = None;
    }

    fn available(&self) -> &[OfficialListing] {
        self.status.as_ref().map_or(&[], |s| s.available.as_slice())
    }

    fn update_label(&self, installed: &[Installed]) -> &'static str {
        if installed.is_empty() {
            return "tools.noInstalled";
        }
        if self.checking {
            return "update.checking";
        }
        if self.failure == Some("update.checkFailed") {
            return "update.checkFailed";
        }
        let Some(status) = &self.status else {
            return "update.notChecked";
        };
        if status
            .available
            .iter()
            .any(|offer| installed.iter().any(|tool| tool.manifest.id == offer.id))
        {
            "tools.updateAvailable"
        } else if status.last_checked_ms.is_none() {
            "update.notChecked"
        } else {
            "tools.noUpdates"
        }
    }
}

pub(super) fn offer_action(updating: bool) -> &'static str {
    if updating {
        "tools.updatePlugin"
    } else {
        "tools.installPlugin"
    }
}

pub(super) fn action_button(
    id: impl Into<ElementId>,
    label: String,
    colors: quietpro::Palette,
    ready: bool,
    scale: f32,
) -> gpui_kit::base::Button {
    quietpro::scaled_text_button(id, label, colors, ready, scale)
        .control_size(ControlSize::Medium.scaled(scale))
        .text_size(px(12. * scale))
        .font_weight(FontWeight::MEDIUM)
}

#[derive(Clone)]
pub(super) struct StoreFocus {
    modal: FocusHandle,
    title: FocusHandle,
    browse: FocusHandle,
    back: FocusHandle,
}

impl Tools {
    fn offer_locked(&self, offer: &OfficialListing) -> bool {
        offer.requires_service && !self.account.status.owns_plugin(&offer.id)
    }

    fn apply_catalog(&mut self, mut status: OfficialStatus, cx: &mut Context<Self>) {
        self.apply_account_status(std::mem::take(&mut status.account), cx);
        self.store.status = Some(status);
        // A background check can withdraw a plugin while its detail is open.
        if let Route::Detail(id) = &self.store.route
            && !self.tools.iter().any(|tool| tool.manifest.id == *id)
            && !self.store.available().iter().any(|offer| offer.id == *id)
        {
            if self.store.detail_opener.is_some() {
                self.store.route = Route::Manager;
            } else {
                self.store.open_browser();
            }
        }
    }

    fn refresh_market_if_due(&mut self, cx: &mut Context<Self>) {
        if self.store.reload_on_browse {
            self.load_store(cx);
            return;
        }
        let last = self.store.status.as_ref().and_then(|s| s.last_checked_ms);
        if market_refresh_due(last, now_ms()) {
            self.check_catalog(cx);
        }
    }

    fn check_catalog(&mut self, cx: &mut Context<Self>) {
        if !self.manager || self.busy || self.pending.is_some() || self.store.fetching() {
            return;
        }
        self.error = None;
        self.store.failure = None;
        self.store.checking = true;
        cx.notify();
        // The host finishes a check even if its dialog closes. Reopening the
        // market can join that request without starting a second one.
        if self.catalog_check.is_some() {
            return;
        }
        let result = self.client.tool(call::check_official());
        self.catalog_check = Some(cx.spawn(async move |view, cx| {
            let result = result.await;
            let _ = view.update(cx, |this, cx| {
                this.catalog_check = None;
                if !std::mem::take(&mut this.store.checking) {
                    // A reopened manager may have read the cache before this
                    // check finished. Don't apply another dialog's result to it.
                    this.store.reload_on_browse = this.manager && result.is_ok();
                    return;
                }
                match result {
                    Ok(status) => {
                        this.store.reload_on_browse = false;
                        this.apply_catalog(status, cx);
                    }
                    Err(_) => this.store.failure = Some("update.checkFailed"),
                }
                if std::mem::take(&mut this.refresh_pending) {
                    this.background_refresh(cx);
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn load_store(&mut self, cx: &mut Context<Self>) {
        // The empty Plugins page opens the grid before its first local read.
        // Ordinary registry changes only reload the cached status.
        let reload = std::mem::take(&mut self.store.reload_on_browse);
        let entering =
            matches!(self.store.route, Route::Grid) && (self.store.status.is_none() || reload);
        self.run(
            call::official_status(),
            move |this, status, cx| {
                this.apply_catalog(status, cx);
                if entering {
                    this.refresh_market_if_due(cx);
                }
            },
            cx,
        );
    }

    // Previews and directory actions belong only to the current dialog.
    fn fetch_store<T: FromReply + 'static>(
        &mut self,
        request: ToolCall<T>,
        failure: &'static str,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if !self.manager || self.busy || self.pending.is_some() || self.store.fetching() {
            return;
        }
        self.error = None;
        self.store.failure = None;
        let result = self.client.tool(request);
        self.store.fetch = Some(cx.spawn(async move |view, cx| {
            let result = result.await;
            let _ = view.update(cx, |this, cx| {
                this.store.fetch = None;
                if !this.manager {
                    return;
                }
                match result {
                    Ok(value) => done(this, value, cx),
                    Err(RequestError::Conflict(_)) if failure == "tools.inspectFailed" => {
                        // Inspect may already have observed a newer catalog or a
                        // withdrawal. Remove stale actions without another network check.
                        this.store.failure = Some("tools.offerChanged");
                        this.load_store(cx);
                    }
                    Err(_) => this.store.failure = Some(failure),
                }
                if !this.busy && std::mem::take(&mut this.refresh_pending) {
                    this.background_refresh(cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn close_store(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.pending.is_some() {
            return;
        }
        self.manager = false;
        self.store = Catalog::default();
        self.error = None;
        if std::mem::take(&mut self.refresh_pending) {
            self.background_refresh(cx);
        } else if self.controls.is_none() {
            self.load(PanelRequest::Open, cx);
        }
        cx.notify();
    }

    pub(super) fn focus_store_after_confirmation(&self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = &self.store_focus {
            let target = match self.store.route {
                Route::Manager => &focus.browse,
                Route::Grid => &focus.title,
                Route::Detail(_) => &focus.back,
            };
            win.focus(target, cx);
        }
    }

    pub(super) fn cancel_store_confirmation(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        match self.pending.take() {
            Some(Confirm::Remove(_, _, opener) | Confirm::Install(_, _, opener)) => {
                win.focus(&opener, cx)
            }
            None => (),
        }
        if std::mem::take(&mut self.refresh_pending) {
            self.background_refresh(cx);
        }
        cx.notify();
    }

    fn offer_button(
        &self,
        offer: &OfficialListing,
        replaces: Option<String>,
        ready: bool,
        scale: f32,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let locale = self.client.locale.get();
        let name = offer.names.get(locale.tag()).unwrap_or(&offer.name);
        let action = text(locale, offer_action(replaces.is_some()));
        let id = offer.id.clone();
        let version = offer.version.clone();
        let requires_service = offer.requires_service;
        let key = SharedString::from(format!("offer-{id}"));
        let opener = win
            .use_keyed_state(key.clone(), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let colors = primary_colors(self.client.palette(win), ready && replaces.is_none());
        action_button(key, action.clone(), colors, ready, scale)
            .accessibility_label(format!("{action} {name} {version}"))
            .track_focus(&opener)
            .on_click(cx.listener(move |this, _, _, cx| {
                if requires_service && !this.account.status.owns_plugin(&id) {
                    cx.notify();
                    return;
                }
                let (id, version, replaces, opener) = (
                    id.clone(),
                    version.clone(),
                    replaces.clone(),
                    opener.clone(),
                );
                this.fetch_store(
                    call::inspect_official(id.clone()),
                    "tools.inspectFailed",
                    move |this, preview, _| {
                        // A removal record can also carry a generation. Only active
                        // installations have an earlier generation shown in the UI.
                        if preview.manifest.id != id
                            || preview.manifest.version != version
                            || preview.manifest.requires_service != requires_service
                            || (replaces.is_some() && preview.replaces != replaces)
                        {
                            this.store.failure = Some("tools.offerChanged");
                            return;
                        }
                        if this.manifest_locked(&preview.manifest) {
                            return;
                        }
                        this.update_notes_scroll.set_offset(point(px(0.), px(0.)));
                        this.pending =
                            Some(Confirm::Install(InstallSource::Official, preview, opener));
                    },
                    cx,
                );
            }))
    }

    fn remove_button(
        &self,
        tool: &Installed,
        ready: bool,
        scale: f32,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::base::Button {
        let locale = self.client.locale.get();
        let action = text(locale, "tools.uninstall");
        let id = SharedString::from(format!("remove-{}", tool.manifest.id));
        let opener = win
            .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let selected = tool.clone();
        let colors = danger_colors(self.client.palette(win));
        action_button(id, action.clone(), colors, ready, scale)
            .accessibility_label(format!("{action} {}", tool_name(tool, locale)))
            .track_focus(&opener)
            .on_click(cx.listener(move |t, _, _, cx| {
                t.request_removal(selected.clone(), opener.clone(), cx);
            }))
    }

    fn request_removal(&mut self, tool: Installed, opener: FocusHandle, cx: &mut Context<Self>) {
        self.store.failure = None;
        self.run(
            call::stopping(tool.manifest.id.clone(), tool.generation.clone()),
            move |t, labels, _| t.pending = Some(Confirm::Remove(tool, labels, opener)),
            cx,
        );
    }

    fn set_plugin_enabled(&mut self, tool: &Installed, enabled: bool, cx: &mut Context<Self>) {
        if self.busy
            || !self.manager
            || self.pending.is_some()
            || self.store.fetching()
            || self.manifest_locked(&tool.manifest)
        {
            return;
        }
        self.store.failure = None;
        self.run(
            call::set_enabled(tool.manifest.id.clone(), tool.generation.clone(), enabled),
            |t, (), cx| t.list(None, cx),
            cx,
        );
    }

    fn installed_rows(&mut self, ready: bool, win: &mut Window, cx: &mut Context<Self>) -> Div {
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let mut rows = quietpro::scaled_settings_rows_card(colors, scale).flex_none();
        let restore = self.store.detail_opener.take();
        if let Some(id) = &restore
            && !self.tools.iter().any(|tool| tool.manifest.id == *id)
            && let Some(focus) = &self.store_focus
        {
            win.focus(&focus.browse, cx);
        }
        if self.tools.is_empty() {
            return rows
                .child(quietpro::scaled_settings_row(scale).child(
                    super::label(text(locale, "tools.empty")).text_color(colors.secondary),
                ));
        }
        for (index, tool) in self.tools.iter().enumerate() {
            let name = tool_name(tool, locale);
            let id = &tool.manifest.id;
            let update = self.store.available().iter().find(|m| m.id == *id);
            let locked = self.manifest_locked(&tool.manifest);
            let paid = tool.manifest.requires_service || update.is_some_and(|o| o.requires_service);
            let selected = tool.clone();
            let view = cx.weak_entity();
            let toggle = quietpro::scaled_switch_control(
                SharedString::from(format!("enable-{id}")),
                format!("{} {name}", text(locale, "tools.enablePlugin")),
                !tool.disabled && !locked,
                ready && !locked,
                colors,
                scale,
                move |enabled, _, _, cx| {
                    let _ = view.update(cx, |t, cx| t.set_plugin_enabled(&selected, enabled, cx));
                },
            );
            let ink = if tool.disabled || locked {
                colors.secondary
            } else {
                colors.text
            };
            let mut row = quietpro::scaled_settings_row(scale)
                .gap(px(quietpro::SUBHEADING_GAP * scale))
                .child(quietpro::glyph(plugin_icon(id), ink).size(px(16. * scale)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .flex_1()
                        .gap(px(quietpro::SUBHEADING_GAP * scale))
                        .child(settings::row_label(name, scale).text_color(ink).truncate())
                        .child(
                            quietpro::caption(tool.manifest.version.clone(), colors)
                                .text_size(px(12. * scale))
                                .min_w_0()
                                .truncate(),
                        ),
                );
            if let Some(label) = self.purchase_label(id, paid) {
                row = row.child(
                    quietpro::caption(label, colors)
                        .text_size(px(12. * scale))
                        .min_w_0()
                        .truncate(),
                );
            }
            if let Some(offer) = update {
                row = row.child(self.offer_button(
                    offer,
                    Some(tool.generation.clone()),
                    ready && !self.offer_locked(offer),
                    scale,
                    win,
                    cx,
                ));
            }
            let row = row
                .child(self.actions_button(
                    tool,
                    ready,
                    restore.as_ref() == Some(id),
                    scale,
                    win,
                    cx,
                ))
                .child(toggle);
            let row = if index == 0 {
                row
            } else {
                quietpro::line_above(row, colors, 0.)
            };
            rows = rows.child(
                row.id(SharedString::from(format!("store-row-{id}")))
                    .test_support(),
            );
        }
        rows
    }

    fn management(
        &mut self,
        focus: &StoreFocus,
        ready: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let tr = |key| text(locale, key);
        let browse = action_button("browse-plugins", tr("tools.browse"), colors, ready, scale)
            .track_focus(&focus.browse)
            .on_click(cx.listener(|t, _, win, cx| {
                t.store.open_browser();
                t.refresh_market_if_due(cx);
                if let Some(focus) = &t.store_focus {
                    win.focus(&focus.title, cx);
                }
                cx.notify();
            }));
        let ready = ready && !self.store.checking;
        let check = action_button(
            "check-official",
            tr("update.checkUpdates"),
            colors,
            ready && self.store.status.is_some() && !self.tools.is_empty(),
            scale,
        )
        .on_click(cx.listener(|t, _, _, cx| t.check_catalog(cx)));
        let state = self.store.update_label(&self.tools);
        // Keep the value beside its label when it fits, then wrap it below.
        let description = div()
            .flex()
            .flex_1()
            .flex_basis(relative(0.5))
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap_x(px(quietpro::SUBHEADING_GAP * scale))
            .text_size(px(14. * scale))
            .line_height(px(20. * scale))
            .whitespace_normal()
            .child(settings::row_label(tr("update.status"), scale).test_support())
            .child(
                super::status_label(tr(state))
                    .test_support()
                    .min_w_0()
                    .when(state == "update.checkFailed", |v| {
                        v.role(Role::Alert).text_color(colors.danger)
                    }),
            );
        let status = quietpro::scaled_settings_row(scale)
            .h_auto()
            .min_h(px(quietpro::SETTINGS_ROW_HEIGHT * scale))
            .py(px(4. * scale))
            .flex_wrap()
            .gap_x(px(quietpro::SUBHEADING_GAP * scale))
            .child(description)
            .child(check.flex_none().ml_auto());
        let updates = quietpro::scaled_settings_rows_card(colors, scale)
            .flex_none()
            .child(settings::row(tr("tools.market"), scale).child(browse))
            .child(quietpro::line_above(status, colors, 0.))
            .id("store-updates")
            .test_support();
        let body = div()
            .id("store-body")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.store.manager_scroll)
            .when(self.store.menu.is_some(), |body| {
                body.on_scroll(cx.listener(|t, _, win, cx| {
                    t.dismiss_actions(win, cx);
                }))
            })
            .gap(px(quietpro::SECTION_GROUP_GAP * scale))
            .child(settings::group(tr("tools.general"), colors, scale).child(updates));
        body.child(
            settings::group(tr("tools.installed"), colors, scale)
                .child(self.installed_rows(ready, win, cx)),
        )
    }

    fn leave_store_view(&mut self, escape: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.pending.is_some() {
            return;
        }
        if matches!(self.store.route, Route::Manager) {
            self.close_store(cx);
            return;
        }
        self.store.fetch = None;
        self.store.failure = None;
        self.error = None;
        if escape
            && matches!(self.store.route, Route::Detail(_))
            && self.store.detail_opener.is_none()
        {
            self.back_to_grid(cx);
        } else if self.store_origin == Origin::NoPlugins {
            self.close_store(cx);
            return;
        } else {
            self.store.route = Route::Manager;
            if let Some(focus) = &self.store_focus {
                win.focus(&focus.browse, cx);
            }
        }
        if std::mem::take(&mut self.refresh_pending) {
            self.background_refresh(cx);
        }
        cx.notify();
    }

    pub(super) fn store_dialog(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> quietpro::ModalDialog {
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let tr = |key| text(locale, key);
        let browsing = !matches!(self.store.route, Route::Manager);
        let title = tr(if browsing {
            "tools.market"
        } else {
            "tools.manager"
        });
        let topmost = self.pending.is_none();
        let can_close = !self.busy && topmost;
        let ready = can_close && self.store.fetch.is_none();
        if (!ready || self.store.checking)
            && self.store.menu.take().is_some()
            && let Some(focus) = &self.store_focus
        {
            win.focus(&focus.title, cx);
        } else if browsing {
            self.store.menu = None;
        }
        let focus = self
            .store_focus
            .get_or_insert_with(|| {
                let title = cx.focus_handle();
                win.focus(&title, cx);
                StoreFocus {
                    modal: cx.focus_handle(),
                    title,
                    browse: cx.focus_handle(),
                    back: cx.focus_handle(),
                }
            })
            .clone();
        let loading = self.busy || self.store.fetch.is_some();
        let header = quietpro::scaled_settings_title(colors, Icon::Store, title.clone(), scale)
            .flex_none()
            .track_focus(&focus.title)
            .child(
                IconControl::new(
                    "close-store",
                    tr(if browsing && self.store_origin != Origin::NoPlugins {
                        "tools.backToManager"
                    } else {
                        "common.close"
                    }),
                    Icon::X,
                )
                .scaled(scale)
                .disabled(!can_close)
                .action(
                    colors,
                    cx.listener(|t, _, win, cx| t.leave_store_view(false, win, cx)),
                ),
            );
        let viewport = win.viewport_size();
        let mut surface = quietpro::scaled_dialog_surface(colors, viewport, scale).child(header);
        if browsing {
            let size = market::size(viewport, scale);
            surface = surface
                .w(size.width)
                .h(size.height)
                .child(self.market_content(size.width, &focus, ready, win, cx));
        } else {
            surface = surface
                .w(px(600. * scale))
                .child(self.management(&focus, ready, win, cx))
                .children(self.actions_menu(win, cx));
        }
        if !loading
            && let Some(key) = self
                .store
                .failure
                .filter(|key| *key != "update.checkFailed")
        {
            surface = surface.child(super::label(tr(key)).role(Role::Alert).flex_none());
        }
        if let Some(error) = &self.error {
            surface = surface.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(quietpro::SUBHEADING_GAP * scale))
                    .flex_none()
                    .child(
                        super::label(error.clone())
                            .role(Role::Alert)
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                    )
                    .child(
                        action_button("retry-store", tr("common.retry"), colors, ready, scale)
                            .on_click(cx.listener(|t, _, _, cx| t.list(None, cx))),
                    ),
            );
        }
        let surface = surface
            .id("plugin-store-dialog")
            .test_support()
            .on_key_down(cx.listener(|t, e: &KeyDownEvent, win, cx| {
                if e.keystroke.key == "escape" && t.pending.is_none() {
                    t.leave_store_view(true, win, cx);
                    cx.stop_propagation();
                } else if !cfg!(feature = "distribution")
                    && e.keystroke.key == "insert"
                    && !e.keystroke.modifiers.modified()
                    && !e.is_held
                    && matches!(t.store.route, Route::Manager)
                    && !t.busy
                    && t.pending.is_none()
                    && !t.store.fetching()
                    && let Some(opener) = win.focused(cx)
                {
                    t.choose(opener, cx);
                    cx.stop_propagation();
                }
            }));
        let view = cx.weak_entity();
        quietpro::modal_dialog(
            title,
            focus.modal,
            surface,
            move |win, cx| {
                let _ = view.update(cx, |t, cx| t.leave_store_view(false, win, cx));
            },
            cx,
        )
        .layer(0, topmost)
        .close_on_escape(false)
        .close_on_backdrop_press(can_close && self.store.menu.is_none())
    }
}

pub(super) fn plugin_icon(id: &str) -> Icon {
    match id {
        "patina.reminders" => Icon::BellRing,
        "patina.focus" => Icon::AlarmClock,
        _ => Icon::ToolCase,
    }
}

pub(super) fn primary_colors(mut colors: quietpro::Palette, enabled: bool) -> quietpro::Palette {
    if enabled {
        colors.track = colors.accent.blend(colors.text.opacity(0.14));
        colors.text = colors.panel;
        colors.secondary = colors.panel;
        colors.panel = colors.accent;
        colors.border = colors.accent;
        colors.border_strong = colors.track;
    }
    colors
}

pub(super) fn danger_colors(mut colors: quietpro::Palette) -> quietpro::Palette {
    colors.text = colors.danger;
    colors.secondary = colors.danger;
    colors.panel = colors.panel.blend(colors.danger.opacity(0.05));
    colors.border = colors.border.blend(colors.danger.opacity(0.2));
    colors
}

mod account;
mod clock;
mod composition;
mod fields;
mod panel;
mod schedule;
mod settings;
mod store;
mod target_picker;
#[cfg(all(test, feature = "test-support"))]
mod tests;

use crate::{client::Client, features::page_controls::label};
use gpui_kit::base::TestSupportExt;
use gpui_kit::base::input::{InputAccessibility, InputEvent, InputState};
use gpui_kit::{prelude::*, *};
use patina_desktop_protocol::FromReply;

use patina_desktop_protocol::tools::{Control, Installed, Manifest, Preview};
use patina_desktop_protocol::tools::{ToolCall, call};
use patina_i18n::text;
use quietpro::{content_card, page, page_title_row};
use std::{path::PathBuf, rc::Rc};

#[derive(Clone)]
enum InstallSource {
    Local(PathBuf),
    Official,
}

#[derive(Clone)]
enum Confirm {
    Install(InstallSource, Preview, FocusHandle),
    Remove(Installed, Vec<String>, FocusHandle),
}

enum PanelRequest {
    Restore,
    Open,
    Action(String),
}

// Windows uses the accessible label as a status node's name.
fn status_label(message: String) -> Stateful<Div> {
    label(message.clone())
        .role(Role::Status)
        .aria_label(message)
}

fn task_list_frame(id: &'static str, title: String, c: quietpro::Palette) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(title)
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(quietpro::SETTINGS_ROW_HEIGHT))
        .rounded(px(16.))
        .border_1()
        .border_dashed()
        .border_color(c.border)
        .p(px(quietpro::SUBHEADING_GAP))
}

fn tool_name(tool: &Installed, locale: patina_activity_model::Locale) -> String {
    manifest_name(&tool.manifest, locale)
}

fn manifest_name(manifest: &Manifest, locale: patina_activity_model::Locale) -> String {
    manifest
        .presentation
        .as_ref()
        .and_then(|p| p.names.get(locale.tag()))
        .unwrap_or(&manifest.name)
        .clone()
}

pub(crate) struct Tools {
    client: Rc<Client>,
    tools: Vec<Installed>,
    selected: Option<Installed>,
    empty_focus: FocusHandle,
    store_origin: store::Origin,
    controls: Option<Rc<[Control]>>,
    panel: panel::State,
    focus_dialog_pending: bool,
    saved_tabs: std::collections::BTreeMap<String, String>,
    inputs: std::collections::BTreeMap<String, Entity<InputState>>,
    choices: std::collections::BTreeMap<String, String>,
    manager: bool,
    store: store::Catalog,
    catalog_check: Option<Task<()>>,
    store_focus: Option<store::StoreFocus>,
    account: account::State,
    settings: Option<settings::SettingsDialog>,
    settings_focus: FocusHandle,
    target: Option<patina_activity_model::ToolTarget>,
    pending: Option<Confirm>,
    modal_focus: Option<FocusHandle>,
    manager_focus: FocusHandle,
    confirm_focus: FocusHandle,
    cancel_focus: FocusHandle,
    busy: bool,
    refresh_pending: bool,
    registry_pending: bool,
    display_failed: bool,
    error: Option<String>,
    retry_plugin: Option<String>,
}

impl Tools {
    pub(crate) fn can_background_install(&self) -> bool {
        !self.busy
            && !self.store.fetching()
            && self.settings.is_none()
            && self.pending.is_none()
            && self.inputs.is_empty()
            && self.choices.is_empty()
            && self.panel.picker.is_none()
            && self.panel.target_picker.is_none()
            && self
                .controls
                .as_deref()
                .and_then(panel::layout)
                .is_none_or(|page| page.dialog.is_none())
    }

    pub fn new(
        client: Rc<Client>,
        target: Option<patina_activity_model::ToolTarget>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut page = Self {
            client,
            tools: Vec::new(),
            selected: None,
            empty_focus: cx.focus_handle(),
            store_origin: store::Origin::Header,
            controls: None,
            panel: panel::State::new(cx),
            focus_dialog_pending: false,
            saved_tabs: Default::default(),
            inputs: Default::default(),
            choices: Default::default(),
            manager: false,
            store: Default::default(),
            catalog_check: None,
            store_focus: None,
            account: Default::default(),
            settings: None,
            settings_focus: cx.focus_handle(),
            target,
            pending: None,
            modal_focus: None,
            manager_focus: cx.focus_handle(),
            confirm_focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            busy: false,
            refresh_pending: false,
            registry_pending: false,
            display_failed: false,
            error: None,
            retry_plugin: None,
        };
        page.list(None, cx);
        page
    }

    fn run<T: FromReply + 'static>(
        &mut self,
        request: ToolCall<T>,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.run_with_retry(request, None, done, cx);
    }

    fn run_with_retry<T: FromReply + 'static>(
        &mut self,
        request: ToolCall<T>,
        retry_plugin: Option<String>,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.retry_plugin = None;
        let result = self.client.tool(request);
        cx.spawn(async move |view, cx| {
            let result = result.await;
            let _ = view.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(data) => done(this, data, cx),
                    Err(e) => {
                        this.error = Some(e.to_string());
                        this.retry_plugin = retry_plugin;
                    }
                }
                // Don't let a queued timer refresh dismiss the switch error and its retry.
                if !this.busy
                    && this.retry_plugin.is_none()
                    && std::mem::take(&mut this.refresh_pending)
                {
                    this.background_refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn list(&mut self, retry_plugin: Option<String>, cx: &mut Context<Self>) {
        self.run_with_retry(
            call::list(),
            retry_plugin.clone(),
            move |this, list, cx| {
                if !this.manager && list.0.iter().any(|t| t.manifest.requires_service) {
                    this.run(
                        call::account_status(),
                        move |this, status, cx| {
                            this.apply_account_status(status, cx);
                            this.apply_list(list, retry_plugin, cx);
                        },
                        cx,
                    );
                } else {
                    this.apply_list(list, retry_plugin, cx);
                }
            },
            cx,
        );
    }

    fn apply_list(
        &mut self,
        (mut tools, failed, last): patina_desktop_protocol::ToolList,
        retry_plugin: Option<String>,
        cx: &mut Context<Self>,
    ) {
        tools.sort_by_key(|tool| {
            tool.manifest
                .presentation
                .as_ref()
                .map_or(u16::MAX, |p| p.order)
        });
        self.display_failed = failed;
        let target = self.target.take();
        let enabled = || tools.iter().filter(|tool| !tool.disabled);
        let requested = target.and_then(|target| {
            use patina_desktop_protocol::tools::Capability;
            let capability = if target.is_focus() {
                Capability::Focus
            } else {
                Capability::Reminders
            };
            let generation = target.generation();
            enabled().find(|tool| {
                tool.manifest.capabilities.contains(&capability)
                    && generation.as_deref().is_none_or(|id| tool.generation == id)
            })
        });
        if target.is_some() {
            self.manager = requested.is_none();
        }
        let by_id = |id: &str| enabled().find(|tool| tool.manifest.id == id);
        let retry = retry_plugin.as_deref().and_then(by_id).cloned();
        let selected = requested
            .or_else(|| {
                self.selected
                    .as_ref()
                    .and_then(|tool| by_id(&tool.manifest.id))
            })
            .or_else(|| last.as_deref().and_then(by_id))
            .or_else(|| enabled().next())
            .cloned();
        let changed = self
            .selected
            .as_ref()
            .map(|t| (&t.manifest.id, &t.generation))
            != selected.as_ref().map(|t| (&t.manifest.id, &t.generation));
        self.selected = selected;
        self.tools = tools;
        if changed {
            self.controls = None;
            self.inputs.clear();
            self.choices.clear();
            self.panel.close_picker();
        }
        if self.manager {
            self.refresh_pending |= changed && self.selected.is_some();
            self.load_store(cx);
            return;
        }
        if self.selected.is_none() {
            return;
        }
        if let Some(tool) = retry {
            self.open_plugin(tool, cx);
            return;
        }
        if self.controls.is_none() {
            let request = if target.is_none()
                && self.selected.as_ref().map(|tool| tool.manifest.id.as_str()) == last.as_deref()
            {
                PanelRequest::Restore
            } else {
                PanelRequest::Open
            };
            self.load(request, cx);
        } else {
            self.background_refresh(cx);
        }
    }

    fn manifest_locked(&self, manifest: &Manifest) -> bool {
        manifest.requires_service && !self.account.status.owns_plugin(&manifest.id)
    }

    fn purchase_label(&self, id: &str, paid: bool) -> Option<String> {
        paid.then(|| {
            let account = &self.account.status;
            let key = if account.owns_plugin(id) {
                "tools.purchased"
            } else if account.configured && account.email.is_none() {
                "tools.loginRequired"
            } else {
                "tools.purchaseRequired"
            };
            text(self.client.locale.get(), key)
        })
    }

    fn locked_selection(&self) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|t| self.manifest_locked(&t.manifest))
    }

    fn apply_account_status(
        &mut self,
        status: patina_desktop_protocol::tools::PluginAccount,
        cx: &mut Context<Self>,
    ) {
        self.account.status = status;
        self.clear_locked_panel(cx);
    }

    fn clear_locked_panel(&mut self, cx: &mut Context<Self>) {
        if self.controls.is_some() && self.locked_selection() {
            self.controls = None;
            self.reset_panel(cx);
            self.focus_dialog_pending = false;
            cx.notify();
        }
    }

    fn account_changed(&mut self, cx: &mut Context<Self>) {
        if self.tools.iter().any(|t| t.manifest.requires_service) {
            self.tools_changed(cx);
        }
    }

    fn open_plugin(&mut self, tool: Installed, cx: &mut Context<Self>) {
        if self.busy || tool.disabled {
            return;
        }
        self.panel.close_picker();
        if self.manifest_locked(&tool.manifest) {
            self.selected = Some(tool);
            self.controls = None;
            self.error = None;
            self.retry_plugin = None;
            self.reset_panel(cx);
            cx.notify();
            return;
        }
        if self.controls.is_some()
            && self.selected.as_ref().is_some_and(|current| {
                current.manifest.id == tool.manifest.id && current.generation == tool.generation
            })
        {
            self.refresh_panel(true, cx);
        } else {
            // Keep the selector, panel and draft on the same plugin until the
            // replacement is ready. A rejected request leaves them all intact.
            let id = tool.manifest.id.clone();
            self.run_with_retry(
                call::panel(id.clone(), tool.generation.clone(), None, true),
                Some(id),
                move |this, controls, cx| {
                    this.selected = Some(tool);
                    this.reset_panel(cx);
                    this.update_panel(controls, None);
                },
                cx,
            );
        }
    }

    fn open_manager(&mut self, origin: store::Origin, cx: &mut Context<Self>) {
        self.panel.close_picker();
        self.manager = true;
        self.store_origin = origin;
        if origin == store::Origin::NoPlugins {
            self.store.open_browser();
        }
        self.list(None, cx);
    }

    fn plugin_selector(
        &self,
        ready: bool,
        colors: quietpro::Palette,
        cx: &Context<Self>,
    ) -> Option<quietpro::Dropdown<usize>> {
        let selected = self.selected.as_ref()?;
        let enabled = self
            .tools
            .iter()
            .filter(|tool| !tool.disabled)
            .collect::<Vec<_>>();
        if enabled.len() <= 1 {
            return None;
        }
        let current = enabled.iter().position(|tool| {
            tool.generation == selected.generation && tool.manifest.id == selected.manifest.id
        })?;
        let locale = self.client.locale.get();
        let options = enabled
            .iter()
            .enumerate()
            .map(|(index, tool)| (index, tool_name(tool, locale)));
        let keys = enabled
            .iter()
            .map(|tool| (tool.manifest.id.clone(), tool.generation.clone()))
            .collect::<Vec<_>>();
        let view = cx.weak_entity();
        let selector = quietpro::Dropdown::new(
            "plugin-select",
            text(locale, "tools.switchPlugin"),
            options,
            current,
            colors,
            move |index, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    let (id, generation) = &keys[index];
                    if let Some(tool) = this
                        .tools
                        .iter()
                        .find(|tool| &tool.manifest.id == id && &tool.generation == generation)
                    {
                        this.open_plugin(tool.clone(), cx);
                    }
                });
            },
        )
        .with_selection_mark()
        .trigger_size(quietpro::ControlSize::Large)
        .medium_labels(px(14.))
        .disabled(!ready);
        Some(selector)
    }

    pub fn tools_changed(&mut self, cx: &mut Context<Self>) {
        // A refund or sign-out takes precedence over the plugin's picker or dialog.
        self.clear_locked_panel(cx);
        if self.settings.is_some() || self.pending.is_some() {
            cx.notify();
        }
        // A catalog check or a plugin change may arrive while a dialog is open.
        self.registry_pending = true;
        self.background_refresh(cx);
    }

    fn background_refresh(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_none() && !self.registry_pending {
            return;
        }
        if self.busy
            || self.settings.is_some()
            || self.panel.expanded.is_some()
            || self.pending.is_some()
            || self.store.fetching()
            || (self.manager && !self.registry_pending)
        {
            self.refresh_pending = true;
            return;
        }
        if std::mem::take(&mut self.registry_pending) {
            // Keep the visible catalog current, then refresh its underlying panel on close.
            self.refresh_pending = self.manager;
            self.list(None, cx);
        } else if self.controls.is_none() {
            self.load(PanelRequest::Open, cx);
        } else {
            self.refresh_panel(false, cx);
        }
    }

    fn refresh_panel(&mut self, remember: bool, cx: &mut Context<Self>) {
        if self.locked_selection() {
            return;
        }
        let Some(t) = &self.selected else {
            return;
        };
        self.run(
            call::panel(t.manifest.id.clone(), t.generation.clone(), None, remember),
            |t, controls, _| t.update_panel(controls, None),
            cx,
        );
    }

    pub(crate) fn ready_to_present(&self) -> bool {
        self.controls.is_some() || !self.busy
    }

    fn load(&mut self, request: PanelRequest, cx: &mut Context<Self>) {
        if self.locked_selection() {
            return;
        }
        let Some(tool) = &self.selected else {
            self.controls = None;
            return;
        };
        let (action, remember) = match request {
            PanelRequest::Open => (None, true),
            PanelRequest::Restore => (None, false),
            PanelRequest::Action(id) => (Some(id), false),
        };
        let opening = action.is_none();
        let request = call::panel(
            tool.manifest.id.clone(),
            tool.generation.clone(),
            action,
            remember,
        );
        self.run(
            request,
            move |this, controls, cx| {
                if opening || panel::layout(&controls).is_none() {
                    this.reset_panel(cx);
                }
                this.update_panel(controls, None);
            },
            cx,
        );
    }

    fn reset_panel(&mut self, cx: &App) {
        self.inputs.clear();
        self.choices.clear();
        self.panel = panel::State::new(cx);
        self.panel.tab = self
            .selected
            .as_ref()
            .and_then(|t| self.saved_tabs.get(&t.manifest.id))
            .cloned();
    }

    fn update_panel(&mut self, controls: Vec<Control>, submitted: Option<&str>) {
        if self.locked_selection() {
            return;
        }
        let next = panel::layout(&controls);
        let old = self.controls.as_deref().and_then(panel::layout);
        self.focus_dialog_pending = next.and_then(|p| p.dialog.as_ref()).is_some()
            && old.and_then(|p| p.dialog.as_ref()).is_none();
        if let Some(old) = old {
            for form in old.tabs.iter().filter_map(|t| t.form.as_ref()) {
                if submitted == Some(&form.submit)
                    || !next.is_some_and(|p| {
                        p.tabs
                            .iter()
                            .any(|t| t.form.as_ref().is_some_and(|f| f.submit == form.submit))
                    })
                {
                    let mut keys = Vec::new();
                    for field in &form.fields {
                        field.bindings(&mut keys);
                    }
                    for key in keys {
                        self.choices.remove(key);
                        self.inputs.remove(key);
                    }
                    self.panel.close_picker();
                }
            }
        } else if submitted.is_some() {
            self.inputs.clear();
            self.choices.clear();
        }
        self.controls = Some(controls.into());
    }

    fn input(
        &mut self,
        id: &str,
        name: &str,
        value: &str,
        placeholder: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let input = self.inputs.entry(id.to_owned()).or_insert_with(|| {
            let input = cx.new(|cx| {
                let mut input = InputState::new(win, cx).placeholder(placeholder.to_owned());
                input.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput))
                        .with_label(Some(name.to_owned().into())),
                );
                input.set_value(value.to_owned(), win, cx);
                input
            });
            cx.subscribe(&input, |this, _, event, cx| {
                if matches!(event, InputEvent::Focus | InputEvent::Blur)
                    || this.panel.expanded.is_some() && matches!(event, InputEvent::Change)
                {
                    cx.notify();
                }
            })
            .detach();
            input
        });
        input.clone()
    }

    fn submit(&mut self, button: &str, cx: &mut Context<Self>) {
        if self.locked_selection() {
            return;
        }
        let Some(tool) = &self.selected else { return };
        let mut fields = self.choices.clone();
        fields.extend(
            self.inputs
                .iter()
                .map(|(key, input)| (key.clone(), input.read(cx).value().to_string())),
        );
        if let Some(controls) = self.controls.as_deref()
            && let Some(page) = panel::layout(controls)
        {
            let Some(form) = page
                .tabs
                .iter()
                .filter_map(|t| t.form.as_ref())
                .find(|f| f.submit == button)
            else {
                return;
            };
            let mut keys = Vec::new();
            for f in &form.fields {
                f.bindings(&mut keys);
            }
            fields.retain(|key, _| keys.contains(&key.as_str()));
            for c in controls {
                if let Control::Input { id, value, .. } | Control::Select { id, value, .. } = c
                    && keys.contains(&id.as_str())
                {
                    fields.entry(id.clone()).or_insert_with(|| value.clone());
                }
            }
        }
        let submitted = button.to_owned();
        self.run(
            call::submit(
                tool.manifest.id.clone(),
                tool.generation.clone(),
                button.to_owned(),
                fields,
            ),
            move |t, controls, _| t.update_panel(controls, Some(&submitted)),
            cx,
        );
    }

    fn choose(&mut self, opener: FocusHandle, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(text(self.client.locale.get(), "tools.install").into()),
        });
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = picked.await;
            let _ = view.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            this.run(
                                call::inspect(path.clone()),
                                move |t, preview, _| {
                                    t.pending = Some(Confirm::Install(
                                        InstallSource::Local(path),
                                        preview,
                                        opener,
                                    ));
                                },
                                cx,
                            );
                        }
                    }
                    Ok(Err(e)) => this.error = Some(e.to_string()),
                    Err(e) => this.error = Some(e.to_string()),
                    Ok(Ok(None)) => (),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if matches!(&self.pending, Some(Confirm::Install(_, p, _)) if self.manifest_locked(&p.manifest))
        {
            cx.notify();
            return;
        }
        self.focus_store_after_confirmation(win, cx);
        match self.pending.take() {
            Some(Confirm::Install(source, preview, _)) => self.run(
                match source {
                    InstallSource::Local(path) => call::install(path, preview),
                    InstallSource::Official => call::install_official(preview),
                },
                |this, _: Installed, cx| {
                    this.list(None, cx);
                },
                cx,
            ),
            Some(Confirm::Remove(tool, _, _)) => self.run(
                call::uninstall(tool.manifest.id, tool.generation),
                |this, (): (), cx| {
                    this.list(None, cx);
                },
                cx,
            ),
            None => (),
        }
    }
}

impl Render for Tools {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.client.palette(win);
        let locale = self.client.locale.get();
        let tr = |key| text(locale, key);
        let locked = self.locked_selection();
        let controls_for_page = self.controls.clone().filter(|_| !locked);
        let page_spec = controls_for_page.as_deref().and_then(panel::layout);
        let details = page_spec.and_then(|p| p.dialog.as_ref());
        let dialog_open = self.manager || self.settings.is_some();
        let ready = !self.busy && !dialog_open && details.is_none();
        let empty = self.selected.is_none()
            && (dialog_open || self.error.is_none())
            && !self.display_failed;
        let mut content = content_card(colors.border, colors.panel)
            .when(empty, |card| {
                card.h_full().items_center().justify_center().text_center()
            })
            .gap(px(quietpro::SECTION_GROUP_GAP));
        let field_group = || {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(quietpro::SUBHEADING_GAP))
        };
        let header_button = |id: &'static str, key, icon, focus: &FocusHandle| {
            quietpro::IconControl::new(id, tr(key), icon)
                .track_focus(focus)
                .with_tooltip()
                .disabled(!ready)
                .button(colors)
                .size(quietpro::ControlSize::Large.height())
                .text_color(colors.border)
        };
        let manager = header_button(
            "tool-manager",
            "tools.manager",
            quietpro::Icon::Store,
            &self.manager_focus,
        )
        .on_click(cx.listener(|this, _, _, cx| this.open_manager(store::Origin::Header, cx)));
        let preferences = header_button(
            "tool-settings",
            "tools.settingsTitle",
            quietpro::Icon::Settings,
            &self.settings_focus,
        )
        .on_click(cx.listener(|t, _, _, cx| t.open_settings(cx)));
        let top = page_title_row(tr("tools.title"), quietpro::Icon::ToolCase, colors).child(
            quietpro::page_actions()
                .max_w(relative(0.7))
                .children(self.plugin_selector(ready, colors, cx))
                .child(manager)
                .child(preferences),
        );
        if self.selected.is_none() {
            if empty && (!self.busy || dialog_open) {
                let (message, action, origin) = if self.tools.is_empty() {
                    (
                        "tools.empty",
                        "tools.browseMarket",
                        store::Origin::NoPlugins,
                    )
                } else {
                    (
                        "tools.noneEnabled",
                        "tools.manager",
                        store::Origin::AllDisabled,
                    )
                };
                content =
                    content.child(
                        div()
                            .id("tool-empty")
                            .test_support()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(quietpro::SECTION_GROUP_GAP))
                            .text_color(colors.secondary)
                            .child(
                                quietpro::glyph(quietpro::Icon::ToolCase, colors.secondary)
                                    .size(px(24.))
                                    .id("empty-plugin-icon")
                                    .test_support(),
                            )
                            .child(status_label(tr(message)).test_support())
                            .child(
                                quietpro::text_button("empty-market", tr(action), colors, ready)
                                    .track_focus(&self.empty_focus)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_manager(origin, cx)
                                    })),
                            ),
                    );
            }
        } else if let Some(tool) = self.selected.as_ref().filter(|_| locked) {
            let name = tool_name(tool, locale);
            let logged_out = self.account.status.email.is_none();
            let message = if logged_out && self.account.status.configured {
                patina_i18n::messages::tools_login_to_continue(locale, &name)
            } else {
                tr("tools.purchaseNote")
            };
            content = content
                .h_full()
                .child(quietpro::settings_title(
                    colors,
                    store::plugin_icon(&tool.manifest.id),
                    name,
                ))
                .child(
                    div()
                        .id("plugin-locked")
                        .test_support()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .text_center()
                        .gap(px(quietpro::SECTION_GROUP_GAP))
                        .child(
                            quietpro::glyph(quietpro::Icon::Lock, colors.secondary).size(px(24.)),
                        )
                        .child(label(message))
                        .when(self.account.status.configured, |area| {
                            let title = if logged_out {
                                "tools.accountLogin"
                            } else {
                                "tools.accountManage"
                            };
                            area.child(
                                quietpro::text_button("plugin-login", tr(title), colors, ready)
                                    .on_click(cx.listener(|t, _, _, cx| t.open_plugin_login(cx))),
                            )
                        }),
                );
        } else if let (Some(spec), Some(controls)) = (page_spec, controls_for_page.as_deref()) {
            content = self.render_page(
                content,
                spec,
                fields::PanelView {
                    in_popover: false,
                    controls,
                    colors,
                    ready,
                },
                win,
                cx,
            );
        } else {
            if let Some(tool) = &self.selected {
                content = content.child(quietpro::heading(tool_name(tool, locale)));
            }
            let controls = self.controls.clone();
            for (index, control) in controls.as_deref().unwrap_or_default().iter().enumerate() {
                content = match control {
                    Control::Page(_) => content,
                    Control::Text(s) => content.child(label(s.clone()).id(("tool-text", index))),
                    Control::ListRow {
                        title,
                        detail,
                        actions,
                        id,
                        clock,
                    } => {
                        let mut row = quietpro::settings_row()
                            .child(label(title.clone()))
                            .when_some(clock.as_ref(), |row, clock| {
                                row.child(clock::row_clock(id, clock, win, cx))
                            })
                            .child(quietpro::caption(detail.clone(), colors));
                        for (id, name) in actions {
                            let id = id.clone();
                            row = row.child(
                                quietpro::text_button(
                                    SharedString::from(id.clone()),
                                    name.clone(),
                                    colors,
                                    ready,
                                )
                                .on_click(cx.listener(
                                    move |t, _, _, cx| t.load(PanelRequest::Action(id.clone()), cx),
                                )),
                            );
                        }
                        content.child(row)
                    }
                    Control::Clock {
                        label: title,
                        anchor_ms,
                        counting_up,
                    } => {
                        let now = patina_desktop_protocol::tools::now_ms();
                        let seconds = (if *counting_up {
                            now.saturating_sub(*anchor_ms)
                        } else {
                            anchor_ms.saturating_sub(now)
                        })
                        .max(0)
                            / 1000;
                        content.child(
                            label(format!("{title} ･ {:02}:{:02}", seconds / 60, seconds % 60))
                                .id(("tool-clock", index)),
                        )
                    }
                    Control::Select {
                        id,
                        label: name,
                        value,
                        choices,
                    } => {
                        let selected = self
                            .choices
                            .entry(id.clone())
                            .or_insert_with(|| value.clone())
                            .clone();
                        let mut row = div().flex().flex_wrap().gap(px(4.));
                        for (val, display) in choices {
                            let field = id.clone();
                            let val = val.clone();
                            row = row.child({
                                let accessible_name = display.clone();
                                quietpro::text_button(
                                    SharedString::from(format!("choice-{id}-{val}")),
                                    display.clone(),
                                    colors,
                                    ready && val != selected,
                                )
                                .accessibility_label(accessible_name)
                                .on_click(cx.listener(
                                    move |t, _, _, cx| {
                                        t.choices.insert(field.clone(), val.clone());
                                        cx.notify();
                                    },
                                ))
                            });
                        }
                        content.child(
                            field_group()
                                .child(label(name.clone()).id(("tool-choice", index)))
                                .child(row),
                        )
                    }
                    Control::Input {
                        id,
                        label: name,
                        value,
                    } => {
                        let input = self.input(id, name, value, "", win, cx);
                        content.child(
                            field_group()
                                .child(label(name.clone()).id(("tool-field", index)))
                                .child(
                                    div().flex().flex_none().child(
                                        quietpro::TextInput::new(
                                            SharedString::from(format!("tool-input-{id}")),
                                            &input,
                                            colors,
                                        )
                                        .disabled(!ready),
                                    ),
                                ),
                        )
                    }
                    Control::Submit { id, label: name } => {
                        let button = id.clone();
                        content.child({
                            let accessible_name = name.clone();
                            quietpro::text_button(
                                SharedString::from(format!("submit-{id}")),
                                name.clone(),
                                colors,
                                ready,
                            )
                            .accessibility_label(accessible_name)
                            .on_click(cx.listener(
                                move |t, _, _, cx| {
                                    t.submit(&button, cx);
                                },
                            ))
                        })
                    }
                    Control::Button { id, label: name } => {
                        let id = id.clone();
                        content.child({
                            let accessible_name = name.clone();
                            quietpro::text_button(
                                SharedString::from(format!("plugin-action-{id}")),
                                name.clone(),
                                colors,
                                ready,
                            )
                            .accessibility_label(accessible_name)
                            .on_click(cx.listener(
                                move |t, _, _, cx| t.load(PanelRequest::Action(id.clone()), cx),
                            ))
                        })
                    }
                };
            }
        }
        if self.busy && !dialog_open && self.controls.is_none() && !locked {
            content = content.child(label(tr("common.loading")).test_support());
        }
        if self.display_failed {
            content = content
                .child(label(tr("tools.notificationDisplayFailed")))
                .child({
                    let accessible_name = tr("common.retry");
                    quietpro::text_button("retry-notice", tr("common.retry"), colors, ready)
                        .accessibility_label(accessible_name)
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.run(call::retry_display(), |t, (): (), cx| t.list(None, cx), cx)
                        }))
                });
        }
        let panel = div()
            .id("tool-panel")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .child(content)
            .test_support();
        let mut shell = page(colors).child(top);
        if let Some(error) = &self.error
            && !dialog_open
        {
            shell = shell.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        label(error.clone())
                            .role(Role::Alert)
                            .min_w_0()
                            .flex_1()
                            .text_color(colors.danger),
                    )
                    .child(
                        quietpro::text_button("retry-tools", tr("common.retry"), colors, ready)
                            .on_click(
                                cx.listener(|t, _, _, cx| t.list(t.retry_plugin.clone(), cx)),
                            ),
                    ),
            );
        }
        shell = shell.child(panel);
        // The first installation replaces the empty-page button. Wait for the
        // panel to render its fields before choosing a new focus target.
        let from_empty = self.store_origin != store::Origin::Header;
        let loading_first_panel = from_empty && !empty && self.busy;
        if !self.manager && !loading_first_panel && self.store_focus.take().is_some() {
            if from_empty && empty {
                win.focus(&self.empty_focus, cx);
            } else if from_empty
                && ready
                && let Some(input) = self
                    .controls
                    .iter()
                    .flat_map(|controls| controls.iter())
                    .find_map(|control| match control {
                        Control::Input { id, .. } => self.inputs.get(id),
                        _ => None,
                    })
            {
                input.update(cx, |state, cx| state.focus(win, cx));
            } else {
                win.focus(&self.manager_focus, cx);
            }
            self.store_origin = store::Origin::Header;
        }
        if let (Some(details), Some(controls)) = (details, controls_for_page.as_deref()) {
            if std::mem::take(&mut self.focus_dialog_pending) {
                self.focus_dialog(win, cx);
            }
            return shell.child(self.details_dialog(details, controls, win, cx));
        }
        if self.settings.is_some() {
            return shell.children(self.settings_dialogs(win, cx));
        }
        // The first local list and status reads determine the dialog's height.
        // Once mounted, keep it in place throughout refreshes and confirmations.
        if self.manager && (!self.busy || self.store_focus.is_some()) {
            shell = shell.child(self.store_dialog(win, cx));
        }
        if let Some(confirm) = &self.pending {
            let (manifest, title, action) = match confirm {
                Confirm::Remove(tool, ..) => {
                    (&tool.manifest, "tools.uninstallTitle", "tools.uninstall")
                }
                Confirm::Install(source, preview, _) => {
                    let update = matches!(source, InstallSource::Official)
                        && self
                            .tools
                            .iter()
                            .any(|tool| tool.manifest.id == preview.manifest.id);
                    (
                        &preview.manifest,
                        if update {
                            "tools.updateTitle"
                        } else {
                            "tools.installTitle"
                        },
                        store::offer_action(update),
                    )
                }
            };
            let removing = matches!(confirm, Confirm::Remove(..));
            let locked = self.manifest_locked(manifest);
            let can_confirm = removing || !locked;
            let version = self
                .tools
                .iter()
                .find(|t| {
                    !removing
                        && t.manifest.id == manifest.id
                        && t.manifest.version != manifest.version
                })
                .map_or_else(
                    || manifest.version.clone(),
                    |t| format!("{} → {}", t.manifest.version, manifest.version),
                );
            let header =
                quietpro::settings_title(colors, store::plugin_icon(&manifest.id), tr(title))
                    .flex_none()
                    .child(
                        quietpro::IconControl::new(
                            "close-consent",
                            tr("common.close"),
                            quietpro::Icon::X,
                        )
                        .action(
                            colors,
                            cx.listener(|t, _, win, cx| t.cancel_store_confirmation(win, cx)),
                        ),
                    );
            let mut content = div()
                .id("tool-consent-body")
                .flex()
                .flex_col()
                .min_h_0()
                .gap(px(12.))
                .overflow_y_scroll()
                .child(
                    quietpro::settings_rows_card(colors).flex_none().child(
                        quietpro::settings_row()
                            .gap(px(8.))
                            .child(
                                quietpro::settings_row_label(manifest_name(manifest, locale))
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(quietpro::caption(version, colors).min_w_0().truncate()),
                    ),
                );
            match confirm {
                Confirm::Install(source, preview, _) => {
                    content = content
                        .child(label(preview.manifest.id.clone()))
                        .child(label(format!("Ed25519 ･ {}", preview.publisher)))
                        .child(label(match source {
                            InstallSource::Local(path) => path.display().to_string(),
                            InstallSource::Official => tr("tools.officialPlugins"),
                        }))
                        .child(label(tr("tools.panelAccess")));
                    if preview
                        .manifest
                        .capabilities
                        .contains(&patina_desktop_protocol::tools::Capability::Timer)
                    {
                        content = content.child(label(tr("tools.timerAccess")));
                    }
                    for (cap, key) in [
                        (
                            patina_desktop_protocol::tools::Capability::Focus,
                            "tools.focusAccess",
                        ),
                        (
                            patina_desktop_protocol::tools::Capability::Reminders,
                            "tools.remindersAccess",
                        ),
                    ] {
                        if preview.manifest.capabilities.contains(&cap) {
                            content = content.child(label(tr(key)));
                        }
                    }
                }
                Confirm::Remove(_, stopping, _) => {
                    content = content
                        .child(label(tr("tools.uninstallDeletesData")).text_color(colors.danger));
                    if !locked {
                        for (i, name) in stopping.iter().enumerate() {
                            content = content.child(label(name.clone()).id(("stopping", i)));
                        }
                    }
                }
            }
            if !removing
                && let Some(state) = self.purchase_label(&manifest.id, manifest.requires_service)
            {
                content = content.child(status_label(state));
            }
            let actions = quietpro::dialog_actions()
                .child(
                    quietpro::text_button("cancel-tool", tr("common.cancel"), colors, true)
                        .on_click(cx.listener(|t, _, win, cx| {
                            t.cancel_store_confirmation(win, cx);
                        }))
                        .track_focus(&self.cancel_focus),
                )
                .child(
                    quietpro::text_button(
                        "confirm-tool",
                        tr(action),
                        if removing {
                            store::danger_colors(colors)
                        } else {
                            store::primary_colors(colors, can_confirm)
                        },
                        can_confirm,
                    )
                    .on_click(cx.listener(|t, _, win, cx| {
                        t.confirm(win, cx);
                    }))
                    .track_focus(&self.confirm_focus),
                );
            let content = quietpro::dialog_surface(colors, win.viewport_size())
                .w(px(if removing { 420. } else { 560. }))
                .child(header)
                .child(content)
                .child(actions);
            let focus = self
                .modal_focus
                .get_or_insert_with(|| {
                    let f = cx.focus_handle();
                    win.focus(&self.cancel_focus, cx);
                    f
                })
                .clone();
            let weak = cx.weak_entity();
            let keyboard = weak.clone();
            return shell.child(
                quietpro::modal_dialog(
                    tr(title),
                    focus,
                    content.id("tool-consent").test_support(),
                    move |win, cx| {
                        let _ = weak.update(cx, |t, cx| {
                            t.cancel_store_confirmation(win, cx);
                        });
                    },
                    cx,
                )
                .layer(1, true)
                .on_ok(move |_, win, cx| {
                    let _ = keyboard.update(cx, |t, cx| {
                        if t.confirm_focus.is_focused(win) {
                            t.confirm(win, cx);
                        } else if t.cancel_focus.is_focused(win) {
                            t.cancel_store_confirmation(win, cx);
                        }
                    });
                    false
                }),
            );
        }
        self.modal_focus = None;
        shell
    }
}

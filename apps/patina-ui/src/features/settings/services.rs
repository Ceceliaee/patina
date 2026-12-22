mod skills;

use super::*;
use gpui_kit::base::input::{InputAccessibility, InputEvent, InputState};

#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Field {
    Port,
    WebToken,
    Url,
    Machine,
    RemoteToken,
}
use Field::*;

impl Field {
    fn label(self) -> &'static str {
        match self {
            Port => "settings.webActivityAddressLabel",
            WebToken => "settings.webActivityTokenLabel",
            Url => "settings.remoteStatusBridgeUrlLabel",
            Machine => "settings.remoteStatusBridgeMachineIdLabel",
            RemoteToken => "settings.remoteStatusBridgeTokenLabel",
        }
    }
    fn secret(self) -> bool {
        matches!(self, WebToken | Machine | RemoteToken)
    }
}
const FIELDS: [Field; 5] = [Port, WebToken, Url, Machine, RemoteToken];

#[derive(IntoElement)]
struct ServiceGuideSteps(WeakEntity<Settings>);

impl RenderOnce for ServiceGuideSteps {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0
            .update(cx, |settings, cx| {
                settings.service_guide_steps(
                    settings.client.palette(win),
                    MainLayout::for_window(win).scale,
                    cx,
                )
            })
            .unwrap_or_else(|_| div())
    }
}

fn guide_step(
    id: &'static str,
    index: usize,
    title: String,
    description: String,
    c: quietpro::Palette,
    scale: f32,
) -> Stateful<Div> {
    scaled_content_card(c.border, c.canvas, scale)
        .id((id, index))
        .role(Role::Group)
        .accessibility_id(format!("{id}-{index}"))
        .flex_none()
        .gap(px(CARD_TITLE_GAP * scale))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8. * scale))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .min_w(px(24. * scale))
                        .h(px(20. * scale))
                        .px(px(4. * scale))
                        .rounded(px(8. * scale))
                        .border_1()
                        .border_color(c.border)
                        .bg(c.panel)
                        .text_color(c.secondary)
                        .text_size(px(12. * scale))
                        .child((index + 1).to_string()),
                )
                .child(settings_group_heading(title, scale).min_w_0()),
        )
        .child(label(description).flex_none().text_color(c.secondary))
}

fn guide_detail(line: Div, c: quietpro::Palette, scale: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(8. * scale))
        .child(div().text_color(c.secondary).child("•"))
        .child(line.flex_1().min_w_0())
}

fn store_badges(c: quietpro::Palette, scale: f32, cx: &Context<Settings>) -> Div {
    use std::sync::{Arc, LazyLock};
    static IMAGES: LazyLock<[Arc<Image>; 3]> = LazyLock::new(|| {
        [
            (
                ImageFormat::Png,
                include_bytes!("../../../assets/store-badges/chrome-web-store.png").as_slice(),
            ),
            (
                ImageFormat::Svg,
                include_bytes!("../../../assets/store-badges/firefox-add-ons.svg").as_slice(),
            ),
            (
                ImageFormat::Png,
                include_bytes!("../../../assets/store-badges/edge-add-ons.png").as_slice(),
            ),
        ]
        .map(|(format, bytes)| Arc::new(Image::from_bytes(format, bytes.to_vec())))
    });
    let mut row = div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(px(8. * scale))
        .py(px(4. * scale));
    for (index, (name, width, url)) in [
        ("Chrome Web Store", 128., "https://chromewebstore.google.com/detail/patina-web-sync/gimdckblhckibmeklhemgccabmbnoemd"),
        ("Firefox Add-ons", 104., "https://addons.mozilla.org/firefox/addon/patina-web-sync/"),
        ("Microsoft Edge Add-ons", 136., "https://microsoftedge.microsoft.com/addons/detail/gogmlpjhbfjghilmpcciedplifdiibai"),
    ].into_iter().enumerate() {
        row = row.child(gpui_kit::base::Button::new(name)
            .accessibility_label(name)
            .rounded(px(4. * scale))
            .cursor_pointer()
                .border_1()
                .border_color(transparent_black())
                .focus_visible(move |s| s.border_color(c.secondary))
            .child(img(IMAGES[index].clone()).w(px(width * scale)).h(px(36. * scale)))
            .on_click(cx.listener(move |s, _, _, cx| s.open_web_link(url, cx))));
    }
    row
}

pub(super) struct ServiceFields {
    inputs: [Entity<InputState>; 5],
    revealed: [bool; 5],
    pub(super) invalid_port: bool,
    pub(super) guide: bool,
    guide_focus: FocusHandle,
    guide_title_focus: FocusHandle,
    guide_trigger: FocusHandle,
    cli_guide: bool,
    cli_trigger: FocusHandle,
    cli_scroll: ScrollHandle,
    cli_copy: Option<skills::CopyFeedback>,
}

impl ServiceFields {
    pub(super) fn set_busy(&self, busy: bool, cx: &mut Context<Settings>) {
        for field in &self.inputs {
            field.update(cx, |input, cx| input.set_disabled(busy, cx));
        }
    }
    pub(super) fn new(win: &mut Window, cx: &mut Context<Settings>) -> Self {
        let inputs = FIELDS.map(|field| {
            let input = cx.new(|cx| {
                let mut input = InputState::new(win, cx).masked(field.secret());
                input.set_readonly(field == Machine, cx);
                input
            });
            cx.subscribe(&input, move |s, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Focus | InputEvent::Blur) {
                    cx.notify();
                }
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let Some(p) = &mut s.draft else { return };
                let value = input.read(cx).value().to_string();
                match field {
                    Port => {
                        let port = value.parse::<u16>().ok().filter(|n| *n >= 1024);
                        s.services.invalid_port = port.is_none();
                        if let Some(port) = port {
                            p.web.port = port;
                        }
                    }
                    WebToken => p.web.token = value.trim().into(),
                    RemoteToken => p.remote.token = value.trim().into(),
                    Url => p.remote.url = value.trim().into(),
                    Machine => return,
                }
                cx.notify();
            })
            .detach();
            input
        });
        Self {
            inputs,
            revealed: [false; 5],
            invalid_port: false,
            guide: false,
            guide_focus: cx.focus_handle(),
            guide_title_focus: cx.focus_handle(),
            guide_trigger: cx.focus_handle(),
            cli_guide: false,
            cli_trigger: cx.focus_handle(),
            cli_scroll: ScrollHandle::new(),
            cli_copy: None,
        }
    }
    pub(super) fn reset(
        &mut self,
        p: &AppPreferences,
        win: &mut Window,
        cx: &mut Context<Settings>,
    ) {
        self.invalid_port = false;
        self.revealed.fill(false);
        self.guide = false;
        self.cli_copy = None;
        self.set_locale(p.locale, cx);
        for (field, value) in FIELDS.into_iter().zip([
            p.web.port.to_string(),
            p.web.token.clone(),
            p.remote.url.clone(),
            p.remote.machine_id.clone(),
            p.remote.token.clone(),
        ]) {
            self.inputs[field as usize].update(cx, |i, cx| {
                i.set_value(value, win, cx);
                i.set_masked(field.secret(), win, cx);
            });
        }
    }
    pub(super) fn set_locale(&self, locale: Locale, cx: &mut Context<Settings>) {
        for field in FIELDS {
            self.inputs[field as usize].update(cx, |input, _| {
                input.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput))
                        .with_label(Some(text(locale, field.label()).into())),
                );
            });
        }
    }
}

impl Settings {
    fn open_web_link(&self, url: &str, cx: &mut Context<Self>) {
        let request = self.client.open_external(url.to_owned());
        cx.spawn(async move |view, cx| {
            if request.await.is_err() {
                let _ = view.update(cx, |s, cx| {
                    cx.emit(crate::windows::main::Feedback(text(
                        s.client.locale.get(),
                        "tools.actionFailed",
                    )));
                });
            }
        })
        .detach();
    }

    pub(super) fn generate_token(
        &mut self,
        field: Field,
        reveal: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use std::fmt::Write;
        let mut bytes = [0u8; 24];
        if getrandom::fill(&mut bytes).is_err() {
            self.failure = Some(Failure::Token { field, reveal });
            cx.notify();
            return;
        }
        if matches!(self.failure, Some(Failure::Token { .. })) {
            self.failure = None;
        }
        let mut token = String::with_capacity(48);
        for byte in bytes {
            write!(token, "{byte:02x}").unwrap();
        }
        let Some(p) = self.draft.as_mut() else { return };
        match field {
            WebToken => p.web.token.clone_from(&token),
            RemoteToken => p.remote.token.clone_from(&token),
            _ => return,
        }
        self.services.revealed[field as usize] = reveal;
        self.services.inputs[field as usize].update(cx, |i, cx| {
            i.set_value(token, win, cx);
            i.set_masked(!reveal, win, cx);
        });
        cx.notify();
    }
    fn service_field(
        &self,
        field: Field,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
    ) -> Div {
        let tr = |k| text(self.client.locale.get(), k);
        let idx = field as usize;
        let prefs = self.draft.as_ref().expect("settings loaded");
        let error = match field {
            Port if self.services.invalid_port => Some("settings.servicePortInvalid"),
            Url if prefs.remote.enabled && !prefs.remote_endpoint_valid() => {
                Some("settings.serviceEndpointInvalid")
            }
            WebToken if prefs.web.token.is_empty() => Some("settings.serviceTokenRequired"),
            RemoteToken if prefs.remote.token.is_empty() => Some("settings.serviceTokenRequired"),
            _ => None,
        };
        let mut input =
            quietpro::TextInput::new(("service-input", idx), &self.services.inputs[idx], c)
                .scaled(scale)
                .fixed_mask()
                .disabled(self.busy())
                .invalid(error.is_some());
        if matches!(field, WebToken | RemoteToken) {
            input = input.suffix(
                IconControl::new(
                    SharedString::from(format!("generate-{idx}")),
                    tr("accessibility.settings.generateServiceToken"),
                    Icon::Dices,
                )
                .scaled(scale)
                .with_tooltip()
                .disabled(self.busy())
                .action(
                    c,
                    cx.listener(move |s, _, win, cx| s.generate_token(field, true, win, cx)),
                ),
            );
        }
        if field.secret() {
            let key = match (field == Machine, self.services.revealed[idx]) {
                (true, true) => "accessibility.settings.hideRemoteMachineId",
                (true, false) => "accessibility.settings.showRemoteMachineId",
                (false, true) => "accessibility.settings.hideServiceToken",
                (false, false) => "accessibility.settings.showServiceToken",
            };
            input = input.suffix(
                IconControl::new(
                    SharedString::from(format!("reveal-{idx}")),
                    tr(key),
                    if self.services.revealed[idx] {
                        Icon::EyeOff
                    } else {
                        Icon::Eye
                    },
                )
                .scaled(scale)
                .with_tooltip()
                .disabled(self.busy())
                .action(
                    c,
                    cx.listener(move |s, _, win, cx| {
                        let visible = !s.services.revealed[idx];
                        s.services.revealed[idx] = visible;
                        s.services.inputs[idx].update(cx, |i, cx| {
                            i.set_masked(!visible, win, cx);
                            // The eye owns focus; show the new representation from its start
                            // without changing the stored selection or the field value.
                            i.set_scroll_offset(point(px(0.), px(0.)), cx);
                        });
                        cx.notify();
                    }),
                ),
            );
        }
        let row = scaled_settings_row(scale)
            .gap(px(8. * scale))
            .child(
                scaled_settings_row_label(tr(field.label()), scale)
                    .font_weight(FontWeight::BOLD)
                    .id(("service-field-label", idx))
                    .w(px(84. * scale))
                    .flex_none(),
            )
            .child(input);
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(row)
            .when_some(error, |d, key| {
                d.child(
                    label(tr(key))
                        .text_size(px(14. * scale))
                        .text_color(c.danger)
                        .pb(px(8. * scale))
                        .id(("service-error", idx))
                        .test_support()
                        .role(Role::Status)
                        .aria_label(tr(key)),
                )
            })
    }
    pub(super) fn service_panel(
        &self,
        c: quietpro::Palette,
        layout: &MainLayout,
        cx: &Context<Self>,
    ) -> Div {
        let tr = |k| text(self.client.locale.get(), k);
        let p = self.draft.as_ref().expect("settings loaded");
        let scale = layout.scale;
        let scaled = |v: f32| px(v * scale);
        let panel = scaled_content_card(c.border, c.panel, scale)
            .flex_none()
            .gap(scaled(CARD_TITLE_GAP))
            .child(scaled_settings_title(
                c,
                Icon::Server,
                tr("settings.servicesTitle"),
                scale,
            ));
        let mut sections = div().flex().flex_col().gap(scaled(SECTION_GROUP_GAP));
        for (enabled, title) in [
            (p.web.enabled, "settings.webActivityTitle"),
            (p.cli_enabled, "settings.cliTitle"),
            (p.remote.enabled, "settings.remoteStatusBridgeTitle"),
        ] {
            let web = title == "settings.webActivityTitle";
            let cli = title == "settings.cliTitle";
            let view = cx.weak_entity();
            let switch = quietpro::scaled_switch_control(
                title,
                tr(title),
                enabled,
                !self.busy(),
                c,
                scale,
                move |on, _, win, cx| {
                    let _ = view.update(cx, |s, cx| {
                        let Some(p) = s.draft.as_mut() else { return };
                        if cli {
                            p.cli_enabled = on;
                            s.services.cli_copy = None;
                            cx.notify();
                            return;
                        }
                        let (field, empty) = if web {
                            p.web.enabled = on;
                            (WebToken, p.web.token.is_empty())
                        } else {
                            p.remote.enabled = on;
                            (RemoteToken, p.remote.token.is_empty())
                        };
                        if on && empty {
                            s.generate_token(field, false, win, cx);
                        }
                        if !on && web {
                            s.services.invalid_port = false;
                            s.services.guide = false;
                            let port = s.draft.as_ref().unwrap().web.port;
                            s.services.inputs[Port as usize]
                                .update(cx, |i, cx| i.set_value(port.to_string(), win, cx));
                        }
                        cx.notify();
                    });
                },
            );
            let mut header = div()
                .flex()
                .items_center()
                .gap(scaled(8.))
                .child(settings_group_title(tr(title), c, scale));
            if cli || (web && enabled) {
                let trigger = if cli {
                    &self.services.cli_trigger
                } else {
                    &self.services.guide_trigger
                };
                let badge = if cli {
                    "cli-guide-badge"
                } else {
                    "sync-guide-badge"
                };
                header = header.child(
                    gpui_kit::base::Button::new(if cli { "cli-guide" } else { "sync-guide" })
                        .track_focus(trigger)
                        .accessibility_label(if cli {
                            format!("{} {}", tr(title), tr("settings.webActivityHelpAction"))
                        } else {
                            tr("settings.webActivityHelpAction")
                        })
                        .group(badge)
                        .h(scaled(28.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(gpui_kit::transparent_black())
                        .cursor_pointer()
                        .focus_visible(move |s| s.border_color(c.secondary))
                        .child(
                            quietpro::badge(tr("settings.webActivityHelpAction"), c)
                                .h(scaled(20.))
                                .px(scaled(8.))
                                .text_size(scaled(12.))
                                .line_height(scaled(16.))
                                .id(if cli {
                                    "cli-guide-badge-face"
                                } else {
                                    "sync-guide-badge-face"
                                })
                                .group_hover(badge, move |s| s.bg(c.track))
                                .group_active(badge, move |s| s.bg(c.track)),
                        )
                        .on_click(cx.listener(move |s, _, win, cx| {
                            s.services.cli_copy = None;
                            s.services.cli_scroll.set_offset(point(px(0.), px(0.)));
                            s.services.cli_guide = cli;
                            s.services.guide = true;
                            win.focus(&s.services.guide_title_focus, cx);
                            cx.notify();
                        })),
                );
            }
            let mut group = div()
                .flex()
                .flex_col()
                .gap(scaled(SUBHEADING_GAP))
                .child(header.child(div().flex_1()).child(switch));
            if enabled && cli {
                group = group.child(self.cli_skills_row(c, scale, cx));
            } else if enabled {
                let left = self.service_field(if web { Port } else { Machine }, c, scale, cx);
                let right =
                    self.service_field(if web { WebToken } else { RemoteToken }, c, scale, cx);
                let pair = if use_paired_rows(layout) {
                    div()
                        .flex()
                        .items_center()
                        .gap(scaled(12.))
                        .child(left.flex_initial().w(relative(0.4)))
                        .child(vertical_divider(c).h(scaled(28.)))
                        .child(right.flex_1())
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .child(left)
                        .child(line_above(right, c, 0.))
                };
                let mut card = scaled_settings_rows_card(c, scale);
                if web {
                    card = card.child(pair);
                } else {
                    card = card
                        .child(self.service_field(Url, c, scale, cx))
                        .child(line_above(pair, c, 0.));
                }
                group = group.child(card);
            }
            sections = sections.child(group);
        }
        panel.child(sections)
    }

    fn close_service_guide(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.services.guide = false;
        self.services.cli_copy = None;
        win.focus(
            if self.services.cli_guide {
                &self.services.cli_trigger
            } else {
                &self.services.guide_trigger
            },
            cx,
        );
        cx.notify();
    }

    fn service_guide_steps(&self, c: quietpro::Palette, scale: f32, cx: &Context<Self>) -> Div {
        let tr = |k| text(self.client.locale.get(), k);
        if self.services.cli_guide {
            return self.cli_guide_steps(c, scale, cx);
        }
        let steps =
            patina_i18n::localized_data(self.client.locale.get(), "settings.webActivityHelpSteps")
                .expect("validated web sync guide");
        let p = self.draft.as_ref().expect("settings loaded");
        let mut list = div().flex().flex_col().flex_none().gap(px(12. * scale));
        for (index, step) in steps.as_array().expect("guide steps").iter().enumerate() {
            let mut card = guide_step(
                "web-sync-guide-step",
                index,
                step["title"].as_str().unwrap().into(),
                step["description"].as_str().unwrap().into(),
                c,
                scale,
            );
            if step["showStoreBadges"].as_bool() == Some(true) {
                card = card.child(store_badges(c, scale, cx));
            }
            let details = step["details"].as_array().unwrap();
            for (detail_index, detail) in details.iter().enumerate() {
                let value = detail.as_str().or_else(|| detail["text"].as_str()).unwrap();
                let mut line = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8. * scale))
                    .child(
                        label(value.into())
                            .text_size(px(12. * scale))
                            .text_color(c.secondary),
                    );
                if let Some(links) = detail["links"].as_array() {
                    for link in links {
                        let url = link["href"].as_str().unwrap().to_owned();
                        let name = link["label"].as_str().unwrap().to_owned();
                        line = line.child(
                            scaled_text_button(
                                SharedString::from(url.clone()),
                                name,
                                c,
                                true,
                                scale,
                            )
                            .min_h(px(24. * scale))
                            .px(px(8. * scale))
                            .text_size(px(12. * scale))
                            .font_weight(FontWeight::MEDIUM)
                            .on_click(cx.listener(move |s, _, _, cx| s.open_web_link(&url, cx))),
                        );
                    }
                }
                if index == 0 && detail_index + 1 == details.len() {
                    for (key, value) in [
                        (
                            "settings.webActivityHelpCopyPortAction",
                            p.web.port.to_string(),
                        ),
                        (
                            "settings.webActivityHelpCopyTokenAction",
                            p.web.token.clone(),
                        ),
                    ] {
                        line = line.child(
                            scaled_text_button(key, tr(key), c, !value.is_empty(), scale)
                                .accessibility_label(tr(key))
                                .min_h(px(24. * scale))
                                .px(px(8. * scale))
                                .text_size(px(12. * scale))
                                .font_weight(FontWeight::MEDIUM)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                                    cx.emit(crate::windows::main::Feedback(text(
                                        s.client.locale.get(),
                                        "settings.webActivityHelpCopiedAction",
                                    )));
                                    cx.notify();
                                })),
                        );
                    }
                }
                card = card.child(guide_detail(line, c, scale));
            }
            list = list.child(card);
        }
        list
    }

    pub(super) fn service_guide(
        &self,
        c: quietpro::Palette,
        win: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tr = |k| text(self.client.locale.get(), k);
        let scale = MainLayout::for_window(win).scale;
        let cli = self.services.cli_guide;
        let title = tr(if cli {
            "settings.cliGuideTitle"
        } else {
            "settings.webActivityHelpTitle"
        });
        let body = div()
            .id("web-sync-guide-body")
            .role(Role::Group)
            .accessibility_id("web-sync-guide-body")
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12. * scale))
            .child(ServiceGuideSteps(cx.weak_entity()));
        let body = if cli {
            let scroll = &self.services.cli_scroll;
            scrollable_rows(
                "cli-guide-scrollbar",
                body.flex_1().min_w_0().track_scroll(scroll).test_support(),
                (scroll, win.line_height() * scale),
                title.clone(),
                self.client.locale.get(),
                c,
                scale,
            )
            .flex_initial()
            .into_any_element()
        } else {
            body.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .text_color(c.secondary)
                    .font_weight(FontWeight::NORMAL)
                    .children(tr("settings.webActivityHelpNote").lines().enumerate().map(
                        |(i, line)| {
                            label(line.to_owned())
                                .text_size(px(if i == 0 { 14. } else { 12. }) * scale)
                        },
                    )),
            )
            .into_any_element()
        };
        let content = quietpro::scaled_dialog_surface(c, win.viewport_size(), scale)
            .id("web-sync-guide")
            .role(Role::Group)
            .accessibility_id("web-sync-guide-surface")
            .when(cli, |surface| {
                surface.w(px((460. + 2. * quietpro::CONTENT_INSET) * scale + 2.))
            })
            .when(!cli, |surface| {
                surface.max_w(dialog_max_width(win, 760., scale))
            })
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, win, cx| {
                if e.keystroke.key == "escape" {
                    s.close_service_guide(win, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8. * scale))
                    .child(
                        heading(title.clone())
                            .text_size(px(16. * scale))
                            .flex_1()
                            .track_focus(&self.services.guide_title_focus),
                    )
                    .child(
                        IconControl::new("close-sync-guide", tr("common.close"), Icon::X)
                            .scaled(scale)
                            .action(
                                c,
                                cx.listener(|s, _, win, cx| s.close_service_guide(win, cx)),
                            ),
                    ),
            )
            .child(body);
        let view = cx.weak_entity();
        quietpro::modal_dialog(
            title,
            self.services.guide_focus.clone(),
            content,
            move |win, cx| {
                let _ = view.update(cx, |s, cx| s.close_service_guide(win, cx));
            },
            cx,
        )
        .close_on_escape(false)
        .close_on_backdrop_press(true)
    }
}

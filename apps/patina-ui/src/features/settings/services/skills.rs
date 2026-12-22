use super::*;
use gpui_kit::base::Button;
use patina_i18n::messages;
use std::time::Duration;

const SKILL_URL: &str = "https://github.com/Ceceliaee/patina/tree/main/skills/patina-cli";
const INSTALL: &str = "npx skills add Ceceliaee/patina --skill patina-cli";
const UPDATE: &str = "npx skills update patina-cli";

pub(super) struct CopyFeedback {
    button: &'static str,
    success: bool,
    width: Option<Pixels>,
    _timeout: Task<()>,
}

#[derive(IntoElement)]
struct GuideButton {
    id: &'static str,
    button: Button,
    scroll: ScrollHandle,
}

impl RenderOnce for GuideButton {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state(self.id, cx, |_, cx| {
            (cx.focus_handle(), std::cell::Cell::new(false))
        });
        let (focus, was_focused) = state.read(cx);
        let focused = focus.is_focused(win);
        // Reveal a newly focused action once. Wheel scrolling must remain independent of focus.
        let gained_focus = !was_focused.replace(focused) && focused;
        let scroll = self.scroll;
        div()
            .flex()
            .flex_none()
            .child(self.button.track_focus(focus))
            .when(gained_focus, |row| {
                row.on_children_prepainted(move |children, win, _| {
                    let Some(button) = children.first() else {
                        return;
                    };
                    let viewport = scroll.bounds();
                    let delta = if button.top() < viewport.top() {
                        viewport.top() - button.top()
                    } else if button.bottom() > viewport.bottom() {
                        viewport.bottom() - button.bottom()
                    } else {
                        return;
                    };
                    scroll.set_offset(scroll.offset() + point(px(0.), delta));
                    win.request_animation_frame();
                })
            })
    }
}

fn skill_button(
    id: &'static str,
    name: String,
    icon: Icon,
    c: quietpro::Palette,
    enabled: bool,
    scale: f32,
) -> Button {
    quietpro::scaled_text_button_with_icon(
        id,
        name,
        c,
        enabled,
        quietpro::glyph(icon, c.secondary),
        None,
        scale,
    )
    .control_size(ControlSize::Medium.scaled(scale))
    .flex_none()
    .text_size(px(12. * scale))
    .font_weight(FontWeight::MEDIUM)
}

impl Settings {
    fn copy_feedback(&self, id: &'static str) -> Option<&CopyFeedback> {
        self.services.cli_copy.as_ref().filter(|f| f.button == id)
    }

    fn copy_cli_text(
        &mut self,
        id: &'static str,
        value: &str,
        width: Option<Pixels>,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(ClipboardItem::new_string(value.to_owned()));
        // GPUI reports no write result. Only acknowledge a matching clipboard.
        let success = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref()
            == Some(value);
        let timer = cx.background_executor().timer(Duration::from_secs(2));
        self.services.cli_copy = Some(CopyFeedback {
            button: id,
            success,
            width,
            _timeout: cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |s, cx| {
                    s.services.cli_copy = None;
                    cx.notify();
                });
            }),
        });
        cx.notify();
    }

    fn assistant_button(
        &self,
        id: &'static str,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
    ) -> Button {
        let locale = self.client.locale.get();
        let feedback = self.copy_feedback(id);
        let (caption, icon) = match feedback {
            Some(f) if f.success => (
                messages::settings_web_activity_help_copied_action(locale),
                Icon::Check,
            ),
            Some(_) => (messages::settings_cli_copy_failed(locale), Icon::X),
            None => (messages::settings_cli_copy_assistant(locale), Icon::Copy),
        };
        // Keep the feedback width in unscaled units across window mode changes.
        let width = Rc::new(std::cell::Cell::new(feedback.and_then(|f| f.width)));
        let measured = width.clone();
        skill_button(id, caption, icon, c, !self.busy(), scale)
            .when_some(width.get(), |button, width| button.w(width * scale))
            .when(width.get().is_none(), |button| {
                button.child(
                    canvas(
                        move |bounds, _, _| measured.set(Some(bounds.size.width / scale)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .on_click(cx.listener(move |s, _, _, cx| {
                let prompt = messages::settings_cli_assistant_prompt(locale, SKILL_URL);
                s.copy_cli_text(id, &prompt, width.get(), cx);
            }))
    }

    pub(super) fn cli_skills_row(
        &self,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
    ) -> Div {
        let locale = self.client.locale.get();
        let view = skill_button(
            "cli-view-skill",
            messages::settings_cli_view_skill(locale),
            Icon::SquareArrowOutUpRight,
            c,
            !self.busy(),
            scale,
        )
        .on_click(cx.listener(|s, _, _, cx| s.open_web_link(SKILL_URL, cx)));
        scaled_settings_rows_card(c, scale).child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .min_h(px(SETTINGS_ROW_HEIGHT * scale))
                .py(px(8. * scale))
                .gap(px(8. * scale))
                .child(
                    scaled_settings_row_label(messages::settings_cli_skills(locale), scale)
                        .flex_none(),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8. * scale))
                        .child(view)
                        .child(self.assistant_button("cli-copy-assistant", c, scale, cx)),
                ),
        )
    }

    fn cli_copy_row(
        &self,
        id: &'static str,
        action: String,
        value: String,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
    ) -> Div {
        let icon = match self.copy_feedback(id) {
            Some(f) if f.success => Icon::Check,
            Some(_) => Icon::X,
            None => Icon::Copy,
        };
        div()
            .flex()
            .items_center()
            .gap(px(8. * scale))
            .child(
                label(value.clone())
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12. * scale))
                    .test_support(),
            )
            .child(GuideButton {
                id,
                scroll: self.services.cli_scroll.clone(),
                button: IconControl::new(id, action, icon)
                    .scaled(scale)
                    .disabled(self.busy())
                    .action(
                        c,
                        cx.listener(move |s, _, _, cx| s.copy_cli_text(id, &value, None, cx)),
                    ),
            })
    }

    pub(super) fn cli_guide_steps(
        &self,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
    ) -> Div {
        let locale = self.client.locale.get();
        let step = |index, title, description| {
            guide_step("cli-guide-step", index, title, description, c, scale)
        };
        let detail = |value| {
            guide_detail(
                div().child(
                    label(value)
                        .text_size(px(12. * scale))
                        .text_color(c.secondary),
                ),
                c,
                scale,
            )
        };
        let enable = step(
            0,
            messages::settings_cli_enable_title(locale),
            messages::settings_cli_enable_guide(locale),
        )
        .child(detail(messages::settings_cli_background(locale)));
        let assistant_id = "cli-guide-assistant";
        let assistant = step(
            1,
            messages::settings_cli_assistant_title(locale),
            messages::settings_cli_assistant_guide(locale),
        )
        .child(div().flex().justify_center().child(GuideButton {
            id: assistant_id,
            scroll: self.services.cli_scroll.clone(),
            button: self.assistant_button(assistant_id, c, scale, cx),
        }))
        .child(detail(messages::settings_cli_assistant_check(locale)));
        let mut chat = step(
            2,
            messages::settings_cli_chat_title(locale),
            messages::settings_cli_chat_guide(locale),
        );
        for (id, action, example) in [
            (
                "cli-guide-classification",
                messages::settings_cli_copy_classification(locale),
                messages::settings_cli_example_classification(locale),
            ),
            (
                "cli-guide-weekly",
                messages::settings_cli_copy_weekly(locale),
                messages::settings_cli_example_weekly(locale),
            ),
        ] {
            chat = chat.child(guide_detail(
                self.cli_copy_row(id, action, example, c, scale, cx)
                    .text_color(c.secondary),
                c,
                scale,
            ));
        }

        let note = |title| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .px(px(4. * scale))
                .text_color(c.secondary)
                .child(scaled_settings_row_label(title, scale))
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(12. * scale))
            .child(enable)
            .child(assistant)
            .child(chat)
            .child(self.cli_commands(c, scale, cx))
            .child(
                note(messages::settings_cli_manual_title(locale))
                    .child(detail(messages::settings_cli_manual_download(locale)))
                    .child(detail(messages::settings_cli_manual_copy(locale))),
            )
            .child(
                note(messages::settings_cli_access_title(locale))
                    .child(detail(messages::settings_cli_access(locale)))
                    .child(detail(messages::settings_cli_assistant_access(locale)))
                    .child(detail(messages::settings_cli_disable_guide(locale))),
            )
    }

    fn cli_commands(&self, c: quietpro::Palette, scale: f32, cx: &Context<Self>) -> Div {
        let locale = self.client.locale.get();
        let mut card = scaled_content_card(c.border, c.canvas, scale)
            .flex_none()
            .py(px(12. * scale))
            .gap(px(8. * scale))
            .child(
                settings_group_heading(messages::settings_cli_commands_title(locale), scale)
                    .mb(px(4. * scale)),
            );
        for (index, (id, guide, action, command)) in [
            (
                "cli-guide-status",
                messages::settings_cli_status_guide(locale),
                messages::settings_cli_copy_status(locale),
                "patina tracking status",
            ),
            (
                "cli-guide-install",
                messages::settings_cli_install_guide(locale),
                messages::settings_cli_copy_install(locale),
                INSTALL,
            ),
            (
                "cli-guide-update",
                messages::settings_cli_update_guide(locale),
                messages::settings_cli_copy_update(locale),
                UPDATE,
            ),
            (
                "cli-guide-path",
                messages::settings_cli_path_guide(locale),
                messages::settings_cli_copy_path(locale),
                "where.exe patina",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let row = div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(8. * scale))
                .child(
                    label(guide)
                        .text_size(px(12. * scale))
                        .text_color(c.secondary),
                )
                .child(self.cli_copy_row(id, action, command.into(), c, scale, cx));
            card = card.child(row.when(index > 0, |row| line_above(row.pt(px(8. * scale)), c, 0.)));
        }
        card
    }
}

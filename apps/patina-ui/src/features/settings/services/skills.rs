use super::*;
use gpui_kit::base::Button;
use std::time::Duration;

const SKILL_URL: &str = "https://github.com/Ceceliaee/patina/tree/main/skills/patina-cli";
const INSTALL: &str = "npx skills add Ceceliaee/patina --skill patina-cli";
const UPDATE: &str = "npx skills update patina-cli";

pub(super) struct SkillControls {
    method_focus: [FocusHandle; 2],
    commands: bool,
    feedback: Option<CopyFeedback>,
}

struct CopyFeedback {
    button: &'static str,
    success: bool,
    width: Pixels,
    _timeout: Task<()>,
}

impl SkillControls {
    pub(super) fn new(cx: &mut Context<Settings>) -> Self {
        Self {
            method_focus: [cx.focus_handle(), cx.focus_handle()],
            commands: false,
            feedback: None,
        }
    }

    pub(super) fn reset(&mut self) {
        self.commands = false;
        self.feedback = None;
    }
}

fn skill_button(
    id: &'static str,
    name: String,
    icon: Icon,
    c: quietpro::Palette,
    enabled: bool,
) -> Button {
    quietpro::text_button_with_icon(
        id,
        name,
        c,
        enabled,
        quietpro::glyph(icon, c.secondary),
        None,
    )
    .control_size(ControlSize::Medium)
    .flex_none()
    .text_size(px(12.))
    .font_weight(FontWeight::MEDIUM)
}

impl Settings {
    fn view_skill(&self, id: &'static str, c: quietpro::Palette) -> Button {
        skill_button(
            id,
            text(self.client.locale.get(), "settings.cliViewSkill"),
            Icon::SquareArrowOutUpRight,
            c,
            !self.busy(),
        )
        .on_click(|_, _, cx| cx.open_url(SKILL_URL))
    }

    fn copy_skill_command(
        &self,
        id: &'static str,
        command: &'static str,
        c: quietpro::Palette,
        cx: &Context<Self>,
    ) -> Button {
        let tr = |k| text(self.client.locale.get(), k);
        let action = tr(if command == INSTALL {
            "settings.cliCopyInstall"
        } else {
            "settings.cliCopyUpdate"
        });
        let feedback = self
            .services
            .skills
            .feedback
            .as_ref()
            .filter(|f| f.button == id);
        let (caption, icon) = match feedback {
            Some(f) if f.success => (tr("settings.webActivityHelpCopiedAction"), Icon::Check),
            Some(_) => (tr("settings.cliCopyFailed"), Icon::X),
            None => (action.clone(), Icon::Copy),
        };
        skill_button(id, caption, icon, c, !self.busy())
            .when_some(feedback, |button, f| button.min_w(f.width))
            .on_click(cx.listener(move |s, _, win, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(command.to_owned()));
                // GPUI reports no write result. Only acknowledge a matching clipboard.
                let success = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref()
                    == Some(command);
                let mut run = win.text_style().to_run(action.len());
                run.font.weight = FontWeight::MEDIUM;
                let line =
                    win.text_system()
                        .shape_line(action.clone().into(), px(12.), &[run], None);
                let timer = cx.background_executor().timer(Duration::from_secs(2));
                s.services.skills.feedback = Some(CopyFeedback {
                    button: id,
                    success,
                    // Keep the original caption width plus padding, border, icon and gap.
                    width: line.width.ceil() + px(24. + 2. + 14. + 8.),
                    _timeout: cx.spawn(async move |view, cx| {
                        timer.await;
                        let _ = view.update(cx, |s, cx| {
                            s.services.skills.feedback = None;
                            cx.notify();
                        });
                    }),
                });
                cx.notify();
            }))
    }

    pub(super) fn cli_skills_row(&self, c: quietpro::Palette, cx: &Context<Self>) -> Div {
        settings_rows_card(c).child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .min_h(px(SETTINGS_ROW_HEIGHT))
                .py(px(8.))
                .gap(px(8.))
                .child(
                    settings_row_label(text(self.client.locale.get(), "settings.cliSkills"))
                        .flex_none(),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(self.view_skill("cli-view-skill", c))
                        .child(self.copy_skill_command("cli-copy-install", INSTALL, c, cx)),
                ),
        )
    }

    pub(super) fn cli_guide_steps(&self, c: quietpro::Palette, cx: &Context<Self>) -> Div {
        let tr = |k| text(self.client.locale.get(), k);
        let description = |k| label(tr(k)).flex_none().text_color(c.secondary);
        let controls = &self.services.skills;
        let view = cx.weak_entity();
        let methods = quietpro::segmented_with_medium_labels(
            ("cli-install-method", tr("settings.cliInstallMethod")),
            [
                (
                    false,
                    tr("settings.cliAssistant"),
                    None,
                    controls.method_focus[0].clone(),
                ),
                (
                    true,
                    tr("settings.cliCommand"),
                    None,
                    controls.method_focus[1].clone(),
                ),
            ],
            controls.commands,
            !self.busy(),
            c,
            ControlSize::Medium,
            move |commands, _, cx| {
                let _ = view.update(cx, |s, cx| {
                    s.services.skills.commands = commands;
                    s.services.skills.feedback = None;
                    cx.notify();
                });
            },
        );
        let mut card = content_card(c.border, c.canvas)
            .flex_none()
            .gap(px(12.))
            .child(div().flex().child(methods));
        if controls.commands {
            card = card.child(description("settings.cliCommandGuide"));
            for (title, id, command) in [
                ("settings.cliInstall", "cli-guide-install", INSTALL),
                ("settings.cliUpdate", "cli-guide-update", UPDATE),
            ] {
                card = card.child(settings_row_label(tr(title))).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(label(command.to_owned()).text_size(px(12.)))
                        .child(self.copy_skill_command(id, command, c, cx)),
                );
            }
        } else {
            card = card
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(settings_row_label(tr("settings.cliFromGithub")))
                        .child(self.view_skill("cli-guide-view-skill", c)),
                )
                .child(description("settings.cliGithubGuide"))
                .child(settings_row_label(tr("settings.cliManual")))
                .child(description("settings.cliManualGuide"))
                .child(settings_row_label(tr("settings.cliUpdate")))
                .child(description("settings.cliUpdateGuide"));
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(12.))
            .child(description("settings.cliGuide"))
            .child(card)
            .child(description("settings.cliAccess"))
    }
}

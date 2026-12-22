use super::{
    Confirm, InstallSource, Manifest, Preview, Tools, label, manifest_name, status_label, store,
};
use crate::features::page_controls::update::{
    scaled_update_button, update_dialog_surface, with_release_notes,
};
use gpui_kit::{base::TestSupportExt, prelude::*, *};
use patina_desktop_protocol::tools::Capability;
use patina_i18n::{Locale, text};
use quietpro::{Icon, Palette};

pub(super) fn access_key(capability: Capability) -> &'static str {
    match capability {
        Capability::Panel => "tools.panelAccess",
        Capability::Timer => "tools.timerAccess",
        Capability::Focus => "tools.focusAccess",
        Capability::Reminders => "tools.remindersAccess",
    }
}

fn with_changes(
    mut body: Stateful<Div>,
    previous: &Manifest,
    next: &Manifest,
    locale: Locale,
    c: Palette,
    scale: f32,
) -> Stateful<Div> {
    for (from, to, title, id, icon, color) in [
        (
            previous,
            next,
            "tools.accessAdded",
            "tool-access-added",
            Icon::Plus,
            c.accent,
        ),
        (
            next,
            previous,
            "tools.accessRemoved",
            "tool-access-removed",
            Icon::Minus,
            c.secondary,
        ),
    ] {
        let mut difference = to
            .capabilities
            .iter()
            .filter(|cap| !from.capabilities.contains(cap))
            .peekable();
        if difference.peek().is_none() {
            continue;
        }
        body = body.child(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(4. * scale))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8. * scale))
                        .child(quietpro::glyph(icon, color).size(px(16. * scale)))
                        .child(
                            quietpro::group_heading(text(locale, title))
                                .text_size(px(14. * scale))
                                .line_height(px(20. * scale))
                                .id(id)
                                .test_support(),
                        ),
                )
                .children(difference.map(|cap| {
                    label(text(locale, access_key(*cap)))
                        .ml(px(24. * scale))
                        .text_size(px(14. * scale))
                        .line_height(px(20. * scale))
                })),
        );
    }
    if previous.requires_service != next.requires_service {
        let key = if next.requires_service {
            "tools.serviceRequired"
        } else {
            "tools.serviceRemoved"
        };
        body = body.child(
            label(text(locale, key))
                .id("tool-service-change")
                .test_support(),
        );
    }
    body
}

fn release_notes(preview: &Preview, locale: Locale) -> String {
    let tag = locale.tag();
    let translations = &preview.release_notes;
    let lookup = |tag: &str| {
        translations
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(tag))
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty())
    };
    if let Some(notes) = lookup(tag)
        .or_else(|| {
            tag.split_once('-')
                .and_then(|(language, _)| lookup(language))
        })
        .or_else(|| lookup("en-US"))
    {
        return notes.to_owned();
    }
    // These releases predate notes in signed plugin packages.
    let manifest = &preview.manifest;
    let key = match (manifest.id.as_str(), manifest.version.as_str()) {
        ("patina.focus", "0.5.1") => "tools.focusReleaseNotes051",
        ("patina.reminders", "0.5.2") => "tools.remindersReleaseNotes052",
        _ => "tools.noReleaseNotes",
    };
    text(locale, key)
}

fn body(scale: f32) -> Stateful<Div> {
    div()
        .id("tool-consent-body")
        .flex()
        .flex_col()
        .min_h_0()
        .gap(px(quietpro::CARD_TITLE_GAP * scale))
}

impl Tools {
    fn plugin_update_surface(
        &self,
        previous: &Manifest,
        preview: &Preview,
        c: Palette,
        win: &Window,
    ) -> (String, Div) {
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let manifest = &preview.manifest;
        // The market also offers repairs of the currently installed version.
        let (title, version) = if previous.version == manifest.version {
            (
                text(locale, "tools.updateTitle"),
                format!("v{}", manifest.version),
            )
        } else {
            (
                text(locale, "update.dialogAvailable"),
                format!("v{} → v{}", previous.version, manifest.version),
            )
        };
        // Leave the notes scrollbar in the right inset. On short windows the
        // body can also scroll if the permission changes alone exceed the space.
        let mut content = body(scale)
            .mr(-px(quietpro::CONTENT_INSET * scale))
            .pr(px(quietpro::CONTENT_INSET * scale))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(8. * scale))
                    .child(
                        label(manifest_name(manifest, locale))
                            .id("tool-update-name")
                            .min_w_0()
                            .test_support(),
                    )
                    .child(
                        label(version)
                            .id("tool-update-version")
                            .min_w_0()
                            .test_support(),
                    ),
            );
        content = with_changes(content, previous, manifest, locale, c, scale);
        if self.manifest_locked(manifest)
            && let Some(status) = self.purchase_label(&manifest.id, manifest.requires_service)
        {
            content = content.child(status_label(status));
        }
        let content = with_release_notes(
            content,
            release_notes(preview, locale),
            &self.update_notes_scroll,
            locale,
            c,
            win,
        );
        let surface = update_dialog_surface(c, win)
            .child(
                quietpro::heading(title.clone())
                    .text_size(px(16. * scale))
                    .id("tool-update-title")
                    .flex_none()
                    .test_support(),
            )
            .child(content.test_support());
        (title, surface)
    }

    pub(super) fn confirmation_surface(
        &self,
        confirm: &Confirm,
        c: Palette,
        win: &Window,
        cx: &mut Context<Self>,
    ) -> (String, Div) {
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let tr = |key| text(locale, key);
        let (manifest, removing) = match confirm {
            Confirm::Remove(tool, ..) => (&tool.manifest, true),
            Confirm::Install(_, preview, _) => (&preview.manifest, false),
        };
        let installed = self
            .tools
            .iter()
            .find(|t| !removing && t.manifest.id == manifest.id);
        let locked = self.manifest_locked(manifest);
        let enabled = removing || !locked;
        // A prior uninstall can leave a generation without an installed manifest.
        let update = match confirm {
            Confirm::Install(InstallSource::Official, preview, _) => installed
                .filter(|t| preview.replaces.as_deref() == Some(t.generation.as_str()))
                .map(|t| (&t.manifest, preview)),
            _ => None,
        };

        let (title, surface, cancel, accept) = if let Some((previous, preview)) = update {
            let (title, surface) = self.plugin_update_surface(previous, preview, c, win);
            (
                title,
                surface,
                scaled_update_button("cancel-tool", tr("update.later"), c, true, scale),
                scaled_update_button("confirm-tool", tr("tools.updateNow"), c, enabled, scale),
            )
        } else {
            let (title, action) = match confirm {
                Confirm::Remove(..) => ("tools.uninstallTitle", "tools.uninstall"),
                Confirm::Install(InstallSource::Official, ..) if installed.is_some() => {
                    ("tools.updateTitle", store::offer_action(true))
                }
                _ => ("tools.installTitle", store::offer_action(false)),
            };
            let title = tr(title);
            let header = quietpro::scaled_settings_title(
                c,
                store::plugin_icon(&manifest.id),
                title.clone(),
                scale,
            )
            .flex_none()
            .child(
                quietpro::IconControl::new("close-consent", tr("common.close"), Icon::X)
                    .scaled(scale)
                    .action(
                        c,
                        cx.listener(|t, _, win, cx| t.cancel_store_confirmation(win, cx)),
                    ),
            );
            let version = installed
                .filter(|t| t.manifest.version != manifest.version)
                .map_or_else(
                    || manifest.version.clone(),
                    |t| format!("{} → {}", t.manifest.version, manifest.version),
                );
            let mut content = body(scale).overflow_y_scroll().child(
                quietpro::scaled_settings_rows_card(c, scale)
                    .flex_none()
                    .child(
                        quietpro::scaled_settings_row(scale)
                            .gap(px(8. * scale))
                            .child(
                                quietpro::scaled_settings_row_label(
                                    manifest_name(manifest, locale),
                                    scale,
                                )
                                .min_w_0()
                                .truncate(),
                            )
                            .child(
                                quietpro::caption(version, c)
                                    .text_size(px(12. * scale))
                                    .min_w_0()
                                    .truncate(),
                            ),
                    ),
            );
            match confirm {
                Confirm::Install(source, preview, _) => {
                    content = content
                        .child(label(manifest.id.clone()))
                        .child(label(format!("Ed25519 ･ {}", preview.publisher)))
                        .child(label(match source {
                            InstallSource::Local(path) => path.display().to_string(),
                            InstallSource::Official => tr("tools.officialPlugins"),
                        }))
                        .children(
                            manifest
                                .capabilities
                                .iter()
                                .map(|cap| label(tr(access_key(*cap)))),
                        );
                    if let Some(status) =
                        self.purchase_label(&manifest.id, manifest.requires_service)
                    {
                        content = content.child(status_label(status));
                    }
                }
                Confirm::Remove(_, stopping, _) => {
                    content =
                        content.child(label(tr("tools.uninstallDeletesData")).text_color(c.danger));
                    if !locked {
                        for (i, name) in stopping.iter().enumerate() {
                            content = content.child(label(name.clone()).id(("stopping", i)));
                        }
                    }
                }
            }
            let surface = quietpro::scaled_dialog_surface(c, win.viewport_size(), scale)
                .w(px(if removing { 420. } else { 560. }) * scale)
                .child(header)
                .child(content.test_support());
            let colors = if removing {
                store::danger_colors(c)
            } else {
                store::primary_colors(c, enabled)
            };
            (
                title,
                surface,
                quietpro::scaled_text_button("cancel-tool", tr("common.cancel"), c, true, scale),
                quietpro::scaled_text_button("confirm-tool", tr(action), colors, enabled, scale),
            )
        };
        let actions = quietpro::scaled_dialog_actions(scale)
            .child(
                cancel
                    .on_click(cx.listener(|t, _, win, cx| t.cancel_store_confirmation(win, cx)))
                    .track_focus(&self.cancel_focus),
            )
            .child(
                accept
                    .on_click(cx.listener(|t, _, win, cx| t.confirm(win, cx)))
                    .track_focus(&self.confirm_focus),
            );
        (title, surface.child(actions))
    }
}

#[cfg(test)]
mod tests {
    use super::{Capability, Locale, Manifest, Preview, release_notes, text};

    #[test]
    fn update_notes_follow_the_preview_locale_and_target_release() {
        let mut preview = Preview {
            manifest: Manifest {
                id: "patina.reminders".into(),
                name: "Reminder".into(),
                version: "0.5.2".into(),
                api: 8,
                entry: "panel".into(),
                capabilities: vec![Capability::Panel, Capability::Timer, Capability::Reminders],
                requires_service: false,
                presentation: None,
            },
            release_notes: Default::default(),
            digest: String::new(),
            publisher: String::new(),
            replaces: None,
        };
        for &locale in Locale::ALL {
            assert_eq!(
                release_notes(&preview, locale),
                text(locale, "tools.remindersReleaseNotes052")
            );
        }
        preview.manifest.version = "0.5.3".into();
        assert_eq!(
            release_notes(&preview, Locale::ZhCn),
            text(Locale::ZhCn, "tools.noReleaseNotes")
        );
        preview.release_notes = [
            ("en-US".into(), "English note".into()),
            ("zh".into(), "中文说明".into()),
            ("zh-cn".into(), "简体中文说明".into()),
        ]
        .into();
        assert_eq!(release_notes(&preview, Locale::ZhCn), "简体中文说明");
        assert_eq!(release_notes(&preview, Locale::Es), "English note");
        preview.release_notes.remove("zh-cn");
        assert_eq!(release_notes(&preview, Locale::ZhCn), "中文说明");
    }
}

use super::*;
use crate::features::page_controls::update::{update_dialog_surface, with_release_notes};
use patina_i18n::Locale;
use std::sync::LazyLock;

fn localized_notes(notes: &str, locale: Locale) -> Option<&str> {
    let selected = if let Some(body) = notes.strip_prefix("zh-CN:") {
        let (chinese, english) = body.split_once("\nen-US:").unwrap_or((body, ""));
        let (chinese, english) = (chinese.trim(), english.trim());
        if !english.is_empty() && (locale != Locale::ZhCn || chinese.is_empty()) {
            english
        } else {
            chinese
        }
    } else {
        notes.strip_prefix("en-US:").map(str::trim).unwrap_or(notes)
    };
    (!selected.trim().is_empty()).then_some(selected)
}

static SUPPORT_MARKS: LazyLock<(Arc<Image>, Arc<Image>)> = LazyLock::new(|| {
    let png = |bytes: &[u8]| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
    (
        png(include_bytes!(
            "../../../assets/about/wechat-reward-mark.png"
        )),
        png(include_bytes!("../../../assets/about/kofi-mark.png")),
    )
});

fn card_heading(title: String, mark: impl IntoElement, scale: f32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8. * scale))
        .child(
            div()
                .flex_none()
                .size(px(quietpro::UNFRAMED_APP_ICON_SIZE * scale))
                .child(mark),
        )
        .child(
            quietpro::group_heading(title)
                .text_size(px(14. * scale))
                .line_height(px(20. * scale)),
        )
}

impl About {
    pub(super) fn external(
        &mut self,
        url: String,
        failure: &'static str,
        close: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opening {
            return;
        }
        self.opening = true;
        self.link_error = None;
        let from_feedback = matches!(self.dialog, Some(DialogKind::Feedback));
        let request = self.client.open_external(url);
        cx.spawn_in(win, async move |view, cx| {
            let result = request.await;
            let _ = view.update_in(cx, |s, win, cx| {
                s.opening = false;
                match result {
                    Err(_) if from_feedback => {
                        cx.emit(crate::windows::main::Feedback(text(
                            s.client.locale.get(),
                            failure,
                        )));
                    }
                    Err(_) => s.link_error = Some(failure),
                    Ok(()) if close => s.dismiss(win, cx),
                    Ok(()) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn progress(&self, status: &Snapshot, c: quietpro::Palette, scale: f32) -> Div {
        let tr = |key| text(self.client.locale.get(), key);
        let size = status.release.as_ref().map_or(0, |r| r.size);
        let percent = (size > 0 && status.received_bytes > 0)
            .then(|| (status.received_bytes as f64 / size as f64).min(1.) as f32);
        div()
            .flex()
            .flex_col()
            .gap(px(4. * scale))
            .text_size(px(14. * scale))
            .child(
                label(match percent {
                    None => tr("update.progressPending"),
                    Some(fraction) => format!(
                        "{:.0}% ･ {:.1} / {:.1} MiB",
                        fraction * 100.,
                        status.received_bytes as f64 / 1048576.,
                        size as f64 / 1048576.
                    ),
                })
                .whitespace_nowrap()
                .flex_none()
                .test_support(),
            )
            .child(
                div()
                    .id("update-progress")
                    .role(Role::ProgressIndicator)
                    .aria_label(tr("update.downloading"))
                    .h(px(6. * scale))
                    .w_full()
                    .bg(c.track)
                    .rounded_full()
                    .when_some(percent, |bar, fraction| {
                        bar.aria_value(format!("{:.0}%", fraction * 100.)).child(
                            div()
                                .h_full()
                                .w(relative(fraction))
                                .bg(c.secondary)
                                .rounded_full(),
                        )
                    })
                    .test_support(),
            )
    }
    pub(super) fn detail_dialog(
        &self,
        kind: DialogKind,
        status: &Snapshot,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> quietpro::ModalDialog {
        let c = self.client.palette(win);
        let scale = MainLayout::for_window(win).scale;
        let tr = |key| text(self.client.locale.get(), key);
        let title = tr(match kind {
            DialogKind::Feedback => "about.feedbackDialog.title",
            DialogKind::Support => "update.support",
            DialogKind::Update if self.install_error => "update.installFailedDialog",
            DialogKind::Update => match status.phase {
                Phase::Failed if status.release.is_some() => "update.downloadFailedDialog",
                Phase::Failed => "update.checkFailedDialog",
                Phase::Ready => "update.dialogDownloaded",
                Phase::Installing => "update.dialogInstalling",
                Phase::Checking => "update.checkingUpdates",
                Phase::Downloading => "update.dialogDownloading",
                _ => "update.dialogAvailable",
            },
        });
        let support = matches!(kind, DialogKind::Support);
        let mut content = match kind {
            DialogKind::Update => update_dialog_surface(c, win),
            DialogKind::Feedback | DialogKind::Support => {
                quietpro::scaled_dialog_surface(c, win.viewport_size(), scale).w(px(400. * scale))
            }
        }
        .child(
            if matches!(kind, DialogKind::Support | DialogKind::Feedback) {
                div()
                    .flex()
                    .flex_none()
                    .items_start()
                    .gap(px(8. * scale))
                    .child(
                        heading(title.clone())
                            .text_size(px(16. * scale))
                            .min_w_0()
                            .flex_1(),
                    )
                    .child(
                        quietpro::IconControl::new("close-about", tr("common.close"), Icon::X)
                            .scaled(scale)
                            .disabled(self.opening)
                            .action(c, cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                    )
                    .into_any_element()
            } else {
                heading(title.clone())
                    .text_size(px(16. * scale))
                    .flex_none()
                    .into_any_element()
            },
        )
        .track_focus(&self.content_focus)
        .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
            if event.keystroke.key == "escape" {
                s.dismiss(w, cx);
                cx.stop_propagation();
            }
        }));
        if matches!(kind, DialogKind::Update) {
            let mut body = div()
                .id("update-dialog-body")
                .flex()
                .flex_col()
                .min_h_0()
                .gap(px(quietpro::CARD_TITLE_GAP * scale));
            if let Some(release) = &status.release {
                body = body.child(
                    label(format!(
                        "v{} → v{}",
                        status.installed_version, release.version
                    ))
                    .flex_none()
                    .test_support(),
                );
            }
            let automatic = status.can_update_automatically();
            let detail = match status.phase {
                _ if self.install_error => "update.installErrorDetail",
                Phase::Available if automatic && status.background_install_supported => {
                    "update.backgroundAvailableDetail"
                }
                Phase::Available if automatic => "update.backgroundDownloadOnlyDetail",
                Phase::Downloading if automatic && status.background_install_supported => {
                    "update.backgroundDownloadingDetail"
                }
                Phase::Ready if automatic && status.background_install_supported => {
                    "update.backgroundReadyDetail"
                }
                Phase::Ready => "update.dialogDownloadedDetail",
                Phase::Installing => "update.dialogInstallingDetail",
                Phase::Checking => "update.checkingUpdates",
                Phase::Downloading => "update.dialogDownloadingDetail",
                Phase::Failed if status.release.is_some() => "update.downloadErrorDetail",
                Phase::Failed => "update.checkErrorDetail",
                _ => "update.dialogAvailableDetail",
            };
            body = body.child(label(tr(detail)).flex_none().test_support());
            if status.phase == Phase::Failed || self.install_error {
                body = body.child(div().flex().child(self.manual_download_button(
                    "manual-dialog-download",
                    status,
                    c,
                    scale,
                    cx,
                )));
            }
            if status.phase == Phase::Downloading {
                body = body.child(self.progress(status, c, scale).flex_none());
            }
            if let Some(release) = &status.release
                && let Some(notes) = localized_notes(&release.notes, self.client.locale.get())
            {
                body = with_release_notes(
                    body,
                    notes.to_owned(),
                    &self.notes_scroll,
                    self.client.locale.get(),
                    c,
                    win,
                );
            }
            if let Some(error) = self.link_error {
                body = body.child(label(tr(error)).text_color(c.danger));
            }
            if self.install_error
                && let Some(error) = &status.error
            {
                body = body.child(label(error.clone()).text_color(c.danger).test_support());
            }
            content = content.child(body.test_support());
            let busy = matches!(
                status.phase,
                Phase::Checking | Phase::Downloading | Phase::Installing
            );
            let release_url = status.release.as_ref().map_or_else(
                || RELEASES.into(),
                |r| format!("{RELEASES}/tag/v{}", r.version),
            );
            let mut actions = quietpro::scaled_dialog_actions(scale)
                .child(
                    scaled_update_button(
                        "later-update",
                        tr("update.later"),
                        c,
                        status.phase != Phase::Installing,
                        scale,
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                )
                .child(
                    scaled_update_button(
                        "release-link",
                        tr("update.releaseNotes"),
                        c,
                        !self.opening,
                        scale,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.external(
                            release_url.clone(),
                            "toast.releaseNotesOpenFailed",
                            false,
                            w,
                            cx,
                        )
                    })),
                );
            if status.phase == Phase::Ready {
                actions = actions.child(
                    scaled_update_button(
                        "install-detail",
                        tr(if self.install_error {
                            "update.installAgain"
                        } else {
                            "update.restartInstall"
                        }),
                        c,
                        true,
                        scale,
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.request_install(w, cx))),
                );
            } else if status.release.is_some() && !busy {
                actions = actions.child(
                    scaled_update_button(
                        "download-detail",
                        tr("update.downloadNow"),
                        c,
                        true,
                        scale,
                    )
                    .on_click(
                        cx.listener(|s, _, w, cx| s.update_request(Request::Download, w, cx)),
                    ),
                );
            }
            if status.phase == Phase::Failed || self.install_error {
                actions = actions.child(
                    scaled_update_button("retry-update", tr("update.checkAgain"), c, !busy, scale)
                        .on_click(
                            cx.listener(|s, _, w, cx| s.update_request(Request::Recheck, w, cx)),
                        ),
                );
            }
            content = content.child(actions);
        } else {
            if support {
                content = content.child(
                    label(tr("about.supportDialog.description"))
                        .text_size(px(12. * scale))
                        .font_weight(FontWeight::MEDIUM),
                );
            }
            let (qr_heading, link_heading) = if support {
                let (wechat, kofi) = &*SUPPORT_MARKS;
                let mark = |image: &Arc<Image>| {
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                };
                (
                    card_heading(
                        tr("about.supportDialog.wechatTitle"),
                        mark(wechat).rounded_full(),
                        scale,
                    ),
                    card_heading(tr("about.supportDialog.kofiTitle"), mark(kofi), scale),
                )
            } else {
                let mark = |data: &[u8]| svg().data(data).size_full().text_color(c.secondary);
                (
                    card_heading(
                        tr("about.feedbackDialog.qqTitle"),
                        mark(include_bytes!("../../../assets/about/qq-channel.svg")),
                        scale,
                    ),
                    card_heading(
                        tr("about.feedbackDialog.githubTitle"),
                        mark(include_bytes!("../../../assets/about/github.svg")),
                        scale,
                    ),
                )
            };
            let card = || {
                scaled_content_card(c.border, c.canvas, scale)
                    .w_full()
                    .flex_shrink_0()
                    .py(px(12. * scale) + px(1.))
                    .gap(px(quietpro::CARD_TITLE_GAP * scale))
            };
            let qr_card = card()
                .child(qr_heading)
                .when_some(self.image.clone(), |d, image| {
                    d.child(
                        img(image)
                            .self_center()
                            .size(px(220. * scale))
                            .object_fit(ObjectFit::Contain),
                    )
                });
            let name = tr(if support {
                "about.supportDialog.openKofi"
            } else {
                "about.feedbackDialog.githubAction"
            });
            let hit_padding = px(8. * scale);
            let link_card = card().child(link_heading).child(
                gpui_kit::base::Button::new("external")
                    .accessibility_label(name)
                    .disabled(self.opening)
                    .py(hit_padding)
                    .my(-hit_padding)
                    .w_full()
                    .when_some(self.badge.clone(), |b, image| {
                        b.child(
                            img(image)
                                .w_full()
                                .h(px(36. * scale))
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.external(
                            if support { SUPPORT } else { FEEDBACK }.into(),
                            if support {
                                "toast.supportOpenFailed"
                            } else {
                                "toast.feedbackOpenFailed"
                            },
                            !support,
                            w,
                            cx,
                        )
                    })),
            );
            content = content.child(
                div()
                    .id("about-dialog-body")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(quietpro::SECTION_GROUP_GAP * scale))
                            .child(qr_card)
                            .child(link_card),
                    ),
            );
            if let Some(error) = self.link_error {
                content = content.child(label(tr(error)).text_color(c.danger));
            }
        }
        let weak = cx.weak_entity();
        quietpro::modal_dialog(
            title,
            self.focus.clone(),
            content,
            move |w, cx| {
                let _ = weak.update(cx, |s, cx| s.dismiss(w, cx));
            },
            cx,
        )
        .close_on_escape(false)
    }
}

#[cfg(test)]
mod tests {
    use super::{Locale, localized_notes};

    #[test]
    fn tagged_release_notes_select_one_available_language() {
        for &locale in Locale::ALL {
            for (raw, expected) in [
                ("", None),
                (" \t\n", None),
                ("  Legacy note  ", Some("  Legacy note  ")),
                ("en-US:  Older English feed  ", Some("Older English feed")),
            ] {
                assert_eq!(localized_notes(raw, locale), expected, "{locale:?} {raw:?}");
            }
            for chinese in ["", "中文说明"] {
                for english in ["", "Release notes"] {
                    let preferred = if locale == Locale::ZhCn {
                        [chinese, english]
                    } else {
                        [english, chinese]
                    };
                    let expected = preferred.into_iter().find(|text| !text.is_empty());
                    for newline in ["\n", "\r\n"] {
                        for padding in ["", "  "] {
                            let tagged = format!(
                                "zh-CN:{padding}{chinese}{padding}{newline}en-US:{padding}{english}{padding}"
                            );
                            assert_eq!(
                                localized_notes(&tagged, locale),
                                expected,
                                "{locale:?} {tagged:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

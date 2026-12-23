use super::Tools;
use gpui_kit::{base::TestSupportExt, prelude::*, *};
use patina_activity_model::{
    NoticeDelivery, NoticePreferences, NoticePreferencesPatch, NoticeSound,
};
use patina_desktop_protocol::tools::{ToolCall, call};
use patina_i18n::text;
use quietpro::{ControlSize, Icon, IconControl};

pub(super) struct SettingsDialog {
    from_locked_plugin: bool,
    preferences: Option<NoticePreferences>,
    focus: Option<FocusHandle>,
    title_focus: FocusHandle,
    delivery_focus: [FocusHandle; 2],
    account_focus: [FocusHandle; 2],
}

pub(super) fn group(title: String, colors: quietpro::Palette, scale: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(quietpro::SUBHEADING_GAP * scale))
        .child(
            quietpro::group_heading(title)
                .text_size(px(14. * scale))
                .line_height(px(20. * scale))
                .text_color(colors.secondary)
                .test_support(),
        )
}

pub(super) fn row_label(name: String, scale: f32) -> Stateful<Div> {
    quietpro::scaled_settings_row_label(name, scale)
        .font_weight(FontWeight::BOLD)
        .min_w_0()
}

pub(super) fn row(name: String, scale: f32) -> Div {
    quietpro::scaled_settings_row(scale)
        .gap(px(quietpro::SUBHEADING_GAP * scale))
        .child(row_label(name, scale).flex_1())
}

impl Tools {
    pub(super) fn open_settings(&mut self, from_locked_plugin: bool, cx: &mut Context<Self>) {
        self.settings = Some(SettingsDialog {
            from_locked_plugin,
            preferences: None,
            focus: None,
            title_focus: cx.focus_handle(),
            delivery_focus: std::array::from_fn(|_| cx.focus_handle()),
            account_focus: std::array::from_fn(|_| cx.focus_handle()),
        });
        self.request_preferences(call::preferences(), cx);
        self.read_account(cx);
    }

    fn request_preferences(
        &mut self,
        request: ToolCall<NoticePreferences>,
        cx: &mut Context<Self>,
    ) {
        self.run(
            request,
            |this, value, _| {
                if let Some(settings) = &mut this.settings {
                    settings.preferences = Some(value);
                }
            },
            cx,
        );
    }

    fn close_settings(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.account.has_overlay() {
            return;
        }
        self.account.close_settings();
        let from_locked_plugin = self
            .settings
            .take()
            .is_some_and(|dialog| dialog.from_locked_plugin);
        self.error = None;
        if from_locked_plugin
            && self.locked_selection()
            && self.account.status.configured
            && self.can_open_plugin_login()
        {
            win.focus(&self.locked_plugin_focus, cx);
        } else {
            win.focus(&self.settings_focus, cx);
        }
        if std::mem::take(&mut self.refresh_pending) {
            self.background_refresh(cx);
        }
        cx.notify();
    }

    pub(super) fn settings_dialogs(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<quietpro::ModalDialog> {
        let Some(settings) = self.settings_dialog(win, cx) else {
            return Vec::new();
        };
        self.watch_account(win, cx);
        let mut dialogs = vec![settings];
        if let Some(overlay) = self.account_dialog(win, cx) {
            dialogs.push(overlay);
        }
        dialogs
    }

    fn settings_dialog(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<quietpro::ModalDialog> {
        let dialog = self.settings.as_mut()?;
        // Wait for the first read only. Retrying and saving keep the same modal.
        let opening = dialog.focus.is_none();
        if opening && (self.busy || self.account.reading()) {
            return None;
        }
        let topmost = !self.account.has_overlay();
        let ready = !self.busy && topmost;
        let focus = dialog
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let tr = |key| text(self.client.locale.get(), key);
        let title = tr("tools.settingsTitle");
        let header = quietpro::scaled_settings_title(colors, Icon::Settings, title.clone(), scale)
            .flex_none()
            .track_focus(&dialog.title_focus)
            .when_some(
                self.error.as_ref().filter(|_| dialog.preferences.is_some()),
                |header, error| {
                    header.child(quietpro::with_text_tooltip(
                        quietpro::caption(error.clone(), colors)
                            .text_size(px(12. * scale))
                            .id("settings-save-error")
                            .test_support()
                            .role(Role::Alert)
                            .aria_label(error.clone())
                            .text_color(colors.danger)
                            .max_w(relative(0.5))
                            .min_w_0()
                            .truncate(),
                        error.clone(),
                        colors,
                    ))
                },
            )
            .child(
                IconControl::new("close-tool-settings", tr("common.close"), Icon::X)
                    .scaled(scale)
                    .disabled(!ready)
                    .action(
                        colors,
                        cx.listener(|t, _, win, cx| t.close_settings(win, cx)),
                    ),
            );
        let mut notifications = group(tr("tools.notificationGroup"), colors, scale);
        if let Some(p) = &dialog.preferences {
            let options = [
                (NoticeDelivery::Notification, "tools.notificationSoftware"),
                (NoticeDelivery::Dialog, "tools.notificationDialog"),
            ];
            if topmost && (opening || (!self.busy && dialog.title_focus.is_focused(win))) {
                let selected = usize::from(p.delivery == NoticeDelivery::Dialog);
                win.focus(&dialog.delivery_focus[selected], cx);
            }
            let delivery_label = tr("tools.notificationDelivery");
            let view = cx.weak_entity();
            let delivery =
                row(delivery_label.clone(), scale).child(quietpro::segmented_with_medium_labels(
                    ("notification-delivery", delivery_label),
                    options
                        .into_iter()
                        .zip(&dialog.delivery_focus)
                        .map(|((value, key), focus)| (value, tr(key), None, focus.clone())),
                    p.delivery,
                    ready,
                    colors,
                    ControlSize::Medium.scaled(scale),
                    move |value, _, cx| {
                        let _ = view.update(cx, |t, cx| {
                            t.request_preferences(
                                call::save_preferences(NoticePreferencesPatch {
                                    delivery: Some(value),
                                    sound: None,
                                }),
                                cx,
                            )
                        });
                    },
                ));
            let sound_label = tr("tools.notificationSound");
            let view = cx.weak_entity();
            let sound = row(sound_label.clone(), scale).child(
                quietpro::Dropdown::new(
                    "notification-sound",
                    sound_label,
                    [
                        (NoticeSound::Default, tr("tools.notificationSoundDefault")),
                        (NoticeSound::Bell, tr("tools.notificationSoundBell")),
                        (NoticeSound::Clear, tr("tools.notificationSoundClear")),
                        (NoticeSound::None, tr("tools.notificationSoundNone")),
                    ],
                    p.sound,
                    colors,
                    move |value, _, cx| {
                        let _ = view.update(cx, |t, cx| {
                            t.request_preferences(
                                call::save_preferences(NoticePreferencesPatch {
                                    delivery: None,
                                    sound: Some(value),
                                }),
                                cx,
                            )
                        });
                    },
                )
                .trigger_size(ControlSize::Medium.scaled(scale))
                .value_typography(px(12. * scale), FontWeight::MEDIUM)
                .selected_option_color(colors.text)
                .disabled(!ready),
            );
            notifications = notifications.child(
                quietpro::scaled_settings_rows_card(colors, scale)
                    .child(delivery)
                    .child(quietpro::line_above(sound, colors, 0.)),
            );
        } else {
            if opening && topmost {
                win.focus(&dialog.title_focus, cx);
            }
            let title_focus = dialog.title_focus.clone();
            let status = match &self.error {
                Some(error) => super::label(error.clone()).role(Role::Alert),
                None => super::status_label(tr("common.loading")),
            };
            notifications = notifications.child(
                div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .min_h(px(2. * quietpro::SETTINGS_ROW_HEIGHT * scale))
                    .gap(px(quietpro::SUBHEADING_GAP * scale))
                    .child(status)
                    .child(
                        super::store::action_button(
                            "retry-tool-settings",
                            tr("common.retry"),
                            colors,
                            ready,
                            scale,
                        )
                        .on_click(cx.listener(move |t, _, win, cx| {
                            win.focus(&title_focus, cx);
                            t.request_preferences(call::preferences(), cx)
                        })),
                    ),
            );
        }
        if topmost && let Some(index) = self.account.take_return_focus() {
            win.focus(&dialog.account_focus[index], cx);
        }
        let account_focus = dialog.account_focus.clone();
        let body = div()
            .id("tool-settings-body")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(quietpro::SECTION_GROUP_GAP * scale))
            .child(self.account_group(&account_focus, win, cx))
            .child(notifications);
        let surface = quietpro::scaled_dialog_surface(colors, win.viewport_size(), scale)
            .id("tool-settings-dialog")
            .test_support()
            .w(px(600. * scale))
            .child(header)
            .child(body)
            .on_key_down(cx.listener(|t, e: &KeyDownEvent, win, cx| {
                if e.keystroke.key == "escape" {
                    t.close_settings(win, cx);
                    cx.stop_propagation();
                }
            }));
        let view = cx.weak_entity();
        Some(
            quietpro::modal_dialog(
                title,
                focus,
                surface,
                move |win, cx| {
                    let _ = view.update(cx, |t, cx| t.close_settings(win, cx));
                },
                cx,
            )
            .layer(0, topmost)
            .close_on_escape(false)
            .close_on_backdrop_press(ready),
        )
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::Tools;
    use crate::client::Client;
    use crate::features::tools::tests::next_tool_request;
    use gpui_kit::{AppContext, TestAppContext, WindowOptions, test::TestWindowExt};
    use patina_desktop_protocol::{Reply, RequestError, tools::ToolRequest};

    #[gpui_kit::test]
    fn settings_read_failure_can_be_retried_and_dismissed(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (client, requests) = Client::test_connection();
        let (handle, page) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|cx| Tools::new(client.clone(), None, cx))
            })
            .unwrap()
        });
        let (list, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected tool list")
        };
        client.test_answer(list, Reply::Tools((vec![], false, None)));
        cx.run_until_parked();
        for trigger in ["tool-settings", "retry-tool-settings"] {
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                let before = win
                    .try_find("tool-settings-dialog")
                    .map(|dialog| dialog.bounds());
                win.click(trigger, cx);
                win.render_frame(cx);
                win.find("tool-empty");
                assert_eq!(
                    win.try_find("tool-settings-dialog")
                        .map(|dialog| dialog.bounds()),
                    before
                );
            })
            .unwrap();
            let (id, ToolRequest::Preferences) = next_tool_request(&requests) else {
                panic!("expected preferences read")
            };
            if trigger == "tool-settings" {
                let (account, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
                    panic!("expected a cached account read")
                };
                client.test_answer(account, Reply::PluginAccount(Default::default()));
            }
            client.test_reject(id, RequestError::Disconnected);
            cx.run_until_parked();
        }
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("retry-tool-settings").is_some());
            win.find("tool-empty");
            win.press("escape", cx);
            win.render_frame(cx);
            assert!(page.read(cx).settings.is_none());
            assert!(page.read(cx).settings_focus.is_focused(win));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn choosing_default_again_requests_another_sound_preview(cx: &mut TestAppContext) {
        use patina_activity_model::{NoticeDelivery, NoticePreferences, NoticeSound};
        cx.update(gpui_kit::init);
        let (client, requests) = Client::test_connection();
        let (handle, page) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|cx| Tools::new(client.clone(), None, cx))
            })
            .unwrap()
        });
        let (list, _) = next_tool_request(&requests);
        client.test_answer(list, Reply::Tools((vec![], false, None)));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            let empty = win.find("tool-empty").bounds();
            win.click("tool-settings", cx);
            win.render_frame(cx);
            assert!(win.try_find("tool-settings-dialog").is_none());
            assert_eq!(win.find("tool-empty").bounds(), empty);
        })
        .unwrap();
        let (read, ToolRequest::Preferences) = next_tool_request(&requests) else {
            panic!("expected preferences read")
        };
        let mut saved = NoticePreferences {
            delivery: NoticeDelivery::Dialog,
            sound: NoticeSound::Bell,
        };
        client.test_answer(read, Reply::NoticePreferences(saved.clone()));
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("tool-settings-dialog").is_none());
        })
        .unwrap();
        let (account, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
            panic!("expected a cached account read")
        };
        client.test_answer(account, Reply::PluginAccount(Default::default()));
        cx.run_until_parked();
        let bounds = cx
            .update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                win.find("plugin-account");
                let settings = page.read(cx).settings.as_ref().unwrap();
                assert!(settings.delivery_focus[1].is_focused(win));
                let bounds = win.find("tool-settings-dialog").bounds();
                win.press("tab", cx);
                bounds
            })
            .unwrap();
        for save_failed in [false, false, true] {
            cx.update_window(handle, |_, win, cx| {
                win.press("enter", cx);
                win.press("home", cx);
                win.press("enter", cx);
                win.render_frame(cx);
                assert_eq!(win.find("tool-settings-dialog").bounds(), bounds);
            })
            .unwrap();
            let (id, ToolRequest::SavePreferences(patch)) = next_tool_request(&requests) else {
                panic!("expected sound selection")
            };
            assert_eq!(patch.sound, Some(NoticeSound::Default));
            assert_eq!(patch.delivery, None);
            if save_failed {
                client.test_reject(id, RequestError::Busy);
            } else {
                saved.apply(patch);
                client.test_answer(id, Reply::NoticePreferences(saved.clone()));
            }
            cx.run_until_parked();
            cx.update_window(handle, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(win.find("tool-settings-dialog").bounds(), bounds);
                assert_eq!(win.try_find("settings-save-error").is_some(), save_failed);
            })
            .unwrap();
        }
    }
}

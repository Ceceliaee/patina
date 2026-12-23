use super::{Tools, settings, store};
use gpui_kit::{
    base::{
        TestSupportExt,
        input::{InputAccessibility, InputEvent, InputState},
    },
    prelude::*,
    *,
};
use patina_desktop_protocol::tools::{AccountError, PluginAccount, call};
use patina_i18n::text;
use quietpro::{Icon, IconControl, TextInput};
use std::time::Duration;

#[derive(Default)]
pub(super) struct State {
    pub(super) status: PluginAccount,
    task: Option<Task<()>>,
    registration_timer: Option<Task<()>>,
    activation: Option<Subscription>,
    reading: bool,
    read_failed: bool,
    error: Option<AccountError>,
    enter_after_read: bool,
    login: Option<Login>,
    return_focus: Option<usize>,
}

struct Login {
    focus: FocusHandle,
    fields: Option<LoginFields>,
    sent: bool,
    focus_code: Option<String>,
    local_demo: bool,
}

// Keep credentials out of the plugin panel's dynamic inputs and drafts.
// Dropping the dialog also drops its editors and subscriptions.
struct LoginFields {
    email: Entity<InputState>,
    code: Entity<InputState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Request {
    Read,
    Poll,
    Refresh,
    Register,
    Cancel,
    Send,
    Login,
    Manage,
    Logout,
}

fn masked_email(email: &str) -> String {
    let Some((local, domain)) = email.split_once('@') else {
        return "***".into();
    };
    let visible = local.chars().count().saturating_sub(1).min(3);
    let prefix: String = local.chars().take(visible).collect();
    format!("{prefix}***@{domain}")
}

fn error_key(error: AccountError) -> &'static str {
    match error {
        AccountError::InvalidEmail => "tools.accountInvalidEmail",
        AccountError::InvalidCode => "tools.accountInvalidCode",
        AccountError::NotRegistered => "tools.accountNotRegistered",
        AccountError::RateLimited => "tools.accountRateLimited",
        AccountError::Unavailable => "tools.accountFailed",
    }
}

impl State {
    pub(super) fn reading(&self) -> bool {
        self.reading
    }

    pub(super) fn has_overlay(&self) -> bool {
        self.login.is_some()
    }

    pub(super) fn take_return_focus(&mut self) -> Option<usize> {
        self.return_focus.take()
    }

    pub(super) fn close_settings(&mut self) {
        // Registration belongs to the host. Its local status only needs
        // polling while the settings dialog is visible.
        self.registration_timer = None;
        self.activation = None;
        self.enter_after_read = false;
        self.return_focus = None;
    }
}

impl Tools {
    pub(super) fn can_open_plugin_login(&self) -> bool {
        !self.busy && self.settings.is_none() && self.account.task.is_none()
    }

    pub(super) fn open_plugin_login(&mut self, cx: &mut Context<Self>) {
        if !self.can_open_plugin_login() {
            return;
        }
        let from_locked_plugin = !self.manager && self.locked_selection();
        if self.manager {
            self.manager = false;
            self.store = Default::default();
            self.store_focus = None;
            self.error = None;
        }
        self.account.enter_after_read = true;
        self.open_settings(from_locked_plugin, cx);
    }

    pub(super) fn read_account(&mut self, cx: &mut Context<Self>) {
        self.account_request(Request::Read, cx);
    }

    pub(super) fn watch_account(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.account.activation.is_none() && self.account.status.configured {
            self.account.activation = Some(cx.observe_window_activation(win, |this, win, cx| {
                if win.is_window_active() && this.settings.is_some() && !this.account.read_failed {
                    if this.account.status.pending {
                        this.account_request(Request::Poll, cx);
                    } else if this.account.status.email.is_some() {
                        // Detect account changes, purchases and refunds on
                        // return from the browser. Never poll the network at idle.
                        this.account_request(Request::Refresh, cx);
                    }
                }
            }));
        }
        if self.account.registration_timer.is_some()
            || self.account.task.is_some()
            || self.account.read_failed
            || !self.account.status.configured
            || !self.account.status.pending
        {
            return;
        }
        let delay = Duration::from_secs(if self.account.error.is_some() { 5 } else { 1 });
        let timer = cx.background_executor().timer(delay);
        self.account.registration_timer = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let _ = view.update(cx, |this, cx| {
                this.account.registration_timer = None;
                this.account_request(Request::Poll, cx);
            });
        }));
    }

    fn account_request(&mut self, request: Request, cx: &mut Context<Self>) {
        if self.settings.is_none() || self.account.task.is_some() {
            return;
        }
        let status = &self.account.status;
        let signed = status.email.is_some();
        let operation = match request {
            Request::Read => call::account_status(),
            _ if !status.configured => return,
            Request::Poll if status.pending => call::account_status(),
            Request::Refresh if signed => call::refresh_account(),
            Request::Manage if signed => call::open_account(),
            Request::Logout if signed => call::logout_account(),
            Request::Cancel if status.pending => call::cancel_registration(),
            Request::Register if !signed && !status.pending => call::register_account(),
            Request::Send | Request::Login if !signed && !status.pending => {
                let Some(fields) = self.account.login.as_ref().and_then(|l| l.fields.as_ref())
                else {
                    return;
                };
                let email = fields.email.read(cx).value().trim().to_owned();
                if email.is_empty() {
                    self.account.error = Some(AccountError::InvalidEmail);
                    cx.notify();
                    return;
                }
                if request == Request::Send {
                    call::request_login_code(email)
                } else {
                    let code = fields.code.read(cx).value().to_string();
                    if code.len() != 6 {
                        self.account.error = Some(AccountError::InvalidCode);
                        cx.notify();
                        return;
                    }
                    call::login_account(email, code)
                }
            }
            _ => return,
        };
        self.account.registration_timer = None;
        self.account.reading = request == Request::Read;
        self.account.error = None;
        let result = self.client.tool(operation);
        self.account.task = Some(cx.spawn(async move |view, cx| {
            let result = result.await;
            let _ = view.update(cx, |this, cx| {
                this.account.task = None;
                this.account.reading = false;
                if let Ok(status) = result {
                    this.account_response(request, status, cx);
                } else {
                    this.account.read_failed = request == Request::Read;
                    // An offline background refresh must not hide the cached address.
                    if request != Request::Refresh {
                        this.account.error = Some(AccountError::Unavailable);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn account_response(
        &mut self,
        request: Request,
        mut status: PluginAccount,
        cx: &mut Context<Self>,
    ) {
        // Only a loopback demo can supply a simulated code. Do not keep it
        // in the account status or send it to a plugin.
        let demo_code = status.demo_code.take();
        let changed = self.account.status.email != status.email
            || self.account.status.authorized_plugins() != status.authorized_plugins();
        self.account.read_failed = false;
        self.account.error = status.auth_error.or_else(|| {
            status
                .registration_failed
                .then_some(AccountError::Unavailable)
        });
        self.apply_account_status(status, cx);
        if changed {
            self.account_changed(cx);
        }
        if self.settings.is_none() || !self.account.status.configured {
            return;
        }
        let signed = self.account.status.email.is_some();
        if signed || self.account.status.pending {
            if self.account.login.take().is_some() {
                self.account.return_focus = Some(0);
            }
        } else if request == Request::Send
            && self.account.error.is_none()
            && let Some(login) = &mut self.account.login
        {
            login.sent = true;
            login.local_demo = demo_code.is_some();
            login.focus_code = Some(demo_code.unwrap_or_default());
        }
        if request == Request::Read {
            let enter = std::mem::take(&mut self.account.enter_after_read);
            if signed {
                self.account_request(
                    if enter {
                        Request::Manage
                    } else {
                        Request::Refresh
                    },
                    cx,
                );
            } else if enter && !self.account.status.pending {
                self.show_login(cx);
            }
        }
    }

    fn show_login(&mut self, cx: &mut Context<Self>) {
        if !self.account.status.configured
            || self.account.task.is_some()
            || self.account.status.pending
            || self.account.status.email.is_some()
        {
            return;
        }
        self.account.error = None;
        self.account.login = Some(Login {
            focus: cx.focus_handle(),
            fields: None,
            sent: false,
            focus_code: None,
            local_demo: false,
        });
        cx.notify();
    }

    fn dismiss_login(&mut self, cx: &mut Context<Self>) {
        if self.account.task.is_none() && self.account.login.take().is_some() {
            self.account.error = None;
            self.account.return_focus = Some(0);
            cx.notify();
        }
    }

    pub(super) fn account_group(
        &self,
        focus: &[FocusHandle; 2],
        win: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.account;
        let status = &state.status;
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let tr = |key| text(self.client.locale.get(), key);
        let enabled = (status.configured || state.read_failed)
            && !self.busy
            && !state.has_overlay()
            && state.task.is_none();
        let action = |id: &'static str, key, index: usize, request| {
            store::action_button(id, tr(key), colors, enabled, scale)
                .track_focus(&focus[index])
                .on_click(cx.listener(move |t, _, _, cx| t.account_request(request, cx)))
        };
        let mut row = quietpro::scaled_settings_row(scale)
            .gap(px(quietpro::SUBHEADING_GAP * scale))
            .child(settings::row_label(tr("tools.accountCurrent"), scale).flex_none());
        if let Some(error) = state.error.filter(|_| !state.has_overlay()) {
            let message = tr(error_key(error));
            row = row.child(quietpro::with_text_tooltip(
                quietpro::caption(message.clone(), colors)
                    .text_size(px(12. * scale))
                    .id("account-error")
                    .test_support()
                    .text_color(colors.danger)
                    .role(Role::Alert)
                    .aria_label(message.clone())
                    .min_w_0()
                    .flex_1()
                    .truncate(),
                message,
                colors,
            ));
        } else if let Some(email) = &status.email {
            let email = masked_email(email);
            row = row.child(quietpro::with_text_tooltip(
                quietpro::caption(email.clone(), colors)
                    .text_size(px(12. * scale))
                    .id("account-status")
                    .test_support()
                    .role(Role::Status)
                    .min_w_0()
                    .flex_1()
                    .truncate(),
                email,
                colors,
            ));
        } else if status.pending {
            row = row.child(
                quietpro::caption(tr("tools.accountPending"), colors)
                    .text_size(px(12. * scale))
                    .id("account-pending")
                    .test_support()
                    .role(Role::Status)
                    .min_w_0()
                    .flex_1()
                    .truncate(),
            );
        } else {
            row = row.child(div().flex_1());
        }
        row = if state.read_failed {
            row.child(action("retry-account", "common.retry", 0, Request::Read))
        } else if status.pending {
            row.child(action(
                "cancel-registration",
                "common.cancel",
                0,
                Request::Cancel,
            ))
        } else if status.email.is_some() {
            row.child(action(
                "manage-account",
                "tools.accountManage",
                0,
                Request::Manage,
            ))
            .child(action(
                "logout-account",
                "tools.accountLogout",
                1,
                Request::Logout,
            ))
        } else {
            row.child(
                store::action_button(
                    "login-account",
                    tr("tools.accountLogin"),
                    colors,
                    enabled,
                    scale,
                )
                .track_focus(&focus[0])
                .on_click(cx.listener(|t, _, _, cx| t.show_login(cx))),
            )
            .child(action(
                "register-account",
                "tools.accountRegister",
                1,
                Request::Register,
            ))
        };
        settings::group(tr("tools.account"), colors, scale).child(
            quietpro::scaled_settings_rows_card(colors, scale)
                .id("plugin-account")
                .test_support()
                .child(row),
        )
    }

    pub(super) fn account_dialog(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<quietpro::ModalDialog> {
        let login = self.account.login.as_mut()?;
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let tr = |key: &str| text(locale, key);
        let title = tr("tools.accountLoginTitle");
        let ready = self.account.task.is_none();
        let error = self.account.error;
        let fields = login
            .fields
            .get_or_insert_with(|| LoginFields::new(locale, win, cx));
        if let Some(value) = login.focus_code.take() {
            fields.code.update(cx, |code, cx| {
                code.set_value(value, win, cx);
                code.focus(win, cx);
            });
        }
        let header = quietpro::scaled_settings_title(colors, Icon::UserRound, title.clone(), scale)
            .flex_none()
            .child(
                IconControl::new("close-account", tr("common.close"), Icon::X)
                    .scaled(scale)
                    .disabled(!ready)
                    .action(colors, cx.listener(|t, _, _, cx| t.dismiss_login(cx))),
            );
        let button = |id: &'static str, key, request| {
            let palette = if request == Request::Login {
                store::primary_colors(colors, ready)
            } else {
                colors
            };
            store::action_button(id, tr(key), palette, ready, scale)
                .on_click(cx.listener(move |t, _, _, cx| t.account_request(request, cx)))
        };
        let field = |key, input, action: Option<gpui_kit::base::Button>| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(quietpro::SUBHEADING_GAP * scale))
                .child(settings::row_label(tr(key), scale))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(quietpro::SUBHEADING_GAP * scale))
                        .child(input)
                        .children(action),
                )
        };
        let send = if login.sent {
            "tools.accountResend"
        } else {
            "tools.accountSend"
        };
        let mut body = div()
            .id("account-dialog-body")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(quietpro::SECTION_GROUP_GAP * scale))
            .child(field(
                "tools.accountEmail",
                TextInput::new("login-email", &fields.email, colors)
                    .scaled(scale)
                    .invalid(matches!(
                        error,
                        Some(AccountError::InvalidEmail | AccountError::NotRegistered)
                    ))
                    .disabled(!ready),
                None,
            ))
            .child(field(
                "tools.accountCode",
                TextInput::new("login-code", &fields.code, colors)
                    .scaled(scale)
                    .invalid(error == Some(AccountError::InvalidCode))
                    .disabled(!ready),
                Some(button("send-login-code", send, Request::Send)),
            ));
        if let Some(error) = error {
            body = body.child(
                quietpro::caption(tr(error_key(error)), colors)
                    .text_size(px(12. * scale))
                    .id("account-error")
                    .test_support()
                    .text_color(colors.danger)
                    .role(Role::Alert),
            );
        } else if !ready || login.sent {
            let message = if !ready {
                "common.loading"
            } else if login.local_demo {
                "tools.accountDemoCode"
            } else {
                "tools.accountSent"
            };
            body = body.child(
                quietpro::caption(tr(message), colors)
                    .text_size(px(12. * scale))
                    .id("login-status")
                    .test_support()
                    .role(Role::Status),
            );
        }
        let actions = quietpro::scaled_dialog_actions(scale)
            .child(button(
                "register-from-login",
                "tools.accountRegister",
                Request::Register,
            ))
            .child(div().flex_1())
            .child(
                store::action_button("cancel-login", tr("common.cancel"), colors, ready, scale)
                    .on_click(cx.listener(|t, _, _, cx| t.dismiss_login(cx))),
            )
            .child(button("submit-login", "tools.accountLogin", Request::Login));
        let surface = quietpro::scaled_dialog_surface(colors, win.viewport_size(), scale)
            .w(px(420. * scale))
            .id("account-dialog")
            .test_support()
            .child(header)
            .child(body)
            .child(actions)
            .on_key_down(cx.listener(|t, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    t.dismiss_login(cx);
                    cx.stop_propagation();
                }
            }));
        let view = cx.weak_entity();
        Some(
            quietpro::modal_dialog(
                title,
                login.focus.clone(),
                surface,
                move |_, cx| {
                    let _ = view.update(cx, |t, cx| t.dismiss_login(cx));
                },
                cx,
            )
            .layer(1, true)
            .close_on_escape(false),
        )
    }
}

impl LoginFields {
    fn new(locale: patina_i18n::Locale, win: &mut Window, cx: &mut Context<Tools>) -> Self {
        let mut field = |key, code: bool| {
            let name = text(locale, key);
            let input = cx.new(|cx| {
                let mut input = InputState::new(win, cx).masked(code).validate(move |s, _| {
                    if code {
                        s.len() <= 6 && s.bytes().all(|b| b.is_ascii_digit())
                    } else {
                        s.len() <= 254 && !s.chars().any(char::is_control)
                    }
                });
                input.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput)).with_label(Some(name.into())),
                );
                input
            });
            cx.subscribe_in(
                &input,
                win,
                move |t, _, event: &InputEvent, win, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        t.account_request(if code { Request::Login } else { Request::Send }, cx)
                    }
                    InputEvent::Change => {
                        t.account.error = None;
                        if !code && let Some(login) = &mut t.account.login {
                            login.sent = false;
                            if let Some(fields) = &login.fields {
                                fields
                                    .code
                                    .update(cx, |field, cx| field.set_value("", win, cx));
                            }
                        }
                        cx.notify();
                    }
                    _ => cx.notify(),
                },
            )
            .detach();
            input
        };
        let email = field("tools.accountEmail", false);
        let code = field("tools.accountCode", true);
        email.update(cx, |input, cx| input.focus(win, cx));
        Self { email, code }
    }
}

#[cfg(test)]
mod tests {
    use super::masked_email;
    #[cfg(feature = "test-support")]
    use gpui_kit::TestAppContext;

    #[cfg(feature = "test-support")]
    #[gpui_kit::test]
    fn existing_account_login_uses_native_inputs_and_retries_invalid_codes(
        cx: &mut TestAppContext,
    ) {
        use super::{AccountError, PluginAccount, Tools};
        use crate::{client::Client, features::tools::tests::next_tool_request};
        use gpui_kit::{AppContext, Focusable, WindowOptions, test::TestWindowExt};
        use patina_desktop_protocol::{Reply, tools::ToolRequest};

        cx.update(gpui_kit::init);
        let (client, requests) = Client::test_connection();
        let (window, page) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|cx| Tools::new(client.clone(), None, cx))
            })
            .unwrap()
        });
        let (list, ToolRequest::List) = next_tool_request(&requests) else {
            panic!("expected plugin list")
        };
        client.test_answer(list, Reply::Tools((vec![], false, None)));
        cx.run_until_parked();
        cx.update(|cx| page.update(cx, |page, cx| page.open_plugin_login(cx)));
        let (prefs, ToolRequest::Preferences) = next_tool_request(&requests) else {
            panic!("expected preferences")
        };
        let (status, ToolRequest::AccountStatus) = next_tool_request(&requests) else {
            panic!("expected cached account status")
        };
        let signed_out = PluginAccount {
            configured: true,
            ..Default::default()
        };
        client.test_answer(prefs, Reply::NoticePreferences(Default::default()));
        client.test_answer(status, Reply::PluginAccount(signed_out.clone()));
        cx.run_until_parked();
        assert!(
            requests.try_recv().is_err(),
            "login stays in the native app"
        );
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find("account-dialog");
            let fields = page
                .read(cx)
                .account
                .login
                .as_ref()
                .unwrap()
                .fields
                .as_ref()
                .unwrap();
            assert!(fields.email.focus_handle(cx).is_focused(win));
            win.input("demo@example.com", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("send-login-code", cx);
        })
        .unwrap();
        let (send, ToolRequest::RequestLoginCode { email }) = next_tool_request(&requests) else {
            panic!("expected a code request")
        };
        assert_eq!(email, "demo@example.com");
        client.test_answer(send, Reply::PluginAccount(signed_out.clone()));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find("login-status");
            let fields = page
                .read(cx)
                .account
                .login
                .as_ref()
                .unwrap()
                .fields
                .as_ref()
                .unwrap();
            assert!(fields.code.focus_handle(cx).is_focused(win));
            win.input("000123", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("submit-login", cx);
            win.press("escape", cx);
            win.render_frame(cx);
            win.find("account-dialog");
        })
        .unwrap();
        let (submit, ToolRequest::LoginAccount { email: mail, code }) =
            next_tool_request(&requests)
        else {
            panic!("expected login")
        };
        assert_eq!(mail, email);
        assert!(code == "000123");
        assert!(requests.try_recv().is_err());
        client.test_answer(
            submit,
            Reply::PluginAccount(PluginAccount {
                auth_error: Some(AccountError::InvalidCode),
                ..signed_out.clone()
            }),
        );
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.find("account-error");
            win.click("send-login-code", cx);
        })
        .unwrap();
        let (resend, ToolRequest::RequestLoginCode { .. }) = next_tool_request(&requests) else {
            panic!("expected another code request")
        };
        client.test_answer(
            resend,
            Reply::PluginAccount(PluginAccount {
                demo_code: Some("000234".into()),
                ..signed_out.clone()
            }),
        );
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(page.read(cx).account.status.demo_code.is_none());
            assert!(win.try_find("account-error").is_none());
            win.click("submit-login", cx);
        })
        .unwrap();
        let (retry, ToolRequest::LoginAccount { code, .. }) = next_tool_request(&requests) else {
            panic!("expected retry")
        };
        assert!(code == "000234");
        client.test_answer(
            retry,
            Reply::PluginAccount(PluginAccount {
                email: Some(email),
                ..signed_out
            }),
        );
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("account-dialog").is_none());
            win.find("manage-account");
            win.find("logout-account");
        })
        .unwrap();
    }

    #[test]
    fn masks_the_account_including_short_and_unicode_names() {
        assert_eq!(masked_email("linden@mail.test"), "lin***@mail.test");
        assert_eq!(masked_email("甲乙@mail.test"), "甲***@mail.test");
        assert_eq!(masked_email("a@mail.test"), "***@mail.test");
        assert_eq!(masked_email("invalid"), "***");
    }
}

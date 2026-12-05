use crate::{
    client::Client,
    features::page_controls::{label, logo},
};
use gpui_kit::{base::TestSupportExt, prelude::*, *};
use patina_activity_model::{format_text, text};
use patina_updater::{Phase, Request, Snapshot};
use quietpro::{ButtonSizeExt, ControlSize, Icon, text_button, text_button_with_icon};
use quietpro::{content_card, heading, page, page_title_row};
use std::{rc::Rc, sync::Arc};
const REPOSITORY: &str = "https://github.com/Ceceliaee/patina";
const GITHUB_STAR_LABEL: &str = "GitHub Star";
const RELEASES: &str = "https://github.com/Ceceliaee/patina/releases";
const FEEDBACK: &str = "https://github.com/Ceceliaee/patina/issues/new/choose";
const SUPPORT: &str = "https://ko-fi.com/ceceliaee";
mod dialogs;

pub(crate) type StatusRead = futures::future::LocalBoxFuture<
    'static,
    Result<Snapshot, patina_desktop_protocol::RequestError>,
>;

fn update_button(
    id: &'static str,
    caption: String,
    c: quietpro::Palette,
    enabled: bool,
) -> gpui_kit::base::Button {
    text_button(id, caption, c, enabled).font_weight(FontWeight::MEDIUM)
}

fn update_dialog_surface(c: quietpro::Palette, win: &Window) -> Div {
    quietpro::dialog_surface(c, win.viewport_size()).w(px(500.))
}

#[derive(Clone, Copy)]
enum DialogKind {
    Feedback,
    Support,
    Update,
}
pub(crate) struct About {
    client: Rc<Client>,
    titlebar: bool,
    dialog: Option<DialogKind>,
    focus: FocusHandle,
    content_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    image: Option<Arc<Image>>,
    status: Option<Snapshot>,
    update_task: Option<Task<()>>,
    saving_automatic: bool,
    confirm_install: bool,
    install_error: bool,
    opening: bool,
    link_error: Option<&'static str>,
    badge: Option<Arc<Image>>,
}
impl EventEmitter<crate::windows::main::Feedback> for About {}
pub(crate) enum TitlebarAction {
    Dismiss,
    Install,
}
impl EventEmitter<TitlebarAction> for About {}

impl About {
    pub(crate) fn new(
        client: Rc<Client>,
        status: Option<Snapshot>,
        read: Option<StatusRead>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            client,
            titlebar: false,
            dialog: None,
            focus: cx.focus_handle(),
            content_focus: cx.focus_handle(),
            return_focus: None,
            image: None,
            status,
            update_task: None,
            saving_automatic: false,
            confirm_install: false,
            install_error: false,
            opening: false,
            link_error: None,
            badge: None,
        };
        let read = read.unwrap_or_else(|| Box::pin(view.client.update(Request::Status)));
        view.watch_update(Request::Status, read, win, cx);
        view
    }
    pub(crate) fn open_update(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_none() && !self.confirm_install {
            self.show(DialogKind::Update, win, cx);
            if self.update_task.is_none() {
                let read = Box::pin(self.client.update(Request::Status));
                self.watch_update(Request::Status, read, win, cx);
            }
        }
    }
    pub(crate) fn from_titlebar(
        client: Rc<Client>,
        snapshot: Snapshot,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::new(client, Some(snapshot), None, win, cx);
        view.titlebar = true;
        view.show(DialogKind::Update, win, cx);
        view
    }
    pub(crate) fn background_status(
        &mut self,
        snapshot: &Snapshot,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.update_task.is_none() && !self.install_error {
            self.apply_update(Request::Status, Ok(snapshot.clone()), win, cx);
        }
    }
    pub(crate) fn ready_to_present(&self) -> bool {
        self.status.is_some()
    }
    pub(crate) fn status(&self) -> Option<&Snapshot> {
        self.status.as_ref()
    }
    pub(crate) fn settled_status(&self) -> Option<&Snapshot> {
        self.status.as_ref().filter(|snapshot| {
            !self.install_error
                && matches!(
                    snapshot.phase,
                    Phase::Idle | Phase::Current | Phase::Available | Phase::Ready
                )
        })
    }
    fn show(&mut self, kind: DialogKind, win: &mut Window, cx: &mut Context<Self>) {
        self.return_focus = win.focused(cx);
        win.focus(&self.content_focus, cx);
        self.dialog = Some(kind);
        self.link_error = None;
        if matches!(kind, DialogKind::Update) {
            cx.notify();
            return;
        }
        let dark = self.client.dark(win);
        let (format, bytes): (ImageFormat, &[u8]) = match (kind, dark) {
            (DialogKind::Feedback, true) => (
                ImageFormat::Jpeg,
                include_bytes!("../../../assets/about/qq-channel-dark.jpg"),
            ),
            (DialogKind::Feedback, false) => (
                ImageFormat::Jpeg,
                include_bytes!("../../../assets/about/qq-channel-light.jpg"),
            ),
            (DialogKind::Support, true) => (
                ImageFormat::Png,
                include_bytes!("../../../assets/about/wechat-reward-dark.png"),
            ),
            (DialogKind::Support, false) => (
                ImageFormat::Png,
                include_bytes!("../../../assets/about/wechat-reward-light.png"),
            ),
            (DialogKind::Update, _) => unreachable!(),
        };
        self.image = Some(Arc::new(Image::from_bytes(format, bytes.to_vec())));
        let (format, bytes): (ImageFormat, &[u8]) = match kind {
            DialogKind::Feedback => (
                ImageFormat::Svg,
                if dark {
                    include_bytes!("../../../assets/about/github-issues-button-white.svg")
                } else {
                    include_bytes!("../../../assets/about/github-issues-button-black.svg")
                },
            ),
            _ => (
                ImageFormat::Png,
                include_bytes!("../../../assets/about/kofi-button.png"),
            ),
        };
        self.badge = Some(Arc::new(Image::from_bytes(format, bytes.to_vec())));
        cx.notify();
    }
    fn dismiss(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.opening
            || self
                .status
                .as_ref()
                .is_some_and(|s| s.phase == Phase::Installing)
        {
            return;
        }
        self.dialog = None;
        self.image = None;
        self.badge = None;
        if let Some(f) = self.return_focus.take() {
            win.focus(&f, cx);
        }
        if self.titlebar {
            cx.emit(TitlebarAction::Dismiss);
        }
        cx.notify();
    }
    fn update_request(&mut self, request: Request, win: &mut Window, cx: &mut Context<Self>) {
        self.install_error = false;
        if !self.titlebar
            && matches!(request, Request::Check)
            && matches!(self.dialog, Some(DialogKind::Update))
        {
            self.dismiss(win, cx);
        }
        if let Some(status) = &mut self.status {
            match request {
                Request::Check => {
                    status.phase = Phase::Checking;
                    status.release = None;
                    status.received_bytes = 0;
                }
                Request::Download => {
                    status.phase = Phase::Downloading;
                    status.received_bytes = 0;
                }
                Request::Status => {}
            }
        }
        let read = Box::pin(self.client.update(request));
        self.watch_update(request, read, win, cx);
    }
    fn set_automatic(&mut self, enabled: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.saving_automatic {
            return;
        }
        self.saving_automatic = true;
        self.link_error = None;
        let write = self.client.set_automatic_updates(enabled);
        cx.spawn_in(win, async move |view, cx| {
            let result = write.await;
            let _ = view.update(cx, |about, cx| {
                about.saving_automatic = false;
                match result {
                    Ok(saved) => {
                        if let Some(status) = &mut about.status {
                            status.automatic = saved.automatic;
                        }
                    }
                    Err(_) => about.link_error = Some("settings.saveFailed"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn watch_update(
        &mut self,
        request: Request,
        mut read: StatusRead,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use futures::FutureExt;

        let mut pending = if let Some(result) = read.as_mut().now_or_never() {
            if !self.apply_update(request, result, win, cx) {
                self.update_task = None;
                return;
            }
            None
        } else {
            Some(read)
        };
        let client = self.client.clone();
        self.update_task = Some(cx.spawn_in(win, async move |view, cx| {
            loop {
                let result = match pending.take() {
                    Some(read) => read.await,
                    None => {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(300))
                            .await;
                        client.update(Request::Status).await
                    }
                };
                if !view
                    .update_in(cx, |t, win, cx| {
                        let busy = t.apply_update(request, result, win, cx);
                        if !busy {
                            t.update_task = None;
                        }
                        busy
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }));
        cx.notify();
    }
    fn apply_update(
        &mut self,
        request: Request,
        result: Result<Snapshot, patina_desktop_protocol::RequestError>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let busy = result
            .as_ref()
            .is_ok_and(|s| matches!(s.phase, Phase::Checking | Phase::Downloading));
        match result {
            Ok(snapshot) => self.status = Some(snapshot),
            Err(_) if matches!(request, Request::Status) && self.settled_status().is_some() => {
                return false;
            }
            Err(error) => {
                let status = self
                    .status
                    .get_or_insert_with(|| Snapshot::idle(env!("CARGO_PKG_VERSION")));
                status.phase = Phase::Failed;
                status.error = Some(error.to_string());
            }
        }
        if matches!(request, Request::Check)
            && self.dialog.is_none()
            && self
                .status
                .as_ref()
                .is_some_and(|s| matches!(s.phase, Phase::Available | Phase::Failed))
        {
            self.show(DialogKind::Update, win, cx);
        }
        if matches!(self.dialog, Some(DialogKind::Update))
            && self
                .status
                .as_ref()
                .is_some_and(|s| s.phase == Phase::Current)
        {
            self.dismiss(win, cx);
        }
        cx.notify();
        busy
    }
    fn manual_download_button(
        &self,
        id: &'static str,
        status: &Snapshot,
        c: quietpro::Palette,
        cx: &mut Context<Self>,
    ) -> gpui_kit::base::Button {
        let url = status.release.as_ref().map_or_else(
            || format!("{RELEASES}/latest"),
            |release| release.url.clone(),
        );
        update_button(
            id,
            text(self.client.locale.get(), "update.manualDownload"),
            c,
            !self.opening,
        )
        .on_click(cx.listener(move |s, _, w, cx| {
            s.external(url.clone(), "update.genericErrorDetail", false, w, cx)
        }))
    }
    fn ask_install(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.return_focus = win.focused(cx);
        win.focus(&self.content_focus, cx);
        self.confirm_install = true;
        cx.notify();
    }
    fn cancel_install(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.confirm_install = false;
        if let Some(focus) = self.return_focus.take() {
            win.focus(&focus, cx);
        }
        cx.notify();
    }
    fn request_install(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.titlebar {
            cx.emit(TitlebarAction::Install);
        } else {
            self.install(win, cx);
        }
    }
    pub(crate) fn install(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(status) = &mut self.status else {
            return;
        };
        if status.phase != Phase::Ready {
            return;
        }
        status.phase = Phase::Installing;
        status.error = None;
        self.install_error = false;
        if self.titlebar {
            win.focus(&self.content_focus, cx);
        } else {
            self.dialog = None;
            self.cancel_install(win, cx);
        }
        let client = self.client.clone();
        let section = client.navigation.get().section;
        self.update_task = Some(cx.spawn(async move |view, cx| {
            let result = async {
                client.save_resume_page(format!("{section:?}")).await?;
                client.install_update().await
            }
            .await;
            if let Err(error) = result {
                let _ = client.save_resume_page(String::new()).await;
                let _ = view.update(cx, |t, cx| {
                    if let Some(status) = &mut t.status {
                        status.phase = Phase::Ready;
                        status.error = Some(error.to_string());
                    }
                    t.install_error = true;
                    t.update_task = None;
                    cx.notify();
                });
            }
        }));
    }
}
impl Render for About {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.client.palette(win);
        if self.titlebar {
            return div().absolute().children(
                self.status
                    .as_ref()
                    .map(|snapshot| self.detail_dialog(DialogKind::Update, snapshot, win, cx)),
            );
        }
        let Some(snapshot) = &self.status else {
            return page(c);
        };
        let tr = |k| text(self.client.locale.get(), k);
        let link_button = |id: &'static str, caption: String, icon, highlight: Option<_>| {
            text_button_with_icon(id, caption, c, true, icon, highlight)
                .control_size(ControlSize::Large)
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
        };
        let secondary_label = |value, weight| {
            label(value)
                .text_size(px(14.))
                .font_weight(weight)
                .text_color(c.secondary)
        };
        let links = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .justify_center()
            .child(
                link_button(
                    "repository",
                    GITHUB_STAR_LABEL.into(),
                    svg()
                        .data(include_bytes!("../../../assets/about/github.svg"))
                        .text_color(c.secondary),
                    Some((
                        "GitHub ".len()..GITHUB_STAR_LABEL.len(),
                        HighlightStyle {
                            color: Some(rgb(0xeac54f).into()),
                            ..Default::default()
                        },
                    )),
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    s.external(
                        REPOSITORY.into(),
                        "toast.repositoryOpenFailed",
                        false,
                        w,
                        cx,
                    )
                })),
            )
            .child(
                link_button(
                    "releases",
                    tr("update.releaseNotes"),
                    quietpro::glyph(Icon::FileText, c.secondary),
                    None,
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    s.external(
                        RELEASES.into(),
                        "toast.releaseNotesOpenFailed",
                        false,
                        w,
                        cx,
                    )
                })),
            )
            .child(
                link_button(
                    "feedback",
                    tr("update.feedback"),
                    quietpro::glyph(Icon::MessageSquare, c.secondary),
                    None,
                )
                .on_click(cx.listener(|t, _, w, cx| t.show(DialogKind::Feedback, w, cx))),
            )
            .child(
                link_button(
                    "support",
                    tr("update.support"),
                    quietpro::glyph(Icon::Rose, c.danger),
                    None,
                )
                .on_click(cx.listener(|t, _, w, cx| t.show(DialogKind::Support, w, cx))),
            );
        let status = if self.install_error {
            tr("update.installFailed")
        } else {
            match snapshot.phase {
                Phase::Idle => tr("update.notChecked"),
                Phase::Checking => tr("update.checking"),
                Phase::Current => tr("update.upToDate"),
                Phase::Available => format_text(
                    self.client.locale.get(),
                    "update.foundVersion",
                    &[(
                        "version",
                        snapshot
                            .release
                            .as_ref()
                            .map(|r| r.version.clone())
                            .unwrap_or_default(),
                    )],
                ),
                Phase::Downloading => tr("update.downloading"),
                Phase::Ready => tr("update.dialogDownloaded"),
                Phase::Installing => tr("update.installing"),
                Phase::Failed => tr(if snapshot.release.is_some() {
                    "update.downloadFailed"
                } else {
                    "update.checkFailed"
                }),
            }
        };
        let busy = matches!(
            snapshot.phase,
            Phase::Checking | Phase::Downloading | Phase::Installing
        );
        let view = cx.weak_entity();
        // Each row is 64 screen pixels at 125% scale.
        let update_row = || div().flex().w_full().h(px(51.2)).flex_none().items_center();
        let automatic = update_row()
            .justify_between()
            .border_t_1()
            .border_color(c.border)
            .child(heading(tr("update.automatic")))
            .child(quietpro::switch_control(
                "automatic-updates",
                tr("update.automatic"),
                snapshot.automatic,
                !self.saving_automatic && snapshot.phase != Phase::Installing,
                c,
                move |enabled, _, win, cx| {
                    let _ = view.update(cx, |about, cx| about.set_automatic(enabled, win, cx));
                },
            ));
        let card = content_card(c.border, c.panel)
            .flex_1()
            .items_center()
            .gap(px(quietpro::SECTION_GROUP_GAP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(logo(px(48.), win, cx))
                    .child(
                        div()
                            .mt(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(heading("Patina".into()))
                            .child(secondary_label(
                                format!("v{}", env!("CARGO_PKG_VERSION")),
                                FontWeight::MEDIUM,
                            )),
                    )
                    .child(
                        secondary_label(tr("about.description"), quietpro::REGULAR_TEXT_WEIGHT)
                            .mt(px(4.)),
                    ),
            )
            .child(links)
            .child(
                content_card(c.border, c.canvas)
                    .id("about-update-card")
                    .role(Role::Group)
                    .aria_label(tr("update.appUpdate"))
                    .accessibility_id("about-update-card")
                    .w_full()
                    .flex_none()
                    .py_0()
                    .child(
                        update_row()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(heading(tr("update.status")).flex_none())
                                            .child(
                                                label(status).min_w_0().truncate().test_support(),
                                            ),
                                    )
                                    .when(
                                        snapshot.phase == Phase::Downloading
                                            && !matches!(self.dialog, Some(DialogKind::Update)),
                                        |d| d.child(self.progress(snapshot, c)),
                                    ),
                            )
                            .child(
                                update_button("check-updates", tr("update.checkUpdates"), c, !busy)
                                    .on_click(cx.listener(|t, _, w, cx| {
                                        t.update_request(Request::Check, w, cx);
                                    })),
                            )
                            .when(
                                !busy
                                    && snapshot.release.is_some()
                                    && snapshot.phase != Phase::Ready,
                                |s| {
                                    s.child(
                                        update_button(
                                            "download-update",
                                            tr("update.downloadNow"),
                                            c,
                                            true,
                                        )
                                        .on_click(
                                            cx.listener(|t, _, w, cx| {
                                                t.show(DialogKind::Update, w, cx)
                                            }),
                                        ),
                                    )
                                },
                            )
                            .when(snapshot.phase == Phase::Ready, |s| {
                                s.child(
                                    update_button(
                                        "install-update",
                                        tr("update.restartInstall"),
                                        c,
                                        true,
                                    )
                                    .on_click(cx.listener(
                                        |t, _, w, cx| {
                                            if t.install_error {
                                                t.show(DialogKind::Update, w, cx);
                                            } else {
                                                t.ask_install(w, cx);
                                            }
                                        },
                                    )),
                                )
                            })
                            .when(snapshot.phase == Phase::Failed || self.install_error, |s| {
                                s.child(self.manual_download_button("downloads", snapshot, c, cx))
                            }),
                    )
                    .child(automatic)
                    .test_support(),
            );
        let mut shell = page(c)
            .child(page_title_row(tr("about.title"), Icon::Info, c))
            .child(card)
            .when_some(
                self.link_error.filter(|_| self.dialog.is_none()),
                |s, key| s.child(label(tr(key)).text_color(c.danger)),
            );
        if self.confirm_install {
            let view = cx.weak_entity();
            let content = update_dialog_surface(c, win)
                .track_focus(&self.content_focus)
                .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                    if event.keystroke.key == "escape" {
                        s.cancel_install(w, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(heading(tr("update.dialogDownloaded")).flex_none())
                .child(
                    div()
                        .id("install-confirmation-body")
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(label(tr("update.dialogDownloadedDetail"))),
                )
                .child(
                    quietpro::dialog_actions()
                        .child(
                            update_button("cancel-install", tr("common.cancel"), c, true)
                                .on_click(cx.listener(|t, _, w, cx| t.cancel_install(w, cx))),
                        )
                        .child(
                            update_button("confirm-install", tr("update.restartInstall"), c, true)
                                .on_click(cx.listener(|t, _, w, cx| t.install(w, cx))),
                        ),
                );
            shell = shell.child(
                quietpro::modal_dialog(
                    tr("update.dialogDownloaded"),
                    self.focus.clone(),
                    content,
                    move |w, cx| {
                        let _ = view.update(cx, |t, cx| t.cancel_install(w, cx));
                    },
                    cx,
                )
                .close_on_escape(false),
            );
        }
        if let Some(kind) = self.dialog {
            shell = shell.child(self.detail_dialog(kind, snapshot, win, cx));
        }
        shell
    }
}

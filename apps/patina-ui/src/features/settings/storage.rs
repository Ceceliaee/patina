mod cleanup;
mod fields;
mod form;
mod restore;
mod schedule;
use super::*;
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use gpui_kit::base::{
    Button,
    input::{InputAccessibility, InputEvent, InputState},
};
use patina_activity_model::views::storage::{ExportPreferences, StorageInfo, StorageReply};
use patina_activity_model::{
    ALL_EXPORT_FIELDS, DEFAULT_EXPORT_FIELDS, ExportDataRequest, StorageRequest as Request,
};
use std::path::PathBuf;
mod export;
mod presentation;

struct ParentView {
    view: View,
    result: StorageReply,
    focus: FocusHandle,
}
struct Confirmation {
    request: Request,
    next: View,
    title: String,
    detail: String,
    focus: Option<FocusHandle>,
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Home,
    Export,
    Fields,
    Range,
    Import,
    PreviewCsv,
    Batches,
    Backup,
    Upload,
    Restore,
    PreviewBackup,
    Dav,
    Remote,
    Cleanup,
    Schedule(bool),
}
#[derive(Clone, Copy)]
enum Pick {
    Export,
    Csv,
    Convert,
    Backup,
    Restore,
    Move,
    ScheduleDirectory,
}

pub(super) struct StorageCard {
    client: Rc<Client>,
    view: View,
    dialog_focus: FocusHandle,
    dialog_content_focus: FocusHandle,
    cancel_confirmation: FocusHandle,
    header_action_focus: FocusHandle,
    dav_config_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    pub(super) busy: bool,
    paths: Option<StorageInfo>,
    result: StorageReply,
    dav: form::WebDavForm,
    schedule: form::ScheduleForm,
    export_dates: form::ExportDates,
    format: &'static str,
    format_focus: [FocusHandle; 4],
    columns: Vec<String>,
    field_draft: Option<(Vec<String>, Option<FocusHandle>)>,
    fields_trigger: FocusHandle,
    expanded_field_groups: [bool; 6],
    days: u16,
    retention: Entity<SliderState>,
    parents: Vec<ParentView>,
    confirmation: Option<Confirmation>,
    export_preferences: ExportPreferences,
    range_mode: String,
    range_from_calendar: bool,
    calendar_month: NaiveDate,
    calendar_start: Option<NaiveDate>,
    calendar_end: Option<NaiveDate>,
    calendar_active: NaiveDate,
    calendar_focus: FocusHandle,
    range_trigger: FocusHandle,
    range_bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
    range_group_bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
    calendar_mode: &'static str,
    schedule_poll: Option<Task<()>>,
}
impl StorageCard {
    pub(super) fn can_background_install(&self) -> bool {
        matches!(self.view, View::Home) && !self.busy && self.confirmation.is_none()
    }

    pub(super) fn new(client: Rc<Client>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let retention = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(5.)
                .step(1.)
                .default_value(4.)
        });
        cx.subscribe(&retention, |s: &mut Self, _, e: &SliderEvent, cx| {
            if let SliderEvent::Change(SliderValue::Single(value)) = e {
                s.days = cleanup::RETENTION_DAYS[(value.round() as usize).min(5)];
                cx.notify();
            }
        })
        .detach();
        let mut card = Self {
            retention,
            client,
            dav: form::WebDavForm {
                server: form::input(win, cx, false),
                username: form::input(win, cx, false),
                directory: form::input(win, cx, false),
                password: form::input(win, cx, true),
                upload_name: form::input(win, cx, false),
                revealed: false,
                saved_password_preview: false,
            },
            schedule: form::ScheduleForm {
                time: form::input(win, cx, false),
                weekday: form::input(win, cx, false),
                directory: form::input(win, cx, false),
                enabled: false,
                weekly: false,
                remote: false,
            },
            export_dates: form::ExportDates {
                start: form::input(win, cx, false),
                end: form::input(win, cx, false),
            },
            view: View::Home,
            dialog_focus: cx.focus_handle(),
            dialog_content_focus: cx.focus_handle(),
            cancel_confirmation: cx.focus_handle(),
            header_action_focus: cx.focus_handle(),
            dav_config_focus: cx.focus_handle(),
            return_focus: None,
            busy: false,
            paths: None,
            result: StorageReply::Done,
            format: "csv",
            format_focus: std::array::from_fn(|_| cx.focus_handle()),
            columns: DEFAULT_EXPORT_FIELDS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            field_draft: None,
            fields_trigger: cx.focus_handle(),
            expanded_field_groups: [false; 6],
            days: cleanup::RETENTION_DAYS[4],
            parents: Vec::new(),
            confirmation: None,
            export_preferences: ExportPreferences::default(),
            range_mode: "month".into(),
            range_from_calendar: false,
            calendar_month: Local::now().date_naive().with_day(1).unwrap(),
            calendar_start: None,
            calendar_end: None,
            calendar_active: Local::now().date_naive(),
            calendar_focus: cx.focus_handle(),
            range_trigger: cx.focus_handle(),
            range_bounds: Default::default(),
            range_group_bounds: Default::default(),
            calendar_mode: "custom",
            schedule_poll: None,
        };
        card.fetch(Request::Info, View::Home, win, cx);
        card
    }
    fn tr(&self, key: &str) -> String {
        text(self.client.locale.get(), key)
    }

    fn set(
        &self,
        field: &Entity<InputState>,
        key: &str,
        value: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        field.update(cx, |f, cx| {
            f.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some(self.tr(key).into())),
            );
            f.set_value(value.to_string(), win, cx);
        });
    }
    fn val(&self, field: &Entity<InputState>, cx: &App) -> String {
        field.read(cx).value().to_string()
    }
    fn set_view(&mut self, view: View, win: &mut Window, cx: &mut Context<Self>) {
        if self.view == View::Dav && view != View::Dav {
            self.hide_password(win, cx);
            self.set(&self.dav.password, "settings.webDavPassword", "", win, cx);
        }
        if self.view == View::Home && view != View::Home {
            self.return_focus = win.focused(cx);
        }
        if self.view != view && view != View::Home {
            win.focus(&self.dialog_content_focus, cx);
        } else if self.view != View::Home
            && view == View::Home
            && let Some(focus) = self.return_focus.take()
        {
            win.focus(&focus, cx);
        }
        if !matches!(view, View::Schedule(_)) {
            self.schedule_poll = None;
        }
        if view == View::Home {
            self.parents.clear();
        }
        self.view = view;
    }
    fn close(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(confirm) = self.confirmation.take() {
            if let Some(focus) = confirm.focus {
                win.focus(&focus, cx);
            }
            cx.notify();
            return;
        }
        if !self.busy {
            if self.view == View::Fields {
                self.finish_fields(false, win, cx);
            } else if let Some(parent) = self.parents.pop() {
                self.set_view(parent.view, win, cx);
                self.result = parent.result;
                win.focus(&parent.focus, cx);
                cx.notify();
            } else {
                self.open_view(View::Home, win, cx);
            }
        }
    }
    fn open_view(&mut self, view: View, win: &mut Window, cx: &mut Context<Self>) {
        if view != View::Home && self.view != View::Home && view != self.view {
            self.remember_parent(win);
        }
        self.set_view(view, win, cx);
        if view == View::Range {
            win.focus(&self.calendar_focus, cx);
        }
        match view {
            View::Home => self.fetch(Request::Info, view, win, cx),
            View::Batches => self.fetch(Request::Batches, view, win, cx),
            View::Dav => self.fetch(Request::DavInfo, view, win, cx),
            View::Upload => self.fetch(Request::DavInfo, view, win, cx),
            View::Remote => self.fetch(Request::DavList, view, win, cx),
            View::Schedule(backup) => {
                self.result = StorageReply::Done;
                self.schedule.enabled = false;
                self.fetch(Request::Schedule { backup }, view, win, cx)
            }
            View::Export => self.fetch(Request::ExportPreferences(None), view, win, cx),
            _ => (),
        }
        cx.notify();
    }
    fn hide_password(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.dav.saved_password_preview {
            self.set(&self.dav.password, "settings.webDavPassword", "", win, cx);
        }
        self.dav.password.update(cx, |f, cx| {
            f.set_masked(true, win, cx);
            f.set_scroll_offset(point(px(0.), px(0.)), cx);
            f.set_readonly(false, cx);
        });
        self.dav.saved_password_preview = false;
        self.dav.revealed = false;
    }
    fn toggle_password(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.dav.revealed {
            self.hide_password(win, cx);
            cx.notify();
            return;
        }
        if !self.val(&self.dav.password, cx).is_empty()
            || !matches!(&self.result, StorageReply::DavConfig(config) if config.has_secret)
        {
            self.dav.password.update(cx, |f, cx| {
                f.set_masked(false, win, cx);
                f.set_scroll_offset(point(px(0.), px(0.)), cx);
            });
            self.dav.revealed = true;
            cx.notify();
            return;
        }
        let Ok(hwnd) = crate::windows::placement::hwnd(win) else {
            return;
        };
        let read = self.client.reveal_dav_password(hwnd.0 as usize);
        self.busy = true;
        cx.notify();
        cx.spawn_in(win, async move |v, cx| {
            let result = read.await;
            let _ = v.update_in(cx, |s, w, c| {
                s.busy = false;
                match result {
                    Ok(Some(password)) if s.view == View::Dav => {
                        s.set(&s.dav.password, "settings.webDavPassword", &password, w, c);
                        s.dav.password.update(c, |f, c| {
                            f.set_readonly(true, c);
                            f.set_masked(false, w, c);
                            f.set_scroll_offset(point(px(0.), px(0.)), c);
                        });
                        s.dav.saved_password_preview = true;
                        s.dav.revealed = true;
                    }
                    Err(e) => c.emit(crate::windows::main::Feedback(e.to_string())),
                    _ => (),
                }
                c.notify();
            });
        })
        .detach();
    }
    fn fetch(&mut self, req: Request, next: View, win: &mut Window, cx: &mut Context<Self>) {
        self.fetch_request(req, next, false, win, cx);
    }
    fn fetch_request(
        &mut self,
        req: Request,
        next: View,
        feedback: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let info = matches!(req, Request::Info);
        let finished = matches!(
            req,
            Request::Export(_)
                | Request::ReplaceExport(_)
                | Request::Import { .. }
                | Request::DeleteBatch(_)
                | Request::Backup(_)
                | Request::Restore { .. }
                | Request::Cleanup(_)
                | Request::Move(_)
                | Request::DavSave { .. }
                | Request::DavClear
                | Request::DavTest { .. }
                | Request::DavUpload { .. }
                | Request::SaveBackupSchedule(_)
                | Request::SaveExportSchedule(_)
        );
        let converted = matches!(req, Request::Convert(_));
        let testing = matches!(req, Request::DavTest { .. });
        self.busy = true;
        cx.notify();
        let outcome = req.clone();
        let client = self.client.clone();
        let request = self.client.storage(req);
        cx.spawn_in(win, async move |v, cx| {
            let response = request.await;
            let batches = if response.is_ok() && matches!(outcome, Request::DeleteBatch(_)) {
                Some(client.storage(Request::Batches).await)
            } else {
                None
            };
            let _ = v.update_in(cx, |s, win, cx| {
                s.busy = false;
                if feedback {
                    cx.emit(crate::windows::main::Feedback(s.tr(if response.is_ok() {
                        "settings.storage.storageSnapshotRefreshed"
                    } else {
                        "settings.storage.storageSnapshotRefreshFailed"
                    })));
                }
                match response {
                    Err(e) => {
                        if !feedback {
                            cx.emit(crate::windows::main::Feedback(
                                s.failed(&outcome, &e.to_string()),
                            ));
                        }
                    }
                    Ok(data) => {
                        if let (Request::Export(request), StorageReply::ExportExists) =
                            (&outcome, &data)
                        {
                            s.confirm(
                                Request::ReplaceExport(request.clone()),
                                next,
                                "export.replaceFile",
                                request.output_path.clone(),
                                win,
                                cx,
                            );
                            return;
                        }
                        if testing {
                            cx.emit(crate::windows::main::Feedback(
                                s.tr("toast.webDavTestSuccess"),
                            ));
                            cx.notify();
                            return;
                        }
                        if converted {
                            cx.emit(crate::windows::main::Feedback(s.completed(&outcome, &data)));
                            s.result = data;
                            cx.notify();
                            return;
                        }
                        if s.view == View::Dav && next == View::Dav {
                            s.hide_password(win, cx);
                            s.set(&s.dav.password, "settings.webDavPassword", "", win, cx);
                        }
                        if matches!(
                            outcome,
                            Request::PreviewCsv(_)
                                | Request::PreviewRestore(_)
                                | Request::DavDownload(_)
                        ) {
                            s.remember_parent(win);
                        }
                        s.set_view(next, win, cx);
                        if let StorageReply::Info(paths) = &data {
                            s.paths = Some(paths.clone());
                        }
                        if next == View::Upload {
                            s.set(
                                &s.dav.upload_name,
                                "settings.webDavFileName",
                                &format!(
                                    "Patina-backup-{}.zip",
                                    Local::now().format("%Y%m%d-%H%M%S")
                                ),
                                win,
                                cx,
                            );
                        }
                        if next == View::Dav
                            && let StorageReply::DavConfig(account) = &data
                        {
                            let cfg = account.config.as_ref();
                            for (field, key, value) in [
                                (
                                    &s.dav.server,
                                    "settings.webDavServerUrl",
                                    cfg.map_or("", |cfg| cfg.url.as_str()),
                                ),
                                (
                                    &s.dav.username,
                                    "settings.webDavUsername",
                                    cfg.map_or("", |cfg| cfg.username.as_str()),
                                ),
                                (
                                    &s.dav.directory,
                                    "settings.webDavDirectory",
                                    cfg.map_or("/Patina", |cfg| cfg.remote_dir.as_str()),
                                ),
                            ] {
                                s.set(field, key, value, win, cx);
                            }
                        }
                        if let View::Schedule(backup) = next {
                            s.load_schedule(backup, &data, win, cx);
                        }
                        if next == View::Export
                            && let StorageReply::ExportPreferences(prefs) = &data
                        {
                            s.export_preferences = prefs.clone().unwrap_or_default();
                            s.range_from_calendar = false;
                            s.range_mode = s
                                .export_preferences
                                .mode
                                .clone()
                                .unwrap_or_else(|| "month".into());
                            s.format = export::format_name(
                                s.export_preferences.format.as_deref().unwrap_or("csv"),
                            );
                            s.columns = s.saved_columns(s.format);
                            s.set_period(Local::now().date_naive(), win, cx);
                        }
                        if finished {
                            let mut message = s.completed(&outcome, &data);
                            if let Some(Err(e)) = &batches {
                                message.push('\n');
                                message.push_str(&s.failed(&Request::Batches, &e.to_string()));
                            }
                            cx.emit(crate::windows::main::Feedback(message));
                        }
                        match batches {
                            Some(Ok(batches)) => s.result = batches,
                            Some(Err(_)) => {
                                if let (StorageReply::Batches(rows), Request::DeleteBatch(id)) =
                                    (&mut s.result, &outcome)
                                {
                                    rows.retain(|b| &b.id != id);
                                }
                            }
                            None => s.result = data,
                        }
                        if next == View::Home && !info {
                            s.fetch(Request::Info, View::Home, win, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn choose(&mut self, pick: Pick, win: &mut Window, cx: &mut Context<Self>) {
        let save = matches!(pick, Pick::Export | Pick::Backup);
        let dir = matches!(pick, Pick::Move | Pick::ScheduleDirectory);
        let range = if matches!(pick, Pick::Export) {
            let day = |i, end: bool| {
                let date = NaiveDate::parse_from_str(&self.val(i, cx), "%Y-%m-%d").ok()?;
                let d = if end { date.succ_opt()? } else { date };
                Some(
                    Local
                        .from_local_datetime(&d.and_hms_opt(0, 0, 0)?)
                        .earliest()?
                        .timestamp_millis(),
                )
            };
            match (
                day(&self.export_dates.start, false),
                day(&self.export_dates.end, true),
            ) {
                (Some(a), Some(b)) if a < b => Some((a, b)),
                _ => {
                    cx.emit(crate::windows::main::Feedback(
                        self.tr("export.timeRangeInvalid"),
                    ));
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let root = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_default();
        let save_picker = save.then(|| {
            let (kind, ext) = if matches!(pick, Pick::Backup) {
                ("backup", "zip")
            } else {
                ("export", export::extension(self.format))
            };
            let suggested = format!(
                "Patina-{kind}-{}.{ext}",
                Local::now().format("%Y%m%d-%H%M%S")
            );
            cx.prompt_for_new_path(&root, Some(&suggested))
        });
        let open_picker = (!save).then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: !dir,
                directories: dir,
                multiple: false,
                prompt: None,
            })
        });
        self.busy = true;
        cx.notify();
        cx.spawn_in(win, async move |v, cx| {
            let selection = if let Some(f) = save_picker {
                f.await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.map_err(|e| e.to_string()))
            } else {
                open_picker
                    .unwrap()
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.map_err(|e| e.to_string()))
                    .map(|paths| paths.and_then(|v| v.into_iter().next()))
            };
            let _ = v.update_in(cx, |s, win, cx| {
                s.busy = false;
                cx.notify();
                let path = match selection {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(error) => {
                        cx.emit(crate::windows::main::Feedback(error));
                        return;
                    }
                };
                // Keep the exact path shown in the native save dialog, including a custom suffix.
                let p = path.to_string_lossy().into_owned();
                match pick {
                    Pick::Move => s.prepare_move(Some(path), win, cx),
                    Pick::ScheduleDirectory => s.set(
                        &s.schedule.directory,
                        "settings.storage.dataDirectoryLabel",
                        &p,
                        win,
                        cx,
                    ),
                    Pick::Backup => s.fetch(Request::Backup(path), View::Home, win, cx),
                    Pick::Restore => {
                        s.fetch(Request::PreviewRestore(p), View::PreviewBackup, win, cx)
                    }
                    Pick::Csv => s.fetch(Request::PreviewCsv(p), View::PreviewCsv, win, cx),
                    Pick::Convert => s.fetch(Request::Convert(p), View::PreviewCsv, win, cx),
                    Pick::Export => {
                        let (a, b) = range.unwrap();
                        s.fetch(
                            Request::Export(ExportDataRequest {
                                format: s.format.into(),
                                output_path: p,
                                start_time: Some(a),
                                end_time: Some(b),
                                selected_fields: Some(s.columns.clone()),
                            }),
                            View::Home,
                            win,
                            cx,
                        )
                    }
                }
            });
        })
        .detach();
    }
    fn confirm(
        &mut self,
        req: Request,
        next: View,
        key: &str,
        detail: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirmation = Some(Confirmation {
            request: req,
            next,
            title: self.tr(key),
            detail,
            focus: win.focused(cx),
        });
        win.focus(&self.cancel_confirmation, cx);
        cx.notify();
    }
    fn btn(
        &self,
        key: &'static str,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Button {
        scaled_text_button(key, self.tr(key), c, !self.busy, scale)
            .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
    }
    fn input(
        &self,
        field: &Entity<InputState>,
        key: &'static str,
        c: quietpro::Palette,
        scale: f32,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(8. * scale))
            .min_w_0()
            .flex_none()
            .child(
                label(self.tr(key))
                    .text_size(px(14. * scale))
                    .when(matches!(self.view, View::Dav | View::Schedule(_)), |l| {
                        l.font_weight(FontWeight::BOLD)
                    }),
            )
            .child(
                div().flex().h(px(32. * scale)).child(
                    quietpro::TextInput::new(key, field, c)
                        .scaled(scale)
                        .disabled(
                            self.busy
                                || (matches!(self.view, View::Schedule(_))
                                    && !self.schedule.enabled),
                        ),
                ),
            )
    }
}

impl StorageCard {
    fn content(&self, view: View, win: &mut Window, cx: &mut Context<Self>) -> Div {
        use self::View::*;
        let c = self.client.palette(win);
        let layout = MainLayout::for_window(win);
        let scale = layout.scale;
        let scaled = |v: f32| px(v * scale);
        let row = || {
            div()
                .flex()
                .flex_wrap()
                .min_h(scaled(SETTINGS_ROW_HEIGHT))
                .items_center()
                .gap(scaled(8.))
        };
        let view_button =
            |key, next| self.btn(key, c, scale, cx, move |s, w, c| s.open_view(next, w, c));
        let picker = |key, pick| self.btn(key, c, scale, cx, move |s, w, c| s.choose(pick, w, c));
        let button = |key, f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            self.btn(key, c, scale, cx, f)
                .when(matches!(view, Dav | Cleanup), |b| {
                    b.control_size(ControlSize::Large.scaled(scale))
                })
        };
        let dav_configured = self.paths.as_ref().is_some_and(|info| info.dav.is_some());
        let choice = |key: &'static str,
                      enabled: bool,
                      f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            quietpro::scaled_choice_entry(key, self.tr(key), enabled && !self.busy, c, scale)
                .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
        };
        let mut head = if view == Home {
            scaled_settings_title(
                c,
                Icon::Database,
                self.tr("settings.dataSafetyTitle"),
                scale,
            )
        } else {
            div().flex().items_center().gap(scaled(12.)).child(
                heading(self.tr(view.title()))
                    .text_size(scaled(16.))
                    .id("dialog-title")
                    .flex_1(),
            )
        };
        let mut header_icons = Vec::new();
        if matches!(view, Export | Import | Backup) {
            let (key, next, icon) = match view {
                Export => (
                    "export.scheduledTitle",
                    Schedule(false),
                    Icon::CalendarClock,
                ),
                Import => ("settings.dataImport.batchesTitle", Batches, Icon::Trash),
                _ => (
                    "settings.storageScheduledBackup",
                    Schedule(true),
                    Icon::CalendarClock,
                ),
            };
            let control = IconControl::new("storage-header-action", self.tr(key), icon)
                .scaled(scale)
                .disabled(self.busy)
                .track_focus(&self.header_action_focus);
            let button = if view == Import {
                control.button(quietpro::Palette {
                    secondary: c.danger,
                    ..c
                })
            } else {
                control.with_tooltip().button(c)
            };
            header_icons.push(
                button
                    .on_click(cx.listener(move |s, _, w, cx| s.open_view(next, w, cx)))
                    .into_any_element(),
            );
        }
        if let Schedule(backup) = view {
            head = self.schedule_header(head, backup, c, scale, cx);
        }
        if view == Fields {
            header_icons.push(
                IconControl::new(
                    "restore-field-defaults",
                    self.tr("export.restoreFormatDefaults"),
                    Icon::RotateCcw,
                )
                .scaled(scale)
                .disabled(self.busy)
                .action(
                    c,
                    cx.listener(|s, _, _, cx| {
                        s.columns = export::defaults(s.format);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        let mut panel = (if view == Home {
            scaled_content_card(c.border, c.panel, scale)
        } else {
            quietpro::scaled_dialog_surface(c, win.viewport_size(), scale)
        })
        .flex_none()
        .gap(scaled(CARD_TITLE_GAP));
        let mut body = div().flex().flex_col().gap(scaled(12.)).min_w_0();
        let mut actions = Vec::<AnyElement>::new();
        match view {
            Home => {
                let wide = use_paired_rows(&layout);
                let subhead = |key| settings_group_title(self.tr(key), c, scale);
                let section = |title: Div, card: Div| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(scaled(SUBHEADING_GAP))
                        .child(title)
                        .child(card)
                };
                let pair = |left: Div, right: Div| {
                    if wide {
                        scaled_settings_row(scale)
                            .gap(scaled(12.))
                            .child(left.flex_1())
                            .child(vertical_divider(c).h(scaled(28.)))
                            .child(right.flex_1())
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .child(left)
                            .child(line_above(right, c, 0.))
                    }
                };
                let row_name = |name: String| {
                    scaled_settings_row_label(name, scale).font_weight(FontWeight::BOLD)
                };
                let row_action = |button: Button| {
                    button
                        .control_size(ControlSize::Medium.scaled(scale))
                        .text_size(scaled(12.))
                        .font_weight(FontWeight::MEDIUM)
                };
                let entry = |key, view| {
                    scaled_settings_row(scale)
                        .justify_between()
                        .gap(scaled(8.))
                        .child(row_name(self.tr(key)))
                        .child(row_action(view_button(key, view)))
                };
                let portable = scaled_settings_rows_card(c, scale).child(pair(
                    entry("settings.dataExportAction", Export),
                    entry("settings.dataImportAction", Import),
                ));
                let dav = row()
                    .child(row_name(self.tr("settings.webDavConfigTitle")).flex_1())
                    .child(
                        row_action(scaled_text_button(
                            "dav-test",
                            self.tr("settings.webDavTestConnection"),
                            c,
                            !self.busy && dav_configured,
                            scale,
                        ))
                        .on_click(cx.listener(|s, _, w, cx| {
                            let Some(config) = s.paths.as_ref().and_then(|info| info.dav.as_ref())
                            else {
                                return;
                            };
                            s.fetch(
                                Request::DavTest {
                                    url: config.url.clone(),
                                    username: config.username.clone(),
                                    directory: config.remote_dir.clone(),
                                    password: None,
                                },
                                Home,
                                w,
                                cx,
                            );
                        })),
                    )
                    .child(row_action(view_button("settings.webDavEdit", Dav)))
                    .child(
                        row_action(scaled_text_button(
                            "dav-delete",
                            self.tr("settings.webDavDeleteAction"),
                            c,
                            !self.busy && dav_configured,
                            scale,
                        ))
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.confirm(
                                Request::DavClear,
                                Home,
                                "settings.webDavDeleteTitle",
                                s.tr("settings.webDavDeleteDetail"),
                                w,
                                cx,
                            )
                        })),
                    );
                let backups = scaled_settings_rows_card(c, scale)
                    .child(pair(
                        entry("settings.backupExportAction", Backup),
                        entry("settings.backupRestoreAction", Restore),
                    ))
                    .child(line_above(dav, c, 0.));
                let dir_head = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(subhead("settings.storage.storageDirectoryTitle"))
                    .child(
                        IconControl::new(
                            "refresh-storage",
                            self.tr("settings.storage.storageSnapshotRefreshAction"),
                            Icon::RefreshCw,
                        )
                        .scaled(scale)
                        .with_tooltip()
                        .disabled(self.busy)
                        .action(
                            c,
                            cx.listener(|s, _, w, cx| {
                                s.fetch_request(Request::Info, Home, true, w, cx)
                            }),
                        ),
                    );
                let directory = |key, id: &'static str| {
                    let name = self.tr(key);
                    let path = self.paths.as_ref().and_then(|info| {
                        if id == "data" {
                            info.data.clone()
                        } else {
                            Some(info.install.clone())
                        }
                    });
                    let mut dir = scaled_settings_row(scale)
                        .min_w_0()
                        .gap(scaled(4.))
                        .child(row_name(name.clone()));
                    if let Some(bytes) = self.paths.as_ref().map(|info| {
                        if id == "data" {
                            info.bytes
                        } else {
                            info.install_bytes
                        }
                    }) {
                        dir = dir.child(
                            quietpro::caption(format!("{:.1} MiB", bytes as f64 / 1048576.), c)
                                .text_size(scaled(12.)),
                        );
                    }
                    dir = dir.child(div().flex_1());
                    let open = self.tr("settings.storage.openDirectoryAction");
                    let button = IconControl::new(id, format!("{open} ･ {name}"), Icon::FolderOpen)
                        .scaled(scale)
                        .with_tooltip_text(open)
                        .disabled(self.busy || path.is_none())
                        .action(c, move |_, _, cx| {
                            if let Some(path) = &path {
                                cx.open_with_system(path)
                            }
                        });
                    let mut actions = quietpro::icon_actions().child(button);
                    if id == "data" {
                        actions = actions.child(
                            IconControl::new(
                                "move-data",
                                self.tr("settings.storage.changePathAction"),
                                Icon::FolderPen,
                            )
                            .scaled(scale)
                            .with_tooltip()
                            .disabled(self.busy)
                            .action(c, cx.listener(|s, _, w, cx| s.choose(Pick::Move, w, cx))),
                        );
                        actions = actions.child(
                            IconControl::new(
                                "data-cleanup",
                                self.tr("settings.cleanupTitle"),
                                Icon::Trash,
                            )
                            .scaled(scale)
                            .disabled(self.busy)
                            .action(
                                quietpro::Palette {
                                    secondary: c.danger,
                                    text: c.danger,
                                    disabled_text: c.danger.opacity(0.5),
                                    ..c
                                },
                                cx.listener(|s, _, w, cx| s.open_view(Cleanup, w, cx)),
                            ),
                        );
                        if self.paths.as_ref().is_some_and(|info| {
                            info.data.as_ref() != Some(&info.default) || info.pending.is_some()
                        }) {
                            actions = actions.child(
                                IconControl::new(
                                    "restore-data-path",
                                    self.tr("settings.storage.restoreDefaultPathAction"),
                                    Icon::RotateCcw,
                                )
                                .scaled(scale)
                                .with_tooltip()
                                .disabled(self.busy)
                                .action(c, cx.listener(|s, _, w, cx| s.prepare_move(None, w, cx))),
                            );
                        }
                    }
                    dir.child(actions)
                };
                let directories = scaled_settings_rows_card(c, scale).child(pair(
                    directory("settings.storage.installDirectoryLabel", "install"),
                    directory("settings.storage.dataDirectoryLabel", "data"),
                ));
                body = body
                    .gap(scaled(SECTION_GROUP_GAP))
                    .child(section(
                        div().child(subhead("settings.dataExportTitle")),
                        portable,
                    ))
                    .child(section(
                        div().child(subhead("settings.backupRestoreTitle")),
                        backups,
                    ))
                    .child(section(dir_head, directories));
                if let Some(info) = &self.paths {
                    for (detail, key) in [
                        (
                            info.pending.as_ref().map(|p| p.display().to_string()),
                            "settings.storageMovePending",
                        ),
                        (
                            info.move_error.clone(),
                            "settings.storage.storageMigrationFailed",
                        ),
                    ] {
                        if let Some(detail) = detail {
                            body = body.child(
                                label(format!("{} ･ {detail}", self.tr(key)))
                                    .text_size(scaled(14.)),
                            );
                        }
                    }
                }
            }
            Export => {
                body = body.child(export::ExportForm(cx.weak_entity()));
                actions.push(picker("settings.dataExportAction", Pick::Export).into_any_element());
            }
            Range => unreachable!("range calendar is anchored in export"),
            Fields => {
                body = body.child(fields::FieldGroups(cx.weak_entity()));
                actions.push(
                    scaled_text_button(
                        "confirm-fields",
                        self.tr("common.confirm"),
                        c,
                        !self.busy && !self.columns.is_empty(),
                        scale,
                    )
                    .control_size(ControlSize::Large.scaled(scale))
                    .on_click(cx.listener(|s, _, w, cx| s.finish_fields(true, w, cx)))
                    .into_any_element(),
                );
            }
            Import => {
                body = body
                    .child(label(self.tr("settings.dataImport.csvHint")).text_color(c.secondary))
                    .child(choice("settings.dataImport.csvTitle", true, |s, w, cx| {
                        s.choose(Pick::Csv, w, cx)
                    }))
                    .child(choice(
                        "settings.dataImport.destructureTitle",
                        true,
                        |s, w, cx| s.choose(Pick::Convert, w, cx),
                    ));
            }
            PreviewCsv => {
                let StorageReply::Csv(p) = &self.result else {
                    return body;
                };
                body = body
                    .child(self.preview_details(p, c, scale))
                    .child(label(p.file_name.clone()));
                for (key, count) in [
                    (
                        "settings.dataImport.exactLabel",
                        p.valid_records - p.hour_buckets,
                    ),
                    ("settings.dataImport.hourLabel", p.hour_buckets),
                    ("settings.dataImport.duplicateLabel", p.duplicate_records),
                    ("settings.dataImport.errorLabel", p.error_records),
                ] {
                    body = body.child(label(format!("{} ･ {count}", self.tr(key))));
                }
                if p.valid_records > p.duplicate_records {
                    actions.push(
                        button("settings.dataImportAction", |s, w, c| {
                            let StorageReply::Csv(p) = &s.result else {
                                return;
                            };
                            s.fetch(
                                Request::Import {
                                    path: p.file_path.clone(),
                                    fingerprint: p.file_fingerprint.clone(),
                                },
                                Home,
                                w,
                                c,
                            )
                        })
                        .into_any_element(),
                    );
                }
            }
            Batches | Remote => {
                body = body.gap_0();
                let remote = view == Remote;
                let rows: Vec<_> = match &self.result {
                    StorageReply::DavList(entries) if remote => entries
                        .iter()
                        .map(|entry| {
                            (
                                entry.id.clone(),
                                entry.file_name.clone(),
                                self.remote_backup_summary(entry),
                            )
                        })
                        .collect(),
                    StorageReply::Batches(batches) if !remote => batches
                        .iter()
                        .enumerate()
                        .map(|(index, batch)| {
                            (
                                batch.id.clone(),
                                batch.source_name.clone(),
                                format!(
                                    "{} ･ {} ･ {}",
                                    self.formatted(
                                        "settings.dataImport.batchTitle",
                                        &[("number", (index + 1).to_string())]
                                    ),
                                    crate::features::page_controls::stamp(
                                        batch.imported_at,
                                        "%Y-%m-%d %H:%M"
                                    ),
                                    self.formatted(
                                        "settings.importRecordCount",
                                        &[("count", batch.total_records.to_string())]
                                    )
                                ),
                            )
                        })
                        .collect(),
                    _ => return body,
                };
                let empty = rows.is_empty();
                for (i, (id, name, summary)) in rows.into_iter().enumerate() {
                    let key = if remote {
                        "settings.backupRestoreAction"
                    } else {
                        "settings.webDavDeleteAction"
                    };
                    body = body.child(
                        row()
                            .when(i > 0, |r| line_above(r, c, 0.))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(scaled(4.))
                                    .child(
                                        label(name.clone())
                                            .id(SharedString::from(format!("label-{id}"))),
                                    )
                                    .child(
                                        label(summary)
                                            .text_size(scaled(12.))
                                            .text_color(c.secondary),
                                    ),
                            )
                            .child(
                                scaled_text_button(
                                    SharedString::from(id.clone()),
                                    self.tr(key),
                                    c,
                                    !self.busy,
                                    scale,
                                )
                                .on_click(cx.listener(
                                    move |s, _, w, c| {
                                        if remote {
                                            s.fetch(
                                                Request::DavDownload(id.clone()),
                                                PreviewBackup,
                                                w,
                                                c,
                                            )
                                        } else {
                                            s.confirm(
                                                Request::DeleteBatch(id.clone()),
                                                Batches,
                                                "settings.dataImport.batchesTitle",
                                                name.clone(),
                                                w,
                                                c,
                                            )
                                        }
                                    },
                                )),
                            ),
                    );
                }
                if empty {
                    body = body.child(label(self.tr(if view == Remote {
                        "settings.webDavRemoteBackupsEmpty"
                    } else {
                        "settings.dataImport.batchesEmpty"
                    })));
                }
            }
            Backup => {
                body = body
                    .child(choice(
                        "settings.backupTargetLocalTitle",
                        true,
                        |s, w, cx| s.choose(Pick::Backup, w, cx),
                    ))
                    .child(choice(
                        "settings.backupTargetRemoteTitle",
                        dav_configured,
                        |s, w, cx| s.open_view(Upload, w, cx),
                    ));
            }
            Upload => {
                if let StorageReply::DavConfig(snapshot) = &self.result
                    && snapshot.has_secret
                    && let Some(target) = &snapshot.config
                {
                    let url = &target.url;
                    let dir = &target.remote_dir;
                    let username = &target.username;
                    body = body
                        .child(label(format!(
                            "{username} ･ {}{}{}",
                            url.trim_end_matches('/'),
                            "/",
                            dir.trim_start_matches('/')
                        )))
                        .child(self.input(
                            &self.dav.upload_name,
                            "settings.webDavFileName",
                            c,
                            scale,
                        ));
                    actions.push(
                        button("settings.webDavUploadAction", |s, w, c| {
                            let StorageReply::DavConfig(snapshot) = &s.result else {
                                return;
                            };
                            let Some(cfg) = &snapshot.config else {
                                return;
                            };
                            s.fetch(
                                Request::DavUpload {
                                    file: s.val(&s.dav.upload_name, c),
                                    url: cfg.url.clone(),
                                    username: cfg.username.clone(),
                                    directory: cfg.remote_dir.clone(),
                                },
                                Home,
                                w,
                                c,
                            )
                        })
                        .into_any_element(),
                    );
                } else {
                    body = body.child(
                        view_button("settings.webDavConfigTitle", Dav)
                            .track_focus(&self.dav_config_focus),
                    );
                }
            }
            Restore => {
                body = body
                    .child(choice(
                        "settings.restoreSourceLocalTitle",
                        true,
                        |s, w, cx| s.choose(Pick::Restore, w, cx),
                    ))
                    .child(choice(
                        "settings.restoreSourceRemoteTitle",
                        dav_configured,
                        |s, w, cx| s.open_view(Remote, w, cx),
                    ));
            }
            PreviewBackup => {
                body = self.restore_preview(body, &mut actions, c, scale, cx);
            }
            Dav => {
                body = body
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap(scaled(8.))
                            .child(
                                label(self.tr("settings.webDavServerUrl"))
                                    .text_size(scaled(14.))
                                    .font_weight(FontWeight::BOLD),
                            )
                            .child(
                                div().flex().h(scaled(32.)).child(
                                    quietpro::TextInput::new("dav-server", &self.dav.server, c)
                                        .scaled(scale)
                                        .disabled(self.busy)
                                        .suffix(
                                            label(self.val(&self.dav.directory, cx))
                                                .id("dav-directory-suffix")
                                                .accessibility_id("dav-directory-suffix")
                                                .flex_none()
                                                .max_w(scaled(160.))
                                                .truncate()
                                                .border_l_1()
                                                .border_color(c.border)
                                                .px(scaled(8.))
                                                .text_size(scaled(12.))
                                                .text_color(c.secondary),
                                        ),
                                ),
                            ),
                    )
                    .child(self.input(&self.dav.username, "settings.webDavUsername", c, scale));
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(scaled(8.))
                        .child(
                            label(self.tr("settings.webDavPassword"))
                                .text_size(scaled(14.))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(
                            div().flex().h(scaled(32.)).child(
                                quietpro::TextInput::new("dav-password", &self.dav.password, c)
                                    .scaled(scale)
                                    .disabled(self.busy)
                                    .suffix(
                                        IconControl::new(
                                            "reveal-password",
                                            self.tr(if self.dav.revealed {
                                                "common.hidePassword"
                                            } else {
                                                "common.showPassword"
                                            }),
                                            if self.dav.revealed {
                                                Icon::EyeOff
                                            } else {
                                                Icon::Eye
                                            },
                                        )
                                        .scaled(scale)
                                        .with_tooltip()
                                        .disabled(self.busy)
                                        .action(
                                            c,
                                            cx.listener(|s, _, w, cx| s.toggle_password(w, cx)),
                                        ),
                                    ),
                            ),
                        ),
                );
                actions.push(
                    button("settings.webDavTestConnection", |s, w, c| {
                        let password = s.val(&s.dav.password, c);
                        s.fetch(
                            Request::DavTest {
                                url: s.val(&s.dav.server, c),
                                username: s.val(&s.dav.username, c),
                                directory: s.val(&s.dav.directory, c),
                                password: (!s.dav.saved_password_preview && !password.is_empty())
                                    .then_some(password),
                            },
                            Dav,
                            w,
                            c,
                        )
                    })
                    .into_any_element(),
                );
                actions.push(
                    button("common.save", |s, w, c| {
                        let password = s.val(&s.dav.password, c);
                        s.fetch(
                            Request::DavSave {
                                url: s.val(&s.dav.server, c),
                                username: s.val(&s.dav.username, c),
                                directory: s.val(&s.dav.directory, c),
                                password: (!s.dav.saved_password_preview && !password.is_empty())
                                    .then_some(password),
                            },
                            Dav,
                            w,
                            c,
                        )
                    })
                    .into_any_element(),
                );
            }
            Cleanup => {
                body = self.cleanup_form(body, &mut actions, c, scale, cx);
            }
            Schedule(backup) => {
                body = self.schedule_form(body, backup, &mut actions, c, scale, cx);
            }
        }
        if view != Home && actions.is_empty() {
            header_icons.push(
                IconControl::new("close-storage", self.tr("common.close"), Icon::X)
                    .scaled(scale)
                    .disabled(self.busy)
                    .action(c, cx.listener(|s, _, w, cx| s.close(w, cx)))
                    .into_any_element(),
            );
        }
        if !header_icons.is_empty() {
            head = head.child(quietpro::icon_actions().children(header_icons));
        }
        panel = panel.child(head.flex_none());
        panel = if view == Home {
            panel.child(body)
        } else {
            panel.child(
                div()
                    .id("storage-dialog-body")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body.flex_none()),
            )
        };
        if !actions.is_empty() {
            panel = panel.child(
                quietpro::scaled_dialog_actions(scale)
                    .id("storage-dialog-actions")
                    .child(button("common.cancel", |s, w, cx| s.close(w, cx)).when(
                        matches!(view, Fields | PreviewBackup | Schedule(_)),
                        |button| button.control_size(ControlSize::Large.scaled(scale)),
                    ))
                    .children(actions),
            );
        }
        panel
    }
}

impl View {
    fn title(self) -> &'static str {
        match self {
            Self::Home => "settings.dataSafetyTitle",
            Self::Range => "data.rangePickerTitle",
            Self::Export => "export.title",
            Self::Fields => "export.configFieldsTitle",
            Self::Import => "settings.dataImport.dialogTitle",
            Self::PreviewCsv => "settings.dataImport.previewTitle",
            Self::Batches => "settings.dataImport.batchesTitle",
            Self::Backup => "settings.backupTargetTitle",
            Self::Upload => "settings.webDavUploadTitle",
            Self::Restore => "settings.restoreSourceTitle",
            Self::PreviewBackup => "settings.backupRestoreAction",
            Self::Dav => "settings.webDavConfigTitle",
            Self::Remote => "settings.webDavRemoteBackupsTitle",
            Self::Cleanup => "settings.cleanupTitle",
            Self::Schedule(false) => "export.scheduledTitle",
            Self::Schedule(true) => "settings.storageScheduledBackup",
        }
    }
}

impl Render for StorageCard {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let home = self.content(View::Home, win, cx).id("storage-card");
        if self.confirmation.is_some() {
            return home.child(self.confirmation_dialog(win, cx));
        }
        if self.view == View::Home {
            return home;
        }
        let dialog_view = if self.view == View::Range {
            View::Export
        } else {
            self.view
        };
        let title = self.tr(dialog_view.title());
        let scale = MainLayout::for_window(win).scale;
        let form_width = dialog_max_width(
            win,
            match dialog_view {
                View::Export | View::Fields => 680.,
                View::Batches => match &self.result {
                    StorageReply::Batches(rows) if !rows.is_empty() => 480.,
                    _ => 280.,
                },
                _ => 600.,
            },
            scale,
        );
        let content = self
            .content(dialog_view, win, cx)
            .id("storage-dialog")
            .role(Role::Group)
            .accessibility_id("storage-dialog-surface")
            .track_focus(&self.dialog_content_focus)
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" {
                    s.close(w, cx);
                    cx.stop_propagation();
                }
            }))
            .max_w(form_width)
            .when(
                matches!(
                    dialog_view,
                    View::Export
                        | View::Fields
                        | View::Dav
                        | View::Schedule(_)
                        | View::Batches
                        | View::Remote
                ),
                |d| d.w(form_width),
            );
        let content = if self.view == View::Range {
            content.child(self.calendar(self.client.palette(win), win, cx))
        } else {
            content
        };
        let view = cx.weak_entity();
        home.child(
            quietpro::modal_dialog(
                title,
                self.dialog_focus.clone(),
                content,
                move |w, cx| {
                    let _ = view.update(cx, |s, cx| s.close(w, cx));
                },
                cx,
            )
            .close_on_escape(false)
            .close_on_backdrop_press(!self.busy),
        )
    }
}

impl gpui_kit::EventEmitter<crate::windows::main::Feedback> for StorageCard {}

#[cfg(all(test, feature = "test-support"))]
mod feedback_tests;

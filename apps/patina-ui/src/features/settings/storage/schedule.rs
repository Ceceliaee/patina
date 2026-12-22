use super::presentation::{bytes, stamp};
use super::*;
use patina_activity_model::{backup_schedule as backup, export_schedule as scheduled_export};

// A disabled form cannot edit the target. Keep the saved plan even when
// the directory is unavailable or the parent export has different columns.
fn disable_request(reply: &StorageReply) -> Option<Request> {
    match reply {
        StorageReply::BackupSchedule(snapshot) if snapshot.config.enabled => {
            let cfg = &snapshot.config;
            let target = match &cfg.target {
                backup::ScheduledBackupTarget::Local { target_dir } => {
                    backup::ScheduledBackupTargetInput::Local {
                        target_dir: target_dir.clone(),
                    }
                }
                backup::ScheduledBackupTarget::WebDav { .. } => {
                    backup::ScheduledBackupTargetInput::WebDav
                }
            };
            Some(Request::SaveBackupSchedule(
                backup::ScheduledBackupConfigInput {
                    enabled: false,
                    cadence: cfg.cadence,
                    weekday: cfg.weekday,
                    local_time_minutes: cfg.local_time_minutes,
                    target,
                },
            ))
        }
        StorageReply::ExportSchedule(snapshot) if snapshot.config.enabled => {
            let cfg = &snapshot.config;
            Some(Request::SaveExportSchedule(
                scheduled_export::ScheduledExportConfigInput {
                    enabled: false,
                    cadence: cfg.cadence,
                    weekday: cfg.weekday,
                    local_time_minutes: cfg.local_time_minutes,
                    target_dir: cfg.target_dir.clone(),
                    format: cfg.format,
                    selected_fields: cfg.selected_fields.clone(),
                },
            ))
        }
        _ => None,
    }
}

impl StorageCard {
    pub(super) fn load_schedule(
        &mut self,
        backup: bool,
        data: &StorageReply,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(cfg) = form::schedule(data) {
            self.schedule.enabled = cfg.enabled;
            self.schedule.weekly = cfg.weekly;
            self.schedule.remote = cfg.remote;
            let mins = cfg.minutes;
            self.set(
                &self.schedule.time,
                "settings.storageTime",
                &format!("{:02}:{:02}", mins / 60, mins % 60),
                win,
                cx,
            );
            self.set(
                &self.schedule.weekday,
                "settings.storageWeekday",
                &cfg.weekday.unwrap_or(1).to_string(),
                win,
                cx,
            );
            self.set(
                &self.schedule.directory,
                "settings.storage.dataDirectoryLabel",
                cfg.directory,
                win,
                cx,
            );
            self.poll_schedule(backup, cx);
        }
    }
    fn schedule_save(&mut self, b: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.schedule.enabled {
            if let Some(request) = disable_request(&self.result) {
                self.fetch(request, View::Schedule(b), w, cx);
            }
            return;
        }
        let time = chrono::NaiveTime::parse_from_str(&self.val(&self.schedule.time, cx), "%H:%M");
        use chrono::Timelike;
        let Ok(time) = time else {
            cx.emit(crate::windows::main::Feedback(
                self.tr("settings.storageTime"),
            ));
            cx.notify();
            return;
        };
        let weekday = self.val(&self.schedule.weekday, cx).parse::<u8>().ok();

        let local_time_minutes = (time.hour() * 60 + time.minute()) as u16;
        let weekday = if self.schedule.weekly { weekday } else { None };
        let request = if b {
            Request::SaveBackupSchedule(backup::ScheduledBackupConfigInput {
                enabled: self.schedule.enabled,
                weekday,
                local_time_minutes,
                cadence: if self.schedule.weekly {
                    backup::ScheduledBackupCadence::Weekly
                } else {
                    backup::ScheduledBackupCadence::Daily
                },
                target: if self.schedule.remote {
                    backup::ScheduledBackupTargetInput::WebDav
                } else {
                    backup::ScheduledBackupTargetInput::Local {
                        target_dir: self.val(&self.schedule.directory, cx),
                    }
                },
            })
        } else {
            let Ok(format) = scheduled_export::ScheduledExportFormat::parse(self.format) else {
                cx.emit(crate::windows::main::Feedback(
                    self.tr("settings.saveFailed"),
                ));
                cx.notify();
                return;
            };
            Request::SaveExportSchedule(scheduled_export::ScheduledExportConfigInput {
                enabled: self.schedule.enabled,
                weekday,
                local_time_minutes,
                cadence: if self.schedule.weekly {
                    scheduled_export::ScheduledExportCadence::Weekly
                } else {
                    scheduled_export::ScheduledExportCadence::Daily
                },
                target_dir: self.val(&self.schedule.directory, cx),
                format,
                selected_fields: self.columns.clone(),
            })
        };
        self.fetch(request, View::Schedule(b), w, cx)
    }
    fn poll_schedule(&mut self, backup: bool, cx: &mut Context<Self>) {
        let client = self.client.clone();
        self.schedule_poll = Some(cx.spawn(async move |view, cx| {
            let mut reported_error = false;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                if !view
                    .read_with(cx, |s, _| s.view == View::Schedule(backup))
                    .unwrap_or(false)
                {
                    break;
                }
                let result = client.storage(Request::Schedule { backup }).await;
                if view
                    .update(cx, |s, cx| {
                        if s.view != View::Schedule(backup) {
                            return;
                        }
                        match result {
                            Ok(value) => {
                                reported_error = false;
                                s.result = value;
                            }
                            Err(_) if !reported_error => {
                                reported_error = true;
                                cx.emit(crate::windows::main::Feedback(
                                    s.tr("settings.loadFailed"),
                                ));
                            }
                            Err(_) => (),
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
    fn schedule_status(&self, backup: bool, c: quietpro::Palette, scale: f32) -> Option<Div> {
        let mut lines = Vec::new();
        let p = form::schedule(&self.result)?;
        for (key, value) in [
            ("settings.scheduledBackupLabels.nextExecution", p.next),
            ("settings.scheduledBackupLabels.recentSuccess", p.success),
            ("settings.scheduledBackupLabels.recentFailure", p.failure),
        ] {
            if let Some(value) = value {
                lines.push(label(format!("{} ･ {}", self.tr(key), stamp(value))));
            }
        }
        if let Some(size) = p.size {
            lines.push(label(bytes(size)));
        }
        if let Some(code) = p.error {
            lines.push(label(self.task_error(code, backup)).text_color(c.danger));
        }
        if p.cleanup.is_some_and(|w| !w.is_empty()) {
            lines.push(
                label(self.tr("settings.scheduledBackupCleanupWarning")).text_color(c.secondary),
            );
        }
        if let Some(status) = p.active {
            lines.push(label(if status == "running" {
                self.tr(if backup {
                    "settings.backupExporting"
                } else {
                    "export.exporting"
                })
            } else {
                format!(
                    "{} ･ {}",
                    self.tr("settings.retry"),
                    p.retry.map(stamp).unwrap_or_default()
                )
            }));
            if let Some(code) = p.active_error {
                lines.push(label(self.task_error(code, backup)));
            }
        }
        (!lines.is_empty()).then(|| div().flex().flex_col().gap(px(8. * scale)).children(lines))
    }
    fn schedule_time(&self, c: quietpro::Palette, scale: f32, cx: &Context<Self>) -> Div {
        let value = self.val(&self.schedule.time, cx);
        let parts: Vec<u8> = value.split(':').filter_map(|v| v.parse().ok()).collect();
        let mut row = div().flex().gap(px(4. * scale));
        for part in 0..2 {
            let selected = parts.get(part).copied().unwrap_or(0);
            let weak = cx.weak_entity();
            row = row.child(
                quietpro::Dropdown::new(
                    if part == 0 {
                        "schedule-hour"
                    } else {
                        "schedule-minute"
                    },
                    self.tr(if part == 0 {
                        "time.hours"
                    } else {
                        "time.minutes"
                    }),
                    (0u8..if part == 0 { 24 } else { 60 }).map(|v| (v, format!("{v:02}"))),
                    selected,
                    c,
                    move |value, w, cx| {
                        let _ = weak.update(cx, |s, cx| {
                            let old = s.val(&s.schedule.time, cx);
                            let mut parts: Vec<u8> =
                                old.split(':').filter_map(|v| v.parse().ok()).collect();
                            parts.resize(2, 0);
                            parts[part] = value;
                            s.set(
                                &s.schedule.time,
                                "settings.storageTime",
                                &format!("{:02}:{:02}", parts[0], parts[1]),
                                w,
                                cx,
                            );
                            cx.notify();
                        });
                    },
                )
                .trigger_size(ControlSize::Large.scaled(scale))
                .value_typography(px(12. * scale), FontWeight::MEDIUM)
                .disabled(self.busy || !self.schedule.enabled),
            );
            if part == 0 {
                row = row.child(label(":".into()));
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8. * scale))
            .child(label(self.tr("settings.storageTime")).font_weight(FontWeight::BOLD))
            .child(row)
    }

    pub(super) fn schedule_header(
        &self,
        mut head: Div,
        backup: bool,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
    ) -> Div {
        let key = if backup {
            "settings.storageScheduledBackup"
        } else {
            "export.scheduledTitle"
        };
        let weak = cx.weak_entity();
        head = head.child(quietpro::scaled_switch_control(
            "schedule-enabled",
            self.tr(key),
            self.schedule.enabled,
            !self.busy && form::schedule(&self.result).is_some(),
            c,
            scale,
            move |enabled, _, _, cx| {
                let _ = weak.update(cx, |s, cx| {
                    s.schedule.enabled = enabled;
                    cx.notify();
                });
            },
        ));
        head
    }
    pub(super) fn schedule_form(
        &self,
        mut body: Div,
        backup: bool,
        actions: &mut Vec<AnyElement>,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
    ) -> Div {
        let v = cx.weak_entity();
        let cadence = div()
            .flex()
            .flex_col()
            .gap(px(8. * scale))
            .child(
                label(self.tr("settings.storageFrequency"))
                    .text_size(px(14. * scale))
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                quietpro::Dropdown::new(
                    "schedule-cadence",
                    self.tr("settings.storageFrequency"),
                    [
                        (false, self.tr("data.heatmapDaily")),
                        (true, self.tr("data.heatmapWeekly")),
                    ],
                    self.schedule.weekly,
                    c,
                    move |weekly, _, cx| {
                        let _ = v.update(cx, |s, cx| {
                            s.schedule.weekly = weekly;
                            cx.notify();
                        });
                    },
                )
                .trigger_size(ControlSize::Large.scaled(scale))
                .value_typography(px(12. * scale), FontWeight::MEDIUM)
                .disabled(self.busy || !self.schedule.enabled),
            );
        let mut controls = div()
            .grid()
            .grid_cols(if self.schedule.weekly { 3 } else { 2 })
            .gap(px(12. * scale))
            .child(cadence);
        if self.schedule.weekly {
            let weak = cx.weak_entity();
            let days = patina_i18n::localized_data(self.client.locale.get(), "date.weekdaysShort")
                .unwrap();
            controls = controls.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8. * scale))
                    .child(
                        label(self.tr("export.fields.weekday.label")).font_weight(FontWeight::BOLD),
                    )
                    .child(
                        quietpro::Dropdown::new(
                            "schedule-weekday",
                            self.tr("export.fields.weekday.label"),
                            (1u8..=7)
                                .map(|i| (i, days[(i - 1) as usize].as_str().unwrap().to_owned())),
                            self.val(&self.schedule.weekday, cx)
                                .parse::<u8>()
                                .unwrap_or(1),
                            c,
                            move |day, w, cx| {
                                let _ = weak.update(cx, |s, cx| {
                                    s.set(
                                        &s.schedule.weekday,
                                        "settings.storageWeekday",
                                        &day.to_string(),
                                        w,
                                        cx,
                                    )
                                });
                            },
                        )
                        .trigger_size(ControlSize::Large.scaled(scale))
                        .value_typography(px(12. * scale), FontWeight::MEDIUM)
                        .disabled(self.busy || !self.schedule.enabled),
                    ),
            );
        }
        body = body.child(controls.child(self.schedule_time(c, scale, cx)));
        if backup {
            let v = cx.weak_entity();
            body = body.child(quietpro::scaled_slide_switch(
                "schedule-remote",
                self.tr("settings.backupTargetRemoteTitle"),
                self.schedule.remote,
                !self.busy && self.schedule.enabled,
                c,
                scale,
                move |remote, _, _, cx| {
                    let _ = v.update(cx, |s, cx| {
                        s.schedule.remote = remote;
                        cx.notify();
                    });
                },
            ));
        }
        if !backup || !self.schedule.remote {
            body = body.child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(12. * scale))
                    .child(
                        self.input(
                            &self.schedule.directory,
                            "settings.storage.dataDirectoryLabel",
                            c,
                            scale,
                        )
                        .flex_1(),
                    )
                    .child(
                        self.btn(
                            "settings.storage.changePathAction",
                            c,
                            scale,
                            cx,
                            |s, w, cx| s.choose(Pick::ScheduleDirectory, w, cx),
                        )
                        .control_size(ControlSize::Large.scaled(scale))
                        .disabled(self.busy || !self.schedule.enabled),
                    ),
            );
        }
        body = body.children(self.schedule_status(backup, c, scale));
        let can_save = !self.busy
            && form::schedule(&self.result)
                .is_some_and(|saved| saved.enabled || self.schedule.enabled);
        actions.push(
            scaled_text_button("common.save", self.tr("common.save"), c, can_save, scale)
                .control_size(ControlSize::Large.scaled(scale))
                .on_click(cx.listener(move |s, _, w, cx| s.schedule_save(backup, w, cx)))
                .into_any_element(),
        );
        body
    }
}

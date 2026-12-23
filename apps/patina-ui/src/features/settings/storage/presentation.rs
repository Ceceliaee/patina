use super::*;
use patina_i18n::format_text;

pub(super) fn stamp(value: i64) -> String {
    crate::features::page_controls::stamp(value, "%Y-%m-%d %H:%M")
}
pub(super) fn bytes(value: u64) -> String {
    if value < 1024 {
        format!("{value} B")
    } else if value < 1048576 {
        format!("{:.1} KiB", value as f64 / 1024.)
    } else {
        format!("{:.1} MiB", value as f64 / 1048576.)
    }
}
impl StorageCard {
    pub(super) fn prepare_move(
        &mut self,
        path: Option<std::path::PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        let future = self.client.storage(Request::PreviewMove(path.clone()));
        cx.spawn_in(w, async move |view, cx| {
            let result = future.await;
            let _ = view.update_in(cx, |s, w, cx| {
                s.busy = false;
                match result {
                    Ok(StorageReply::Move(value)) => s.confirm(
                        Request::Move(path),
                        View::Home,
                        "settings.storage.storageDataMigrationConfirmTitle",
                        s.formatted(
                            "settings.storage.storageDataMigrationConfirmDetail",
                            &[
                                (
                                    "currentDataRoot",
                                    value
                                        .from
                                        .map(|p| p.display().to_string())
                                        .unwrap_or_default(),
                                ),
                                ("targetDataRoot", value.to.display().to_string()),
                            ],
                        ),
                        w,
                        cx,
                    ),
                    _ => cx.emit(crate::windows::main::Feedback(
                        s.tr("settings.storage.storageMigrationFailed"),
                    )),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn formatted(&self, key: &str, args: &[(&str, String)]) -> String {
        format_text(self.client.locale.get(), key, args)
    }
    pub(super) fn remember_parent(&mut self, win: &Window) {
        self.parents.push(ParentView {
            view: self.view,
            result: self.result.clone(),
            focus: [
                &self.header_action_focus,
                &self.dav_config_focus,
                &self.range_trigger,
            ]
            .into_iter()
            .find(|trigger| trigger.is_focused(win))
            .unwrap_or(&self.dialog_content_focus)
            .clone(),
        });
    }
    pub(super) fn confirmation_dialog(
        &self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> quietpro::ModalDialog {
        let c = self.client.palette(win);
        let confirm = self.confirmation.as_ref().unwrap();
        let title = confirm.title.clone();
        let key = if matches!(confirm.request, Request::Move(_)) {
            "settings.storage.restartAndApplyAction"
        } else if matches!(confirm.request, Request::Cleanup(_)) {
            "settings.cleanupNow"
        } else {
            "dialog.confirmDanger"
        };
        let scale = MainLayout::for_window(win).scale;
        let content = quietpro::scaled_dialog_surface(c, win.viewport_size(), scale)
            .w(px(if confirm.detail.is_empty() {
                280.
            } else {
                600.
            }) * scale)
            .track_focus(&self.dialog_content_focus)
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" {
                    s.close(w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(heading(title.clone()).text_size(px(16. * scale)))
            .when(!confirm.detail.is_empty(), |dialog| {
                dialog.child(
                    div()
                        .id("storage-confirm-detail")
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(label(confirm.detail.clone())),
                )
            })
            .child(
                quietpro::scaled_dialog_actions(scale)
                    .child(
                        scaled_text_button(
                            "cancel-storage-confirm",
                            self.tr("common.cancel"),
                            c,
                            true,
                            scale,
                        )
                        .track_focus(&self.cancel_confirmation)
                        .on_click(cx.listener(|s, _, w, cx| s.close(w, cx))),
                    )
                    .child(
                        scaled_text_button(
                            "accept-storage-confirm",
                            self.tr(key),
                            if matches!(
                                confirm.request,
                                Request::Cleanup(_) | Request::ReplaceExport(_)
                            ) {
                                quietpro::Palette {
                                    secondary: c.danger,
                                    text: c.danger,
                                    ..c
                                }
                            } else {
                                c
                            },
                            true,
                            scale,
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            if let Some(confirm) = s.confirmation.take() {
                                s.fetch(confirm.request, confirm.next, w, cx);
                            }
                        })),
                    ),
            );
        let weak = cx.weak_entity();
        quietpro::modal_dialog(
            title,
            self.dialog_focus.clone(),
            content,
            move |w, cx| {
                let _ = weak.update(cx, |s, cx| s.close(w, cx));
            },
            cx,
        )
        .close_on_escape(false)
    }
    pub(super) fn preview_details(
        &self,
        p: &patina_activity_model::views::imports::ImportPreviewDto,
        c: quietpro::Palette,
        scale: f32,
    ) -> Div {
        let available = p.valid_records.saturating_sub(p.duplicate_records);
        let candidates = &p.category_candidates;
        let categorized = candidates
            .iter()
            .filter(|v| v.categories.len() == 1)
            .count();
        let conflicts = candidates.iter().filter(|v| v.categories.len() > 1).count();
        let mut body = div().flex().flex_col().gap(px(8. * scale));
        for (key, count) in [
            ("settings.dataImport.availableLabel", available),
            ("settings.dataImport.categorizedAppsLabel", categorized),
            ("settings.dataImport.conflictedAppsLabel", conflicts),
        ] {
            body = body.child(label(format!("{} ･ {count}", self.tr(key))));
        }
        if conflicts > 0 {
            body = body.child(
                label(self.tr("settings.dataImport.categoryConflictNote")).text_color(c.secondary),
            );
        }
        for error in &p.errors {
            body = body.child(
                label(self.formatted(
                    "settings.dataImport.lineError",
                    &[
                        ("line", error.line.to_string()),
                        ("message", error.message.clone()),
                    ],
                ))
                .text_color(c.danger),
            );
        }
        body
    }
    pub(super) fn backup_counts(&self, counts: [usize; 3], imports: [usize; 3]) -> String {
        let [sessions, settings, icons] = counts;
        let [batches, exact, buckets] = imports;
        let records = self.formatted(
            "backup.itemCounts",
            &[
                ("sessionCount", sessions.to_string()),
                ("settingCount", settings.to_string()),
                ("iconCacheCount", icons.to_string()),
            ],
        );
        let imported = self.formatted(
            "backup.importItemCounts",
            &[
                ("batchCount", batches.to_string()),
                ("exactCount", exact.to_string()),
                ("bucketCount", buckets.to_string()),
            ],
        );
        format!("{records}\n{imported}")
    }
    pub(super) fn remote_backup_summary(
        &self,
        p: &patina_activity_model::views::dav::RemoteBackupEntry,
    ) -> String {
        let counts = self.backup_counts(
            [p.session_count, p.setting_count, p.icon_cache_count],
            [
                p.import_batch_count,
                p.import_exact_session_count,
                p.import_time_bucket_count,
            ],
        );
        format!(
            "{} ･ {}\n{counts}",
            stamp(p.created_at_ms as i64),
            bytes(p.size_bytes)
        )
    }
    pub(super) fn task_error(&self, code: &str, backup: bool) -> String {
        if let Some(message) = self.snapshot_size_error(code) {
            return message;
        }
        let key = match code {
            "missing_config" => "toast.webDavMissingConfig",
            "authentication_failed" => "toast.webDavTestFailed",
            "target_conflict" => "export.scheduledErrors.targetConflict",
            "target_missing" => "export.scheduledErrors.targetMissing",
            "permission_denied" => "export.scheduledErrors.permissionDenied",
            "disk_full" => "export.scheduledErrors.diskFull",
            "database_unavailable" => "export.scheduledErrors.databaseUnavailable",
            "format_validation_failed" => "export.scheduledErrors.validation",
            "publish_failed" => "export.scheduledErrors.publishFailed",
            "interrupted" => "export.scheduledErrors.interrupted",
            _ if backup => "toast.backupExportFailed",
            _ => "export.scheduledErrors.generic",
        };
        self.tr(key)
    }
    pub(super) fn completed(&self, request: &Request, result: &StorageReply) -> String {
        match (request, result) {
            (Request::Export(r) | Request::ReplaceExport(r), StorageReply::ExportCount(count)) => {
                self.formatted(
                    "native.export.completed",
                    &[
                        ("count", count.to_string()),
                        ("path", r.output_path.clone()),
                    ],
                )
            }
            (
                Request::Export(r) | Request::ReplaceExport(r),
                StorageReply::ExportPartial(counts),
            ) => {
                let success = self.formatted(
                    "native.export.completed",
                    &[
                        ("count", counts.written.to_string()),
                        ("path", r.output_path.clone()),
                    ],
                );
                let skipped = self.formatted(
                    "native.export.excluded",
                    &[("count", counts.excluded.to_string())],
                );
                format!("{success}\n{skipped}")
            }
            (Request::Import { .. }, StorageReply::Imported(report)) => self.formatted(
                "settings.dataImport.importSuccess",
                &[("count", report.imported_records.to_string())],
            ),
            (Request::DeleteBatch(_), StorageReply::Deleted(report)) => self.formatted(
                "settings.dataImport.deleteSuccess",
                &[(
                    "count",
                    (report.deleted_exact_sessions
                        + report.deleted_hour_buckets
                        + report.deleted_activity_records)
                        .to_string(),
                )],
            ),
            (Request::Backup(path), _) => self.formatted(
                "toast.backupExportSuccess",
                &[("path", path.display().to_string())],
            ),
            (Request::Convert(_), StorageReply::Converted(report)) => self.formatted(
                "settings.dataImport.destructureSuccess",
                &[
                    ("count", report.records_written.to_string()),
                    ("path", report.output_path.clone()),
                ],
            ),
            (Request::Restore { .. }, _) => self.tr("toast.backupRestoreSuccess"),
            (Request::Move(_), _) => self.tr("settings.storageMovePending"),
            (Request::Cleanup(_), _) => self.tr("toast.cleanupSuccess"),
            (Request::DavSave { .. }, _) => self.tr("toast.webDavConfigSaved"),
            (Request::DavClear, _) => self.tr("toast.webDavConfigDeleted"),
            (Request::DavTest { .. }, _) => self.tr("toast.webDavTestSuccess"),
            (Request::DavUpload { file, .. }, StorageReply::DavUpload(report))
                if !report.index_updated =>
            {
                self.formatted(
                    "toast.webDavUploadIndexWarning",
                    &[("fileName", file.clone())],
                )
            }
            (Request::DavUpload { file, .. }, _) => {
                self.formatted("toast.webDavUploadSuccess", &[("fileName", file.clone())])
            }
            _ => self.tr("common.saved"),
        }
    }
    pub(super) fn failed(&self, request: &Request, error: &str) -> String {
        let import_action = match request {
            Request::PreviewCsv(_) => Some("settings.dataImport.previewTitle"),
            Request::Import { .. } => Some("settings.dataImport.csvTitle"),
            Request::Convert(_) => Some("settings.dataImport.destructureTitle"),
            Request::Batches | Request::DeleteBatch(_) => Some("settings.dataImport.batchesTitle"),
            _ => None,
        };
        if let Some(action) = import_action {
            if error.starts_with("invalid Patina CSV columns")
                || error.starts_with("missing Patina export column")
                || error == "duplicate Patina export columns"
            {
                return self.tr("settings.dataImport.csvColumns");
            }
            if error == "Patina CSV must be UTF-8 encoded" {
                return self.tr("settings.dataImport.csvEncoding");
            }
            if error == "canonical CSV changed after preview; preview it again" {
                return self.tr("settings.dataImport.csvChanged");
            }
            return format!(
                "{}{}{}",
                self.tr(action),
                self.tr("settings.dataImport.detailSeparator"),
                error
            );
        }
        if let Some(message) = self.snapshot_size_error(error) {
            return message;
        }
        let key = match error {
            "remote_name_conflict" => "settings.webDavNameConflict",
            "webdav_invalid_file_name" => "settings.webDavInvalidFileName",
            "webdav_config_changed" => "settings.webDavTargetChanged",
            _ => match request {
                Request::Export(_) | Request::ReplaceExport(_) => "export.exportFailed",
                Request::Backup(_) => "toast.backupExportFailed",
                Request::SaveBackupSchedule(_) | Request::SaveExportSchedule(_) => {
                    "settings.saveFailed"
                }
                Request::Restore { .. } => "toast.backupRestoreFailed",
                Request::PreviewRestore(_) => "toast.backupPreviewFailed",
                Request::Cleanup(_) => "toast.cleanupFailed",
                Request::Move(_) => "settings.storage.storageMigrationFailed",
                Request::DavSave { .. } => "toast.webDavConfigSaveFailed",
                Request::DavClear => "toast.webDavConfigDeleteFailed",
                Request::DavTest { .. } => "toast.webDavTestFailed",
                Request::DavList => "toast.webDavListFailed",
                Request::DavDownload(_) => "toast.webDavDownloadFailed",
                Request::DavUpload { .. } => "toast.webDavUploadFailed",
                _ => "settings.loadFailed",
            },
        };
        self.tr(key)
    }

    fn snapshot_size_error(&self, error: &str) -> Option<String> {
        let actual = patina_activity_model::backup::oversized_snapshot_bytes(error)?;
        Some(patina_i18n::messages::backup_snapshot_size_limit(
            self.client.locale.get(),
            &actual.to_string(),
            &patina_activity_model::backup::MAX_DATABASE_BYTES.to_string(),
        ))
    }
}

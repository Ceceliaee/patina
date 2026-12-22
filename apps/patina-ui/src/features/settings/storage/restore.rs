use super::*;
use presentation::stamp;
impl StorageCard {
    pub(super) fn restore_preview(
        &self,
        mut body: Div,
        actions: &mut Vec<AnyElement>,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
    ) -> Div {
        let StorageReply::Restore(restore) = &self.result else {
            return body;
        };
        let preview = &restore.preview;
        body = body.child(label(self.backup_summary(preview)));
        if preview.restore_supported {
            for (key, replace) in [
                ("settings.restoreStrategyOptions.merge", false),
                ("settings.restoreStrategyOptions.replace", true),
            ] {
                let strategy = self.btn(key, c, scale, cx, move |s, w, c| {
                    let StorageReply::Restore(restore) = &s.result else {
                        return;
                    };
                    s.confirm(
                        Request::Restore {
                            hash: restore.preview.hash.clone(),
                            replace,
                        },
                        View::Home,
                        key,
                        format!(
                            "{}\n{}\n{}",
                            restore.file_path.display(),
                            s.backup_summary(&restore.preview),
                            s.tr(if replace {
                                "settings.restoreStrategyOptionHints.replace"
                            } else {
                                "settings.restoreStrategyOptionHints.merge"
                            })
                        ),
                        w,
                        c,
                    )
                });
                actions.push(
                    strategy
                        .control_size(ControlSize::Large.scaled(scale))
                        .into_any_element(),
                );
            }
        } else {
            body = body.child(label(preview.restore_message.clone()));
        }
        body
    }
    fn backup_summary(&self, p: &patina_activity_model::backup::BackupPreview) -> String {
        let counts = self.backup_counts(
            [p.session_count, p.setting_count, p.icon_cache_count],
            [
                p.import_batch_count,
                p.import_exact_session_count,
                p.import_time_bucket_count,
            ],
        );
        let safety = if p.restore_message_key.is_empty() {
            p.restore_message.clone()
        } else {
            self.tr(&p.restore_message_key)
        };
        format!(
            "{}\n{}\n{}\n{}\n{counts}",
            self.tr("backup.formatLabel"),
            self.formatted("backup.appVersion", &[("version", p.app_version.clone())]),
            self.formatted(
                "backup.exportedAt",
                &[("value", stamp(p.exported_at_ms as i64))]
            ),
            self.formatted("backup.restoreSafety", &[("message", safety)])
        )
    }
}

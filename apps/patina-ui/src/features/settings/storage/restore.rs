use super::*;
use patina_i18n::messages;
use presentation::stamp;

fn restore_status(locale: Locale, key: &str, args: &[String], fallback: &str) -> String {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let mut message = messages::backup_restore_message(locale, Some(key), &args, fallback);
    if message.trim().is_empty() || message == key {
        message = messages::toast_backup_preview_failed(locale);
    }
    messages::backup_restore_safety(locale, &message)
}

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
                    if !restore.preview.restore_supported {
                        return;
                    }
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
        let safety = restore_status(
            self.client.locale.get(),
            &p.restore_message_key,
            &p.restore_message_args,
            &p.restore_message,
        );
        format!(
            "{}\n{}\n{}\n{}\n{counts}",
            self.tr("backup.formatLabel"),
            self.formatted("backup.appVersion", &[("version", p.app_version.clone())]),
            self.formatted(
                "backup.exportedAt",
                &[("value", stamp(p.exported_at_ms as i64))]
            ),
            safety
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Locale, messages, restore_status};

    #[test]
    fn restore_status_formats_known_and_future_states_once_in_every_language() {
        for &locale in Locale::ALL {
            let mut previous = String::new();
            for key in ["backup.restore.supported", "backup.restore.schemaTooNew"] {
                let status = restore_status(locale, key, &[], "fallback");
                let prefix = messages::backup_restore_safety(locale, "");
                assert!(status.starts_with(&prefix) && status.len() > prefix.len());
                assert_eq!(status.matches(prefix.as_str()).count(), 1);
                assert!(!status.contains("backup.restore.") && !status.contains("fallback"));
                assert_ne!(status, previous);
                previous = status;
            }
            assert_eq!(
                restore_status(locale, "backup.restore.future", &[], "future status"),
                messages::backup_restore_safety(locale, "future status")
            );
            assert_eq!(
                restore_status(locale, "", &[], ""),
                messages::backup_restore_safety(
                    locale,
                    &messages::toast_backup_preview_failed(locale)
                )
            );
        }
    }
}

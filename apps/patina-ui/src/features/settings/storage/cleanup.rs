use super::*;

pub(super) const RETENTION_DAYS: [u16; 6] = [7, 15, 30, 60, 90, 180];
impl StorageCard {
    pub(super) fn cleanup_form(
        &self,
        mut body: Div,
        actions: &mut Vec<AnyElement>,
        c: quietpro::Palette,
        scale: f32,
        cx: &Context<Self>,
    ) -> Div {
        let choices = RETENTION_DAYS;
        let index = choices
            .iter()
            .position(|day| *day == self.days)
            .unwrap_or(4) as i32;
        let mut retention = scaled_settings_row(scale).gap(px(8. * scale)).child(
            scaled_settings_row_label(self.tr("settings.cleanupRangeLabel"), scale)
                .font_weight(FontWeight::BOLD)
                .flex_1(),
        );
        for delta in [-1, 1] {
            if delta == 1 {
                retention = retention
                    .child(quietpro::scaled_value_slider(
                        &self.retention,
                        self.tr("settings.cleanupRangeLabel"),
                        !self.busy,
                        c,
                        scale,
                        cx,
                    ))
                    .child(
                        label(patina_i18n::messages::settings_storage_cleanup_before(
                            self.client.locale.get(),
                            f64::from(self.days),
                        ))
                        .min_w(px(48. * scale))
                        .whitespace_nowrap()
                        .text_right(),
                    );
            }
            retention = retention.child(
                IconControl::new(
                    ("retention-step", (delta + 1) as usize),
                    self.tr(if delta < 0 {
                        "settings.decreaseCleanupRange"
                    } else {
                        "settings.increaseCleanupRange"
                    }),
                    if delta < 0 { Icon::Minus } else { Icon::Plus },
                )
                .scaled(scale)
                .disabled(self.busy || !(0..=5).contains(&(index + delta)))
                .action(
                    c,
                    cx.listener(move |s, _, w, cx| {
                        let next = (index + delta).clamp(0, 5);
                        s.days = choices[next as usize];
                        s.retention
                            .update(cx, |slider, cx| slider.set_value(next as f32, w, cx));
                        cx.notify();
                    }),
                ),
            );
        }
        body = body
            .child(label(self.tr("settings.cleanupHint")).text_color(c.secondary))
            .child(retention);
        actions.push(
            self.btn("settings.cleanupNow", c, scale, cx, |s, w, c| {
                s.confirm(
                    Request::Cleanup(s.days),
                    View::Home,
                    "settings.cleanupTitle",
                    format!(
                        "{} ･ {}\n{}",
                        s.tr("settings.cleanupRangeLabel"),
                        patina_i18n::messages::settings_storage_cleanup_before(
                            s.client.locale.get(),
                            f64::from(s.days)
                        ),
                        s.tr("settings.cleanupHint")
                    ),
                    w,
                    c,
                )
            })
            .control_size(ControlSize::Large.scaled(scale))
            .into_any_element(),
        );
        body
    }
}

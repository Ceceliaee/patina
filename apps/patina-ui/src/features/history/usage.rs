use super::{History, HistoryDay, Locale, Palette};
use gpui_kit::{Div, FontWeight, Role, base::TestSupportExt, div, prelude::*, px};
use patina_i18n::messages;

pub(super) struct DailyUsage {
    pub(super) count: Option<i64>,
    duration_ms: i64,
}

impl History {
    pub(super) fn app_usage(&self) -> Option<&DailyUsage> {
        let (key, _) = self.target.as_ref().filter(|_| !self.web)?;
        let day = self.data.as_ref()?;
        Some(day.app_usage.get_or_init(|| DailyUsage::for_app(day, key)))
    }
}

impl DailyUsage {
    fn for_app(day: &HistoryDay, key: &str) -> Self {
        let mut count = 0;
        let mut exact_ms = 0;
        let mut last_end = None;
        // History delivers foreground spans in time order, keyed by the app owner.
        for record in day.records.iter().filter(|r| r.key == key) {
            let start = record.start.max(day.start);
            let end = record.end.min(day.end);
            if start >= end {
                continue;
            }
            if last_end.is_none_or(|previous| start - previous > day.timeline_merge_gap_ms) {
                count += 1;
            }
            last_end = Some(last_end.unwrap_or(end).max(end));
            exact_ms += end - start;
        }
        // Hourly imports can add duration without telling us when the app was used.
        let duration_ms = day
            .apps
            .iter()
            .find(|app| app.0 == key)
            .map_or(exact_ms, |app| app.2);
        Self {
            count: (duration_ms <= exact_ms).then_some(count),
            duration_ms,
        }
    }

    fn duration_parts(&self, locale: Locale) -> Vec<(i64, String)> {
        let minutes = self.duration_ms / 60_000;
        if minutes == 0 && self.duration_ms > 0 {
            return vec![(
                self.duration_ms / 1000,
                messages::destination_detail_second_unit(locale),
            )];
        }
        let mut parts = Vec::with_capacity(2);
        if minutes >= 60 {
            parts.push((minutes / 60, messages::destination_detail_hour_unit(locale)));
        }
        if minutes == 0 || minutes % 60 != 0 {
            parts.push((
                minutes % 60,
                messages::destination_detail_minute_unit(locale),
            ));
        }
        parts
    }

    pub(super) fn render(&self, locale: Locale, colors: Palette, scale: f32) -> Div {
        let count = self.count.map_or_else(|| "—".into(), |n| n.to_string());
        let unit = messages::destination_detail_usage_unit(locale, self.count.unwrap_or_default());
        let hint = if self.count.is_some() {
            messages::destination_detail_usage_hint(locale)
        } else {
            messages::destination_detail_usage_unavailable(locale)
        };
        let duration = self.duration_parts(locale);
        let time = duration
            .iter()
            .map(|(n, unit)| format!("{n} {unit}"))
            .collect::<Vec<_>>()
            .join(" ");
        let value = |number: String, unit: String| {
            div()
                .flex()
                .items_baseline()
                .gap(px(4. * scale))
                .child(
                    div()
                        .text_size(px(16. * scale))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(number),
                )
                .child(
                    div()
                        .text_size(px(13. * scale))
                        .text_color(colors.secondary)
                        .child(unit),
                )
        };
        let summary = div()
            .id("detail-app-usage")
            .accessibility_id("detail-app-usage")
            .role(Role::Label)
            .aria_label(format!("{count} {unit} ･ {time}"))
            .aria_description(hint.clone())
            .test_support()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .line_height(px(20. * scale))
            .gap(px(8. * scale))
            .child(value(count, unit))
            .child(
                div()
                    .size(px(3. * scale))
                    .rounded_full()
                    .bg(colors.secondary),
            )
            .children(
                duration
                    .into_iter()
                    .map(|(n, unit)| value(n.to_string(), unit)),
            );
        div()
            .flex()
            .flex_none()
            .items_center()
            .ml(px(quietpro::CARD_GAP * scale))
            .gap(px(quietpro::CARD_GAP * scale))
            .child(quietpro::vertical_divider(colors).h(px(16. * scale)))
            .child(quietpro::with_text_tooltip(summary, hint, colors))
    }
}

#[test]
fn usage_units_follow_locale_and_omit_empty_duration_parts() {
    for (locale, count, unit, duration_ms, expected) in [
        (
            Locale::ZhCn,
            3,
            "次",
            4_500_000,
            vec![(1, "小时"), (15, "分钟")],
        ),
        (Locale::EnUs, 2, "uses", 59_999, vec![(59, "s")]),
        (Locale::RuRu, 22, "раза", 3_600_000, vec![(1, "ч")]),
        (Locale::Es, 1, "uso", 60_000, vec![(1, "min")]),
    ] {
        let usage = DailyUsage {
            count: Some(count),
            duration_ms,
        };
        assert_eq!(messages::destination_detail_usage_unit(locale, count), unit);
        assert_eq!(
            usage.duration_parts(locale),
            expected
                .into_iter()
                .map(|(n, s)| (n, s.to_owned()))
                .collect::<Vec<_>>()
        );
    }
}

use super::{HistoryDay, Locale, Palette, duration, label, stamp, text};
use crate::windows::main::MainLayout;
use gpui_kit::{base::TestSupportExt, prelude::*, *};
use quietpro::{CARD_GAP, CARD_TITLE_GAP, CONTENT_INSET};

#[derive(Clone, Copy)]
pub(super) struct OverviewLayout {
    pub maximized: bool,
    pub scale: f32,
    pub left_width: f32,
}

impl OverviewLayout {
    pub fn new(main: MainLayout) -> Self {
        let scale = main.scale;
        let columns =
            f32::from(main.page_width) - 2. * (CONTENT_INSET * scale + 1.) - CARD_GAP * scale;
        Self {
            maximized: main.maximized,
            scale,
            left_width: (columns * 0.45).max(260.),
        }
    }

    pub fn scaled(self, value: f32) -> Pixels {
        px(value * self.scale)
    }

    fn inset(self) -> Pixels {
        self.scaled(CONTENT_INSET) + px(1.)
    }

    pub fn chart_width(self) -> f32 {
        self.left_width - 2. * f32::from(self.inset())
    }

    fn horizontal_summary(self) -> bool {
        // Leave room for three clock values, including a full start–end range.
        self.maximized && self.chart_width() >= 3. * 128. * self.scale + 2.
    }

    pub fn card(self, colors: Palette) -> Div {
        quietpro::content_card(colors.border, colors.panel)
            .p(self.inset())
            .gap(self.scaled(CARD_TITLE_GAP))
    }

    pub fn summary(self, day: Option<&HistoryDay>, locale: Locale, colors: Palette) -> Div {
        let (total, active, peak) = day
            .map(|day| {
                let peak = day
                    .hours
                    .iter()
                    .enumerate()
                    .max_by_key(|(h, ms)| (**ms, std::cmp::Reverse(*h)))
                    .unwrap();
                let active = day
                    .records
                    .iter()
                    .filter(|r| r.end > r.start)
                    .fold(None::<(i64, i64)>, |bounds, r| {
                        Some(
                            bounds
                                .map_or((r.start, r.end), |(a, b)| (a.min(r.start), b.max(r.end))),
                        )
                    })
                    .map(|(a, b)| format!("{} - {}", stamp(a, "%H:%M"), stamp(b, "%H:%M")))
                    .unwrap_or_else(|| "—".into());
                let peak = if *peak.1 == 0 {
                    "—".to_owned()
                } else {
                    format!("{:02}:00 ･ {}", peak.0, duration(*peak.1))
                };
                (duration(day.apps.iter().map(|a| a.2).sum()), active, peak)
            })
            .unwrap_or_default();
        let caption = |key| {
            label(text(locale, key))
                .text_size(self.scaled(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.secondary)
        };
        let divider = || quietpro::vertical_divider(colors).h(self.scaled(40.));
        let body = div().flex_1().min_h_0().flex().items_center();
        let body = if self.horizontal_summary() {
            let metric = |key: &'static str, value: String, size, weight| {
                div()
                    .id(key)
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(self.scaled(4.))
                    .child(
                        caption(key)
                            .line_height(self.scaled(20.))
                            .whitespace_nowrap(),
                    )
                    .child(
                        label(value)
                            .text_size(self.scaled(size))
                            .line_height(self.scaled(28.))
                            .font_weight(weight)
                            .whitespace_nowrap(),
                    )
            };
            body.child(metric(
                "history.summaryDuration",
                total,
                20.,
                FontWeight::BOLD,
            ))
            .child(divider())
            .child(metric(
                "history.activeSpan",
                active,
                16.,
                FontWeight::MEDIUM,
            ))
            .child(divider())
            .child(metric("history.peakHour", peak, 16., FontWeight::MEDIUM))
        } else {
            let summary_row = |name: &'static str, value: String| {
                div()
                    .id(name)
                    .test_support()
                    .w_full()
                    .flex()
                    .justify_between()
                    .items_baseline()
                    .gap(self.scaled(12.))
                    .child(caption(name))
                    .child(
                        label(value)
                            .text_size(self.scaled(14.))
                            .font_weight(FontWeight::MEDIUM),
                    )
            };
            body.child(
                div()
                    .id("history.summaryDuration")
                    .test_support()
                    .flex_1()
                    .flex_grow(35.)
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(self.scaled(4.))
                    .child(caption("history.summaryDuration"))
                    .child(
                        label(total)
                            .min_h(self.scaled(28.))
                            .text_size(self.scaled(20.))
                            .font_weight(FontWeight::BOLD),
                    ),
            )
            .child(
                divider()
                    .id("history-summary-divider")
                    .test_support()
                    .mr(self.scaled(16.)),
            )
            .child(
                div()
                    .flex_1()
                    .flex_grow(65.)
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(self.scaled(8.))
                    .child(summary_row("history.activeSpan", active))
                    .child(summary_row("history.peakHour", peak)),
            )
        };
        self.card(colors)
            .flex_1()
            .child(
                quietpro::heading(text(locale, "history.daySummary"))
                    .text_size(self.scaled(16.))
                    .flex_none(),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{CARD_GAP, MainLayout, OverviewLayout};
    use gpui_kit::{px, size};

    #[test]
    fn full_screen_summary_fits_three_metrics_at_the_default_and_capped_scale() {
        for (w, h) in [(1280., 720.), (1366., 728.), (2048., 1104.), (3440., 1440.)] {
            let viewport = size(px(w), px(h));
            let main = MainLayout::new(viewport, true);
            let width = f32::from(main.page_width);
            let layout = OverviewLayout::new(main);
            let columns = width - 2. * f32::from(layout.inset()) - CARD_GAP * layout.scale;
            assert!((layout.left_width / columns - 0.45).abs() < 0.001);
            assert!(layout.horizontal_summary());
            assert!(!OverviewLayout::new(MainLayout::new(viewport, false)).horizontal_summary());
        }
        let narrow = MainLayout::new(size(px(1024.), px(768.)), true);
        assert!(!OverviewLayout::new(narrow).horizontal_summary());
    }
}

use super::{Today, TodayLayout, content_card, regular_caption};
use crate::features::{format::duration, page_controls::label};
use gpui_kit::{prelude::*, *};
use patina_activity_model::{DaySummary, Locale, format_text, text};
use quietpro::{
    CARD_TITLE_GAP, HOURLY_PLOT_MIN_HEIGHT, HourlyBar, HourlyChart, HourlySegment, heading,
};
use quietpro::{Palette, activity_display_color};

pub(super) fn focus(
    data: Option<&DaySummary>,
    locale: Locale,
    layout: TodayLayout,
    card_height: f32,
    colors: Palette,
    dark: bool,
) -> Stateful<Div> {
    let panel = content_card(colors.border, colors.panel)
        .id("today-focus-panel")
        .role(Role::Group)
        .accessibility_id("today-focus-panel")
        .p(layout.inset());
    let title = heading(text(locale, "dashboard.focusShare")).text_size(layout.scaled(16.));
    let Some(data) = data else {
        return panel.child(title);
    };
    let content_width = layout.chart_width();
    let scale = layout.scale;
    let footer = (20. + CARD_TITLE_GAP) * scale;
    let body_height =
        card_height - 2. * f32::from(layout.inset()) - (24. + CARD_TITLE_GAP) * scale - footer;
    let limit = if content_width >= 440.
        && (!layout.maximized || body_height >= (7. * 24. + 6. * 4.) * scale)
    {
        6
    } else {
        4
    };
    let compact = content_width < 320.;
    let donut_size = layout.donut_size(body_height);
    let mut slices: Vec<_> = data
        .categories
        .iter()
        .take(limit)
        .map(|c| {
            (
                c.label.clone(),
                c.duration_ms,
                activity_display_color(c.color, colors.panel, dark),
                c.id == "anonymous",
            )
        })
        .collect();
    let rest: i64 = data
        .categories
        .iter()
        .skip(limit)
        .map(|c| c.duration_ms)
        .sum();
    if rest > 0 {
        slices.push((
            text(locale, "hourlyActivityChart.remainingCategories"),
            rest,
            activity_display_color(u32::from(colors.secondary) >> 8, colors.panel, dark),
            false,
        ));
    }
    let rows = slices.len().max(2) as f32;
    let row_gap = if layout.maximized {
        ((body_height * 0.85 - rows * 24. * scale) / (rows - 1.)).clamp(4. * scale, 16. * scale)
    } else {
        4.
    };
    let mut legend = div()
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(row_gap))
        .when(layout.maximized, |s| s.max_w(layout.scaled(256.)));
    for (name, ms, color, dotted) in &slices {
        legend = legend.child(
            div()
                .flex()
                .min_h(layout.scaled(24.))
                .items_center()
                .gap(layout.scaled(quietpro::LEGEND_LABEL_GAP))
                .font_weight(FontWeight::MEDIUM)
                .child(
                    div()
                        .relative()
                        .overflow_hidden()
                        .flex_none()
                        .size(layout.scaled(quietpro::LEGEND_DOT_SIZE))
                        .rounded_full()
                        .bg(*color)
                        .when(*dotted, |s| {
                            s.child(quietpro::dot_pattern(colors.secondary))
                        }),
                )
                .child(label(name.clone()).min_w_0().flex_1().truncate())
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_color(colors.secondary)
                        .child(duration(*ms)),
                ),
        );
    }
    if slices.is_empty() {
        legend = legend.child(
            regular_caption(text(locale, "dashboard.emptyState"), colors)
                .text_size(layout.scaled(12.)),
        );
    }
    let total = data.total_duration_ms;
    let donut = quietpro::DonutChart {
        id: "today-focus-donut".into(),
        compact,
        colors,
        slices: slices
            .iter()
            .map(|(label, ms, color, dotted)| {
                let percent = if total > 0 {
                    *ms as f64 / total as f64 * 100.
                } else {
                    0.
                };
                quietpro::DonutSlice {
                    value: *ms as f64,
                    color: *color,
                    description: format!("{label} ･ {} ･ {percent:.0}%", duration(*ms)).into(),
                    dotted: *dotted,
                }
            })
            .collect(),
    };
    let delta = total - data.yesterday_duration_ms;
    let direction = match delta.cmp(&0) {
        std::cmp::Ordering::Greater => "increase",
        std::cmp::Ordering::Less => "decrease",
        _ => "same",
    };
    let comparison = format_text(
        locale,
        "dashboard.comparedWithYesterday",
        &[
            ("direction", direction.into()),
            ("deltaLabel", duration(delta.abs())),
        ],
    );
    let comparison = div()
        .id("today-comparison")
        .role(Role::Group)
        .accessibility_id(format!("today-comparison-{direction}"))
        .flex_none()
        .flex()
        .items_center()
        .gap(layout.scaled(4.))
        .pt(layout.scaled(CARD_TITLE_GAP))
        .justify_end()
        .child(
            quietpro::glyph(
                match delta.cmp(&0) {
                    std::cmp::Ordering::Greater => quietpro::Icon::TrendingUp,
                    std::cmp::Ordering::Less => quietpro::Icon::TrendingDown,
                    _ => quietpro::Icon::Minus,
                },
                colors.secondary,
            )
            .size(layout.scaled(12.)),
        )
        .child(
            label(comparison)
                .text_size(layout.scaled(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.secondary),
        );
    let gap = if layout.maximized {
        (content_width * 0.075).clamp(16., 64. * scale)
    } else {
        16.
    };
    panel
        .child(title.mb(layout.scaled(CARD_TITLE_GAP)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(gap))
                .text_size(layout.scaled(12.))
                .when(layout.maximized, |s| {
                    s.justify_center().min_h_0().overflow_hidden()
                })
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .size(px(donut_size))
                        .flex()
                        .flex_col()
                        .gap(layout.scaled(4.))
                        .items_center()
                        .justify_center()
                        .child(donut.with_diameter(donut_size))
                        .child(
                            label(duration(total))
                                .text_size(layout.scaled(20.))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(
                            quietpro::caption(text(locale, "dashboard.total"), colors)
                                .text_size(layout.scaled(14.))
                                .font_weight(FontWeight::MEDIUM),
                        ),
                )
                .child(legend),
        )
        .child(comparison)
}

fn hourly_duration(ms: i64) -> String {
    if ms < 60_000 {
        duration(ms)
    } else {
        format!("{}m", (ms + 30_000) / 60_000)
    }
}

impl Today {
    pub(super) fn hourly(
        &self,
        data: &DaySummary,
        wide: bool,
        colors: Palette,
        dark: bool,
    ) -> HourlyChart {
        let grouped = self.client.navigation.get().hourly_by_category;
        let locale = self.client.locale.get();
        let category_colors: Vec<_> = data
            .categories
            .iter()
            .map(|category| {
                (
                    category,
                    activity_display_color(category.color, colors.panel, dark),
                )
            })
            .collect();
        let remaining_color =
            activity_display_color(u32::from(colors.secondary) >> 8, colors.panel, dark);
        let total_color = activity_display_color(u32::from(colors.accent) >> 8, colors.panel, dark);
        let bars = std::array::from_fn(|hour| {
            let mut segments: Vec<_> = category_colors
                .iter()
                .map(|(c, color)| {
                    (
                        c.hourly_duration_ms[hour],
                        c.label.clone(),
                        *color,
                        c.id == "anonymous",
                    )
                })
                .filter(|(ms, _, _, _)| *ms > 0)
                .collect();
            segments.sort_by_key(|s| s.0);
            let ms: i64 = segments.iter().map(|s| s.0).sum();
            let limit = if wide { 6 } else { 4 };
            if segments.len() > limit {
                let rest = segments.drain(..segments.len() - limit).map(|s| s.0).sum();
                segments.insert(
                    0,
                    (
                        rest,
                        text(locale, "hourlyActivityChart.remainingCategories"),
                        remaining_color,
                        false,
                    ),
                );
            }
            HourlyBar {
                label: format!(
                    "{hour:02}:00 ･ {} {}",
                    text(locale, "hourlyActivityChart.activeMinutes"),
                    hourly_duration(ms)
                ),
                fraction: ms as f32 / 3_600_000.,
                segments: if grouped {
                    segments
                        .into_iter()
                        .map(|(part_ms, label, color, dotted)| HourlySegment {
                            label,
                            value: hourly_duration(part_ms),
                            fraction: part_ms as f32 / ms as f32,
                            color,
                            dotted,
                        })
                        .collect()
                } else {
                    Vec::new()
                },
            }
        });
        HourlyChart {
            bars,
            colors,
            total_color,
            min_plot_height: px(HOURLY_PLOT_MIN_HEIGHT),
            tooltip_id: "hour-tooltip",
        }
    }
}

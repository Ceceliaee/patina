use crate::{
    CONTENT_INSET, HOURLY_AXIS_FONT_SIZE, ICON_CONTROL_SIZE, LEGEND_DOT_SIZE, LEGEND_LABEL_GAP,
    Palette, content_card, continuous_frame, heading, tooltip_surface,
};
use gpui_kit::{base::TestSupportExt, prelude::*, *};

pub struct TimelineSegment {
    pub start_fraction: f32,
    pub end_fraction: f32,
    pub color: Rgba,
    pub description: String,
    pub anonymous: bool,
}

/// Presentation for a full-day overview; time mapping and actions belong to the page.
#[derive(IntoElement)]
pub struct TimelineOverview {
    pub title: String,
    pub legends: Vec<(String, Rgba)>,
    pub segments: Vec<TimelineSegment>,
    pub actions: AnyElement,
    pub notice: Option<String>,
    pub colors: Palette,
}

struct LegendTip {
    entries: Vec<(String, Rgba)>,
    colors: Palette,
    scale: f32,
}

fn legend_entry(name: String, color: Rgba, colors: Palette, scale: f32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(LEGEND_LABEL_GAP * scale))
        .text_size(px(12. * scale))
        .line_height(px(16. * scale))
        .text_color(colors.secondary)
        .child(
            div()
                .size(px(LEGEND_DOT_SIZE * scale))
                .flex_none()
                .rounded_full()
                .bg(color),
        )
        .child(
            div()
                .min_w_0()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(name),
        )
}

impl Render for LegendTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tooltip_surface(self.colors, self.scale)
            .id("timeline-hidden-legends")
            .role(Role::Tooltip)
            .flex()
            .flex_col()
            .gap(px(8. * self.scale))
            .children(
                self.entries.iter().map(|(name, color)| {
                    legend_entry(name.clone(), *color, self.colors, self.scale)
                }),
            )
    }
}

fn fitting_legend_widths(
    widths: impl IntoIterator<Item = f32>,
    total: usize,
    available: f32,
    overflow_width: f32,
    gap: f32,
) -> Vec<f32> {
    let mut used = 0.;
    let mut visible = Vec::new();
    for (i, width) in widths.into_iter().enumerate() {
        let next = used + if i == 0 { 0. } else { gap } + width;
        let remaining = if i + 1 < total {
            gap + overflow_width
        } else {
            0.
        };
        if next + remaining > available {
            break;
        }
        used = next;
        visible.push(width);
    }
    visible
}

fn tick_step(available: f32, label_width: f32, gap: f32) -> usize {
    [2, 3, 4, 6, 12]
        .into_iter()
        .find(|step| {
            let intervals = (24 / *step) as f32;
            label_width + intervals * (label_width + gap) <= available
        })
        .unwrap_or(24)
}

impl RenderOnce for TimelineOverview {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.layout(None)
    }
}

impl TimelineOverview {
    /// Fill the assigned height and adapt legend and time labels to the available width.
    pub fn with_scale(self, scale: f32) -> impl IntoElement {
        self.layout(Some(scale))
    }

    fn layout(self, scale: Option<f32>) -> impl IntoElement {
        let adaptive = scale.is_some();
        let scale = scale.unwrap_or(1.);
        let c = self.colors;
        let gap = 12. * scale;
        let legends = container_query(move |size, win, _| {
            let measure = |text: &str| {
                let run = win.text_style().to_run(text.len());
                f32::from(
                    win.text_system()
                        .shape_line(text.to_owned().into(), px(12. * scale), &[run], None)
                        .width,
                )
            };
            let mut entries = self.legends;
            let total = entries.len();
            let overflow_width = measure(&format!("+{total}")) + 8. * scale;
            // Shape only the names that might fit after the title and actions take their space.
            let widths = fitting_legend_widths(
                entries
                    .iter()
                    .take(if adaptive { total } else { 7 })
                    .map(|(name, _)| {
                        measure(name).min(88. * scale)
                            + (LEGEND_DOT_SIZE + LEGEND_LABEL_GAP) * scale
                    }),
                total,
                size.width.into(),
                overflow_width,
                gap,
            );
            let hidden = entries.split_off(widths.len());
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(gap))
                .when(adaptive, |row| row.overflow_hidden())
                .children(
                    entries
                        .into_iter()
                        .zip(widths)
                        .map(|((name, color), width)| {
                            legend_entry(name, color, c, scale).flex_none().w(px(width))
                        }),
                )
                .when(!hidden.is_empty(), |row| {
                    row.child(
                        div()
                            .id("timeline-legend-overflow")
                            .role(Role::Label)
                            .aria_label(
                                hidden
                                    .iter()
                                    .map(|(name, _)| name.as_str())
                                    .collect::<Vec<_>>()
                                    .join(", "),
                            )
                            .flex_none()
                            .text_size(px(12. * scale))
                            .text_color(c.secondary)
                            .child(format!("+{}", hidden.len()))
                            .tooltip(move |_, cx| {
                                cx.new(|_| LegendTip {
                                    entries: hidden.clone(),
                                    colors: c,
                                    scale,
                                })
                                .into()
                            }),
                    )
                })
        })
        .flex_1()
        .min_w_0()
        .h(px(ICON_CONTROL_SIZE * scale));
        let header = div()
            .flex()
            .items_center()
            .gap(px(gap))
            .child(heading(self.title).text_size(px(16. * scale)).flex_none())
            .child(legends)
            .child(div().flex().flex_none().child(self.actions));
        let mut body = div()
            .flex()
            .flex_col()
            .when(adaptive, |body| body.flex_1().min_h_0())
            .gap(px(crate::CARD_TITLE_GAP * scale))
            .child(header.flex_none());
        let track = continuous_frame(px(8.), c.border, c.canvas)
            .id("history-overview-track")
            .accessibility_id("history-overview-track")
            .role(Role::Group)
            .test_support()
            .h(px(48. * scale))
            .when(!adaptive, |track| track.flex_none())
            .w_full()
            .rounded(px(8.))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(relative(0.5))
                    .h(px(1.))
                    .bg(c.border),
            )
            .children(self.segments.into_iter().enumerate().filter_map(|(i, s)| {
                let start = s.start_fraction.clamp(0., 1.);
                let end = s.end_fraction.clamp(0., 1.);
                if end <= start {
                    return None;
                }
                let description = s.description;
                Some(crate::with_text_tooltip(
                    div()
                        .id(("overview-segment", i))
                        .accessibility_id(SharedString::from(format!("overview-segment-{i}")))
                        .role(Role::Label)
                        .aria_label(description.clone())
                        .absolute()
                        .top(relative(1. / 6.))
                        .h(relative(2. / 3.))
                        .left(relative(start))
                        .w(relative(end - start))
                        .rounded(px(2.))
                        .bg(s.color)
                        .overflow_hidden()
                        .when(s.anonymous, |s| s.child(crate::dot_pattern(c.secondary))),
                    description,
                    c,
                ))
            }));
        let axis_height = px(20. * scale);
        let axis = crate::layout::chart_axis_labels(c)
            .justify_between()
            .h(axis_height)
            .flex_none()
            .line_height(axis_height);
        let axis = if adaptive {
            container_query(move |size, win, _| {
                let label_width = crate::layout::axis_label_width("00:00", win) * scale;
                let step = tick_step(size.width.into(), label_width, 16. * scale);
                axis.w_full()
                    .text_size(px(HOURLY_AXIS_FONT_SIZE * scale))
                    .children((0..=24).step_by(step).map(|hour| format!("{hour:02}:00")))
            })
            .h(axis_height)
            .flex_none()
            .into_any_element()
        } else {
            axis.children(["00:00", "06:00", "12:00", "18:00", "24:00"])
                .into_any_element()
        };
        body = body.child(
            div()
                .flex()
                .flex_col()
                .when(adaptive, |plot| plot.flex_1().min_h_0().justify_center())
                .gap(px(8. * scale))
                .child(track)
                .child(axis),
        );
        if let Some(notice) = self.notice {
            body = body.child(
                div()
                    .text_size(px(12. * scale))
                    .text_color(c.secondary)
                    .child(notice),
            );
        }
        content_card(c.border, c.panel)
            .p(px(CONTENT_INSET * scale + 1.))
            .when(adaptive, |card| card.h_full())
            .flex_none()
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{fitting_legend_widths, tick_step};

    #[test]
    fn legend_overflow_reserves_counter_and_handles_resize() {
        let visible_legend_count = |widths: &[f32], total, available, counter| {
            fitting_legend_widths(widths.iter().copied(), total, available, counter, 12.).len()
        };
        let widths = [60., 80., 100.];
        assert_eq!(visible_legend_count(&widths, 3, 264., 24.), 3);
        assert_eq!(visible_legend_count(&widths, 3, 188., 24.), 2);
        assert_eq!(visible_legend_count(&widths, 3, 95., 24.), 0);
        assert_eq!(visible_legend_count(&[], 0, 0., 24.), 0);
        assert_eq!(visible_legend_count(&[20.; 7], 12, 216., 24.), 6);
    }

    #[test]
    fn adaptive_legend_uses_the_remaining_width_and_stops_measuring_at_overflow() {
        for scale in [1., 1.25] {
            let widths = (0..100).map(|index| {
                assert!(index <= 8);
                60. * scale
            });
            let shown = fitting_legend_widths(
                widths,
                100,
                (8. * (60. + 12.) + 32.) * scale,
                32. * scale,
                12. * scale,
            );
            assert_eq!(shown.len(), 8);
        }
    }

    #[test]
    fn timeline_ticks_fit_the_track_and_include_both_day_boundaries() {
        for scale in [1., 1.25] {
            for (width, expected) in [
                (1024., 2),
                (608., 2),
                (607., 3),
                (400., 4),
                (240., 6),
                (180., 12),
                (100., 24),
            ] {
                let step = tick_step(width * scale, 32. * scale, 16. * scale);
                assert_eq!(step, expected);
                assert_eq!(24 % step, 0);
                assert!(32. + 48. * (24 / step) as f32 <= width);
            }
        }
    }

    #[cfg(feature = "test-support")]
    #[gpui_kit::test]
    fn legend_paints_the_fitting_entries_on_the_first_frame(cx: &mut gpui_kit::TestAppContext) {
        use super::*;
        use gpui_kit::test::TestWindowExt;

        struct Preview(f32);
        impl Render for Preview {
            fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let colors = Palette::from(win.appearance());
                div().w(px(self.0)).when(self.0 > 0., |row| {
                    row.child(TimelineOverview {
                        title: "时间轴".into(),
                        legends: [
                            "Editor",
                            "Tracker",
                            "短视频",
                            "Screen Capture",
                            "Notes",
                            "Web Browser",
                            "代码编辑器",
                            "文档",
                            "Music",
                            "终端",
                            "Player",
                        ]
                        .into_iter()
                        .map(|name| (name.into(), rgb(0x123456)))
                        .collect(),
                        segments: vec![],
                        actions: div().w(px(84.)).into_any_element(),
                        notice: None,
                        colors,
                    })
                })
            }
        }

        cx.update(gpui_kit::init);
        let (handle, preview) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|_| Preview(0.))
            })
            .unwrap()
        });
        cx.update_window(handle, |_, win, cx| {
            for width in [900., 320., 0., 900.] {
                preview.update(cx, |p, cx| {
                    p.0 = width;
                    cx.notify();
                });
                win.render_frame(cx);
                let positions = |win: &Window| {
                    win.painted_quads()
                        .iter()
                        .filter(|q| q.background == rgb(0x123456).into())
                        .map(|q| q.bounds)
                        .collect::<Vec<_>>()
                };
                let first = positions(win);
                let count = first.len();
                match width {
                    0. => assert_eq!(count, 0),
                    320. => assert!(
                        (1..7).contains(&count),
                        "narrow legend painted {count} entries"
                    ),
                    _ => assert_eq!(count, 7),
                }
                win.render_frame(cx);
                assert_eq!(first, positions(win), "legend moved after its first paint");
            }
        })
        .unwrap();
    }

    #[cfg(feature = "test-support")]
    #[gpui_kit::test]
    fn legend_text_can_paint_descenders_and_stays_within_label_width(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use super::*;
        use gpui_kit::test::TestWindowExt;

        struct Labels;
        impl Render for Labels {
            fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let colors = Palette::from(window.appearance());
                div().p(px(16.)).flex().flex_col().children(
                    ["Google Chrome", "Google Chrome with a long profile name"].map(|name| {
                        legend_entry(name.into(), colors.accent, colors, 1.)
                            .w(px(88. + LEGEND_DOT_SIZE + LEGEND_LABEL_GAP))
                            .underline()
                    }),
                )
            }
        }

        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::init_fonts(cx).unwrap();
        });
        let (handle, _) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Labels)).unwrap()
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            // Underlines share the shaped text's width and its paint mask.
            let lines = window.painted_underlines();
            assert_eq!(lines.len(), 2);
            for line in lines {
                assert!(line.bounds.size.width <= px(88.).scale(window.scale_factor()));
                assert!(
                    line.content_mask.bounds.bottom()
                        >= line.bounds.bottom() + px(2.).scale(window.scale_factor())
                );
            }
        })
        .unwrap();
    }
}

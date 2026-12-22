use crate::{
    HOURLY_AXIS_FONT_SIZE, HOURLY_AXIS_GAP, HOURLY_BAR_TOP_RADIUS, HOURLY_BAR_WIDTH, Palette,
    dot_pattern,
    layout::{CHART_TOOLTIP_WIDTH, chart_axis_labels, popover_scroll_body},
    tooltip_surface,
};
use gpui_kit::base::TestSupportExt;
use gpui_kit::{prelude::*, *};
use std::{fmt::Write, time::Duration};

pub struct HourlySegment {
    pub label: String,
    pub value: String,
    pub fraction: f32,
    pub color: Rgba,
    pub dotted: bool,
}

pub struct HourlyBar {
    pub label: String,
    pub fraction: f32,
    /// Supply segments from the baseline up. The tooltip lists them from the top down.
    pub segments: Vec<HourlySegment>,
}

#[derive(IntoElement)]
pub struct HourlyChart {
    pub bars: [HourlyBar; 24],
    pub colors: Palette,
    pub total_color: Rgba,
    pub min_plot_height: Pixels,
    pub tooltip_id: &'static str,
}

#[derive(IntoElement)]
struct HourlyChartLayout {
    chart: HourlyChart,
    bar_width: f32,
    axis_font_size: f32,
    dense_ticks: bool,
}

impl HourlyChart {
    /// Dense ticks label every third hour instead of every sixth hour.
    pub fn with_layout(
        self,
        bar_width: f32,
        axis_font_size: f32,
        dense_ticks: bool,
    ) -> impl IntoElement + RenderOnce {
        HourlyChartLayout {
            chart: self,
            bar_width,
            axis_font_size,
            dense_ticks,
        }
    }
}

fn axis_labels(dense: bool) -> impl ExactSizeIterator<Item = &'static str> {
    [
        "00:00", "03:00", "06:00", "09:00", "12:00", "15:00", "18:00", "21:00",
    ]
    .into_iter()
    .step_by(if dense { 1 } else { 2 })
}

struct ChartState {
    focus: [FocusHandle; 24],
    hovered: Option<usize>,
    focused: Option<usize>,
    hide: Option<Task<()>>,
    scroll: ScrollHandle,
}

impl ChartState {
    fn new(win: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = std::array::from_fn(|hour| {
            let focus = cx.focus_handle().tab_stop(true);
            cx.on_focus(&focus, win, move |_, win, cx| {
                cx.defer_in(win, move |state, _, cx| {
                    state.hide = None;
                    state.hovered = None;
                    state.focused = Some(hour);
                    state.scroll.set_offset(Point::default());
                    cx.notify();
                });
            })
            .detach();
            cx.on_blur(&focus, win, move |_, win, cx| {
                cx.defer_in(win, move |state, _, cx| {
                    if state.focused == Some(hour) {
                        state.focused = None;
                        cx.notify();
                    }
                });
            })
            .detach();
            focus
        });
        Self {
            focus,
            hovered: None,
            focused: None,
            hide: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn hover(&mut self, hour: usize, over: bool, cx: &mut Context<Self>) {
        if over {
            self.hide = None;
            if self.hovered != Some(hour) {
                if self.hovered.or(self.focused) != Some(hour) {
                    self.scroll.set_offset(Point::default());
                }
                self.hovered = Some(hour);
                cx.notify();
            }
        } else if self.hovered == Some(hour) {
            // Allow the pointer to cross from a column into its scrollable tooltip.
            self.hide = Some(cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let _ = view.update(cx, |state, cx| {
                    if state.hovered == Some(hour) {
                        state.hovered = None;
                        cx.notify();
                    }
                });
            }));
        }
    }

    fn key(&mut self, hour: usize, event: &KeyDownEvent, scale: f32, cx: &mut Context<Self>) {
        if self.hovered.or(self.focused).is_none() {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.hide = None;
                self.hovered = None;
                self.focused = None;
            }
            key @ ("up" | "down") if self.hovered.or(self.focused) == Some(hour) => {
                let offset = self.scroll.offset();
                let step = px(32. * scale);
                let delta = if key == "up" { step } else { -step };
                let next = (offset.y + delta).clamp(-self.scroll.max_offset().y, px(0.));
                self.scroll.set_offset(point(offset.x, next));
            }
            _ => return,
        }
        cx.notify();
        cx.stop_propagation();
    }
}

impl RenderOnce for HourlyChart {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        RenderOnce::render(
            self.with_layout(HOURLY_BAR_WIDTH, HOURLY_AXIS_FONT_SIZE, false),
            win,
            cx,
        )
    }
}

impl RenderOnce for HourlyChartLayout {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let chart = self.chart;
        let state = win.use_keyed_state(chart.tooltip_id, cx, ChartState::new);
        let scale = crate::MainLayout::for_window(win).scale;
        let c = chart.colors;
        let mut plot = div()
            .relative()
            .flex()
            .items_end()
            .flex_1()
            .w_full()
            .min_h(chart.min_plot_height)
            .border_b_1()
            .border_color(c.track);
        let mut tooltip = None;
        let active = state.read(cx).hovered.or(state.read(cx).focused);
        for (hour, bar) in chart.bars.into_iter().enumerate() {
            let mut description = bar.label.clone();
            for segment in bar.segments.iter().rev() {
                let _ = write!(description, "\n{} {}", segment.label, segment.value);
            }
            if bar.fraction > 0. && active == Some(hour) {
                let hover = state.clone();
                let scaled = |value| px(value * scale);
                let details = popover_scroll_body("hour-tooltip-scroll")
                    .gap(scaled(4.))
                    .track_scroll(&state.read(cx).scroll)
                    .child(bar.label)
                    .children(bar.segments.iter().rev().enumerate().map(|(index, s)| {
                        div()
                            .id(("hour-tooltip-row", index))
                            .test_support()
                            .flex()
                            .items_center()
                            .gap(scaled(4.))
                            .child(
                                div()
                                    .flex_none()
                                    .size(scaled(6.))
                                    .rounded_full()
                                    .bg(s.color),
                            )
                            .child(div().flex_1().min_w_0().child(s.label.clone()))
                            .child(s.value.clone())
                    }));
                let surface = tooltip_surface(c, scale)
                    .id(chart.tooltip_id)
                    .test_support()
                    .accessibility_id(chart.tooltip_id)
                    .role(Role::Tooltip)
                    .aria_label(description.clone())
                    .w_full()
                    .min_h_0()
                    .max_h(scaled(180.))
                    .occlude()
                    .on_hover(move |over, _, cx| hover.update(cx, |s, cx| s.hover(hour, *over, cx)))
                    .child(details);
                tooltip = Some(
                    div()
                        .absolute()
                        .top(scaled(4.))
                        .bottom(scaled(4.))
                        .when_else(hour < 12, |s| s.right_0(), |s| s.left_0())
                        .w(relative(0.5))
                        .max_w(CHART_TOOLTIP_WIDTH * scale)
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(surface),
                );
            }
            let top = bar.segments.len().saturating_sub(1);
            let column = div()
                .w(px(self.bar_width))
                .h(relative(bar.fraction.clamp(0., 1.)))
                .flex()
                .flex_col_reverse()
                .overflow_hidden()
                .rounded_t(px(HOURLY_BAR_TOP_RADIUS))
                .bg(chart.total_color)
                .children(bar.segments.into_iter().enumerate().map(|(i, s)| {
                    div()
                        .relative()
                        .overflow_hidden()
                        .w_full()
                        .h(relative(s.fraction))
                        .when(i == top, |d| d.rounded_t(px(HOURLY_BAR_TOP_RADIUS)))
                        .bg(s.color)
                        .when(s.dotted, |d| d.child(dot_pattern(c.secondary)))
                }));
            plot = plot.child(
                div()
                    .id(("hour", hour))
                    .test_support()
                    .role(Role::Label)
                    .aria_value(description)
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_end()
                    .justify_center()
                    .when(bar.fraction > 0., |d| {
                        let hover = state.clone();
                        let keys = state.clone();
                        d.track_focus(&state.read(cx).focus[hour])
                            .hover(move |s| s.bg(c.hover))
                            .focus_visible(move |s| s.border_1().border_color(c.secondary))
                            .on_hover(move |over, _, cx| {
                                hover.update(cx, |s, cx| s.hover(hour, *over, cx))
                            })
                            .on_key_down(move |event, _, cx| {
                                keys.update(cx, |s, cx| s.key(hour, event, scale, cx))
                            })
                    })
                    .child(column),
            );
        }
        let labels = axis_labels(self.dense_ticks);
        let label_width = relative(1. / labels.len() as f32);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(plot.children(tooltip))
            .child(
                chart_axis_labels(c)
                    .text_size(px(self.axis_font_size))
                    .w_full()
                    .flex_none()
                    .mt(px(HOURLY_AXIS_GAP * scale))
                    .children(labels.enumerate().map(|(index, hour)| {
                        div()
                            .id(("hour-label", index))
                            .test_support()
                            .w(label_width)
                            .child(hour)
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::axis_labels;

    #[test]
    fn ticks_align_with_hour_boundaries() {
        for (dense, interval) in [(false, 6), (true, 3)] {
            let labels = axis_labels(dense);
            assert_eq!(labels.len() * interval, 24);
            for (i, label) in labels.enumerate() {
                assert_eq!(label, format!("{:02}:00", i * interval));
            }
        }
    }
}

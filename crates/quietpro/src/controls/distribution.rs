use crate::{Palette, continuous_corner_layer};
use gpui_kit::{base::TestSupportExt, prelude::*, *};

pub const DISTRIBUTION_ROW_HEIGHT: f32 = 48.;
const ROW_RADIUS: f32 = 12.;

pub struct DistributionValue {
    pub duration: String,
    pub ratio: f32,
    pub color: Rgba,
}

pub fn duration_share(duration: &str, percent: f64, c: Palette) -> Stateful<Div> {
    let summary = SharedString::from(format!("{duration} ･ {percent:.0}%"));
    div()
        .id(summary.clone())
        .role(Role::Label)
        .aria_value(summary.clone())
        .whitespace_nowrap()
        .text_color(c.secondary)
        .font_weight(crate::REGULAR_TEXT_WEIGHT)
        .child(StyledText::new(summary).with_highlights([(
            0..duration.len(),
            HighlightStyle {
                font_weight: Some(FontWeight::MEDIUM),
                ..Default::default()
            },
        )]))
}

pub fn distribution_row(
    id: impl Into<ElementId>,
    name: String,
    name_content: impl IntoElement,
    value: DistributionValue,
    mark: impl IntoElement,
    c: Palette,
) -> Stateful<Div> {
    scaled_distribution_row(id, name, name_content, value, mark, c, 1.)
}

/// The caller scales the supplied mark and the scrollbar step by the same factor.
pub fn scaled_distribution_row(
    id: impl Into<ElementId>,
    name: String,
    name_content: impl IntoElement,
    value: DistributionValue,
    mark: impl IntoElement,
    c: Palette,
    scale: f32,
) -> Stateful<Div> {
    let scaled = |value: f32| px(value * scale);
    let DistributionValue {
        duration,
        ratio,
        color,
    } = value;
    let ratio = if ratio.is_finite() {
        ratio.clamp(0., 1.)
    } else {
        0.
    };
    div()
        .id(id)
        .relative()
        .flex()
        .flex_col()
        .justify_start()
        .flex_none()
        .w_full()
        .min_w_0()
        .h(scaled(DISTRIBUTION_ROW_HEIGHT))
        .px(scaled(8.))
        .pt(scaled(8.))
        .text_color(transparent_black())
        .child(continuous_corner_layer(scaled(ROW_RADIUS), px(0.)))
        .child(crate::continuous_corner_fill(
            scaled(ROW_RADIUS),
            px(1.),
            c.panel,
        ))
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .gap(scaled(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(scaled(20.))
                        .gap(scaled(8.))
                        .text_color(c.text)
                        .text_size(scaled(14.))
                        .line_height(scaled(20.))
                        .font_weight(FontWeight::NORMAL)
                        .child(
                            div()
                                .size(scaled(crate::UNFRAMED_APP_ICON_SIZE))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(mark),
                        )
                        .child(
                            div()
                                .id("name")
                                .role(Role::Label)
                                .aria_value(name.clone())
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(name_content),
                        )
                        .child(
                            duration_share(&duration, f64::from(ratio * 100.), c)
                                .id("value")
                                .flex_none()
                                .text_size(scaled(12.))
                                .test_support(),
                        ),
                )
                .child(
                    div()
                        .id("track")
                        .w_full()
                        .h(scaled(4.))
                        .flex_none()
                        .rounded_full()
                        .overflow_hidden()
                        .bg(c.panel.blend(c.secondary.opacity(0.05)))
                        .child(div().h_full().w(relative(ratio)).rounded_full().bg(color))
                        .test_support(),
                ),
        )
}

use crate::{ControlSize, ScaledControlSize, continuous_corner_layer, theme::Palette};
use gpui_kit::{
    ElementId, HighlightStyle, Pixels, SharedString, StyledText, Svg,
    base::{Button, TestSupportExt},
    div,
    prelude::*,
    px, transparent_black,
};
use std::ops::Range;

const BUTTON_GROUP: &str = "quietpro-text-button";
const CORNER_RADIUS: f32 = crate::layout::grid_px(12);

pub trait ButtonSizeExt {
    fn control_size(self, size: impl Into<ScaledControlSize>) -> Self;
}

impl ButtonSizeExt for Button {
    fn control_size(self, size: impl Into<ScaledControlSize>) -> Self {
        let size = size.into();
        let height = size.base.height() * size.scale;
        self.min_h(height).h(height)
    }
}

pub fn text_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    colors: Palette,
    enabled: bool,
) -> Button {
    scaled_text_button(id, label, colors, enabled, 1.)
}

pub fn scaled_text_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    colors: Palette,
    enabled: bool,
    scale: f32,
) -> Button {
    let label = label.into();
    build_text_button(
        id,
        label.clone(),
        colors,
        enabled,
        ButtonLayout::new(scale),
        label,
    )
}

pub fn text_button_with_radius(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    colors: Palette,
    enabled: bool,
    radius: Pixels,
) -> Button {
    scaled_text_button_with_radius(id, label, colors, enabled, radius, 1.)
}

pub fn scaled_text_button_with_radius(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    colors: Palette,
    enabled: bool,
    radius: Pixels,
    scale: f32,
) -> Button {
    let label = label.into();
    build_text_button(
        id,
        label.clone(),
        colors,
        enabled,
        ButtonLayout {
            radius: radius * scale,
            ..ButtonLayout::new(scale)
        },
        label,
    )
}

pub fn text_button_with_icon(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    colors: Palette,
    enabled: bool,
    icon: Svg,
    highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
) -> Button {
    scaled_text_button_with_icon(id, label, colors, enabled, icon, highlights, 1.)
}

pub fn scaled_text_button_with_icon(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    colors: Palette,
    enabled: bool,
    icon: Svg,
    highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    scale: f32,
) -> Button {
    let label = label.into();
    let mut caption = StyledText::new(label.clone());
    if enabled {
        caption = caption.with_highlights(highlights);
    }
    build_text_button(
        id,
        label,
        colors,
        enabled,
        ButtonLayout {
            icon: Some(icon),
            ..ButtonLayout::new(scale)
        },
        caption,
    )
}

struct ButtonLayout {
    radius: Pixels,
    icon: Option<Svg>,
    scale: f32,
}

impl ButtonLayout {
    fn new(scale: f32) -> Self {
        Self {
            radius: px(CORNER_RADIUS),
            icon: None,
            scale,
        }
    }
}

fn build_text_button(
    id: impl Into<ElementId>,
    label: SharedString,
    colors: Palette,
    enabled: bool,
    layout: ButtonLayout,
    content: impl IntoElement,
) -> Button {
    let ButtonLayout {
        radius,
        icon,
        scale,
    } = layout;
    let face = div()
        .id("face")
        .absolute()
        .inset_0()
        .text_color(colors.panel)
        .when(enabled, |s| {
            s.group_active(BUTTON_GROUP, move |s| s.text_color(colors.track))
        })
        .child(continuous_corner_layer(radius, px(1.)));
    let caption = div()
        .id("caption")
        .border_1()
        .border_color(transparent_black())
        .text_color(if enabled {
            colors.secondary
        } else {
            colors.disabled_text
        })
        .when(enabled, |s| {
            s.group_hover(BUTTON_GROUP, move |s| s.text_color(colors.text))
                .group_active(BUTTON_GROUP, move |s| s.text_color(colors.text))
        })
        .when_some(icon, |s, icon| {
            s.flex().items_center().gap(px(8. * scale)).child(
                icon.flex_none()
                    .size(px(14. * scale))
                    .when(!enabled, |s| s.text_color(colors.disabled_text)),
            )
        })
        .child(content)
        .test_support();
    Button::new(id)
        .accessibility_label(label)
        .disabled(!enabled)
        .group(BUTTON_GROUP)
        .relative()
        .min_h(ControlSize::Large.height() * scale)
        .px(px(super::CONTROL_HORIZONTAL_PADDING * scale))
        .text_size(px(14. * scale))
        .line_height(px(20. * scale))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .text_color(colors.border)
        .whitespace_nowrap()
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(move |s| s.text_color(colors.border_strong))
                .focus_visible(move |s| s.text_color(colors.secondary))
        })
        .child(continuous_corner_layer(radius, px(0.)))
        .child(face)
        .child(caption)
}

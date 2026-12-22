use crate::{Icon, Palette, continuous_corner_layer, glyph};
use gpui_kit::{base::Button, prelude::*, *};

const GROUP: &str = "sidebar-navigation-item";
const RADIUS: f32 = 16.;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum NavigationItemState {
    Idle,
    Opening,
    Selected,
}

pub fn navigation_item(
    id: &'static str,
    label: String,
    icon: Icon,
    show_label: bool,
    state: NavigationItemState,
    colors: Palette,
    scale: f32,
) -> Button {
    let scaled = |value: f32| px(value * scale);
    let selected = state == NavigationItemState::Selected;
    let fill = match state {
        NavigationItemState::Idle => colors.canvas,
        NavigationItemState::Opening => colors.track,
        NavigationItemState::Selected => colors.hover,
    };
    let ink = if selected {
        colors.accent
    } else {
        colors.secondary
    };
    let face = div()
        .id("face")
        .absolute()
        .inset_0()
        .text_color(fill)
        .when(state == NavigationItemState::Idle, |s| {
            s.group_hover(GROUP, move |s| s.text_color(colors.chrome))
                .group_active(GROUP, move |s| s.text_color(colors.track))
        })
        .child(continuous_corner_layer(scaled(RADIUS), px(1.)));
    Button::new(id)
        .accessibility_label(label.clone())
        .selected(selected)
        .aria_selected(selected)
        .group(GROUP)
        .relative()
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(scaled(4.))
        .px(scaled(4.))
        .w_full()
        .h(scaled(40.))
        .cursor_pointer()
        .text_color(fill)
        .focus_visible(move |s| s.text_color(colors.secondary))
        .child(continuous_corner_layer(scaled(RADIUS), px(0.)))
        .child(face)
        .child(glyph(icon, ink).size(scaled(if show_label { 16. } else { 20. })))
        .when(show_label, |s| {
            s.child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(scaled(12.))
                    .line_height(scaled(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink)
                    .child(label),
            )
        })
}

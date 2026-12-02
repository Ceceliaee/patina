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
) -> Button {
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
        .child(continuous_corner_layer(px(RADIUS), px(1.)));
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
        .gap(px(4.))
        .px(px(4.))
        .w_full()
        .h(px(40.))
        .cursor_pointer()
        .text_color(fill)
        .focus_visible(move |s| s.text_color(colors.secondary))
        .child(continuous_corner_layer(px(RADIUS), px(0.)))
        .child(face)
        .child(glyph(icon, ink).size(px(if show_label { 16. } else { 20. })))
        .when(show_label, |s| {
            s.child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink)
                    .child(label),
            )
        })
}

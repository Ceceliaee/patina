use crate::Palette;
use gpui_kit::{
    base::{Slider, SliderIndicator, SliderThumb, SliderTrack, slider::SliderState},
    prelude::*,
    *,
};

pub fn value_slider(
    state: &Entity<SliderState>,
    label: String,
    enabled: bool,
    c: Palette,
    cx: &App,
) -> Slider {
    scaled_value_slider(state, label, enabled, c, 1., cx)
}

pub fn scaled_value_slider(
    state: &Entity<SliderState>,
    label: String,
    enabled: bool,
    c: Palette,
    scale: f32,
    cx: &App,
) -> Slider {
    let scaled = |v: f32| px(v * scale);
    let progress = relative(state.read(cx).percentage().end);
    let rail = SliderIndicator::new(state)
        .relative()
        .w_full()
        .h(scaled(4.))
        .rounded_full()
        .bg(c.track)
        .child(div().w(progress).h_full().rounded_full().bg(c.control_fill))
        .child(
            SliderThumb::new(state)
                .disabled(!enabled)
                .when(enabled, |s| s.cursor_pointer())
                .absolute()
                .left(progress)
                .ml(scaled(-6.))
                .top(scaled(-4.))
                .size(scaled(12.))
                .rounded_full()
                .bg(c.control_fill),
        );
    Slider::new(state)
        .accessibility_label(label)
        .disabled(!enabled)
        .w(scaled(112.))
        .h(scaled(28.))
        .flex_none()
        .when(enabled, |s| s.cursor_pointer())
        .when(!enabled, |s| s.opacity(0.52))
        .child(
            SliderTrack::new(state)
                .disabled(!enabled)
                .relative()
                .size_full()
                .when(enabled, |s| s.cursor_pointer())
                .px(scaled(6.))
                .flex()
                .items_center()
                .child(rail),
        )
}

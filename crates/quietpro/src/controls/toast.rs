use crate::{Palette, continuous_frame};
use gpui_kit::{Div, prelude::*, px};

/// Non-modal feedback surface; the host owns placement, content and dismissal.
pub fn toast_surface(colors: Palette, scale: f32) -> Div {
    continuous_frame(px(12. * scale), colors.border, colors.panel)
        .flex()
        .items_center()
        .gap(px(8. * scale))
        .px(px(12. * scale))
        .min_h(px(32. * scale))
        .max_w(px(360. * scale))
        .text_size(px(12. * scale))
        .line_height(px(20. * scale))
        .text_color(colors.text)
}

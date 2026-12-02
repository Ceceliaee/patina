use super::{label, stamp};
use gpui_kit::{base::TestSupportExt, prelude::*, *};
use patina_activity_model::{Locale, text};
use quietpro::Palette;

pub(crate) const ROW_HEIGHT: f32 = 40.;
pub(crate) const ROW_GAP: f32 = 8.;

pub(crate) fn list_height(count: usize) -> f32 {
    let visible = count.min(5);
    ROW_HEIGHT * visible as f32 + ROW_GAP * visible.saturating_sub(1) as f32
}

pub(crate) fn width(viewport: Size<Pixels>) -> Pixels {
    px(428.).min((viewport.width - px(2. * quietpro::DIALOG_WINDOW_MARGIN)).max(px(0.)))
}

pub(crate) fn opens_above(rect: Bounds<Pixels>, viewport: Size<Pixels>, count: usize) -> bool {
    let below = viewport.height - rect.bottom();
    let height =
        2. * quietpro::DIALOG_FRAME_INSET + 20. + quietpro::CARD_TITLE_GAP + list_height(count);
    below < px(height + 8.) && rect.top() > below
}

pub(crate) fn disclosure_icon(open: bool, anchor: Anchor) -> quietpro::Icon {
    match (open, anchor) {
        (false, _) => quietpro::Icon::ChevronRight,
        (true, Anchor::BottomLeft | Anchor::BottomRight) => quietpro::Icon::ChevronUp,
        (true, _) => quietpro::Icon::ChevronDown,
    }
}

pub(crate) fn surface(
    colors: Palette,
    viewport: Size<Pixels>,
    locale: Locale,
    list: impl IntoElement,
) -> Div {
    quietpro::dialog_surface(colors, viewport)
        .w(width(viewport))
        .child(
            label(text(locale, "history.titleDetails"))
                .flex_none()
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(FontWeight::BOLD),
        )
        .child(list)
}

pub(crate) fn card(colors: Palette) -> Div {
    quietpro::continuous_frame(px(12.), colors.border, colors.panel)
        .flex()
        .flex_none()
        .h(px(ROW_HEIGHT))
        .items_center()
        .gap(px(12.))
        .px(px(12.))
}

pub(crate) fn time_range(start: i64, end: i64) -> String {
    format!("{} – {}", stamp(start, "%H:%M"), stamp(end, "%H:%M"))
}

pub(crate) fn timing(duration: String, time: String, colors: Palette) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .items_end()
        .text_size(px(12.))
        .line_height(px(16.))
        .whitespace_nowrap()
        .child(label(duration).test_support())
        .child(label(time).test_support().text_color(colors.secondary))
}

#[cfg(test)]
mod tests {
    use super::disclosure_icon;
    use gpui_kit::Anchor;
    use quietpro::Icon;

    #[test]
    fn disclosure_points_toward_the_visible_title_panel() {
        for (anchor, expanded) in [
            (Anchor::BottomLeft, Icon::ChevronUp),
            (Anchor::BottomRight, Icon::ChevronUp),
            (Anchor::TopLeft, Icon::ChevronDown),
            (Anchor::TopRight, Icon::ChevronDown),
        ] {
            assert_eq!(
                disclosure_icon(false, anchor).path(),
                Icon::ChevronRight.path()
            );
            assert_eq!(disclosure_icon(true, anchor).path(), expanded.path());
        }
    }
}

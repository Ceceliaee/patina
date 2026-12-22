use gpui_kit::{prelude::*, *};

pub(crate) const fn grid_px(value: u16) -> f32 {
    assert!(value.is_multiple_of(4), "off-grid spacing or corner radius");
    value as f32
}

pub const CARD_GAP: f32 = grid_px(16);
pub const CARD_TITLE_GAP: f32 = grid_px(12);
pub const APP_CARD_GAP: f32 = grid_px(12);
pub const CONTENT_INSET: f32 = grid_px(16);
pub const LEGEND_DOT_SIZE: f32 = 8.;
pub const LEGEND_LABEL_GAP: f32 = grid_px(8);
pub const REGULAR_TEXT_WEIGHT: FontWeight = FontWeight::NORMAL;
pub const SETTINGS_ROW_HEIGHT: f32 = 48.;
pub const SUBHEADING_GAP: f32 = grid_px(8);
pub const SECTION_GROUP_GAP: f32 = grid_px(12);
pub const SIDEBAR_WIDTH: f32 = 108.;
pub const SHELL_PADDING: f32 = grid_px(24);
pub const HOURLY_PLOT_MIN_HEIGHT: f32 = 128.;
pub const HOURLY_BAR_WIDTH: f32 = 8.;
pub const HOURLY_BAR_TOP_RADIUS: f32 = grid_px(4);
pub const HOURLY_AXIS_GAP: f32 = grid_px(8);
pub const HOURLY_AXIS_FONT_SIZE: f32 = 12.;
pub(crate) const CHART_TOOLTIP_WIDTH: Pixels = px(144.);
const AXIS_LABEL_WEIGHT: FontWeight = FontWeight::MEDIUM;

/// Shared by the main window and overlays rendered outside its styled root.
pub struct MainLayout {
    pub maximized: bool,
    pub scale: f32,
    pub page_width: Pixels,
}

impl MainLayout {
    const DEFAULT_MAXIMIZED_SCALE: f32 = 1.25;

    pub fn for_window(window: &Window) -> Self {
        Self::new(
            window.viewport_size(),
            window.is_maximized() || window.is_fullscreen(),
        )
    }

    pub fn new(viewport: Size<Pixels>, maximized: bool) -> Self {
        // GPUI already applies monitor DPI and the windowed 3:2 scale.
        let scale = if maximized {
            // Keep the default unless the 1280 x 720 layout would exceed the work area.
            let fit = (f32::from(viewport.width) / 1280.).min(f32::from(viewport.height) / 720.);
            fit.clamp(1., Self::DEFAULT_MAXIMIZED_SCALE)
        } else {
            1.
        };
        let chrome = 2. * SHELL_PADDING + SIDEBAR_WIDTH + CARD_GAP;
        Self {
            maximized,
            scale,
            page_width: viewport.width - px(chrome * scale),
        }
    }
}

pub(crate) fn chart_axis_labels(c: crate::Palette) -> Div {
    scaled_chart_axis_labels(c, 1.)
}

pub(crate) fn scaled_chart_axis_labels(c: crate::Palette, scale: f32) -> Div {
    div()
        .flex()
        .text_size(px(HOURLY_AXIS_FONT_SIZE * scale))
        .font_weight(AXIS_LABEL_WEIGHT)
        .text_color(c.secondary)
}

pub(crate) fn axis_label_width(label: &str, win: &Window) -> f32 {
    scaled_axis_label_width(label, 1., win)
}

pub(crate) fn scaled_axis_label_width(label: &str, scale: f32, win: &Window) -> f32 {
    let mut run = win.text_style().to_run(label.len());
    run.font.weight = AXIS_LABEL_WEIGHT;
    f32::from(
        win.text_system()
            .shape_line(
                label.to_owned().into(),
                px(HOURLY_AXIS_FONT_SIZE * scale),
                &[run],
                None,
            )
            .width,
    )
}

pub fn outer_frame(colors: crate::Palette) -> Div {
    continuous_frame(px(16.), colors.border, colors.canvas).flex_col()
}

pub fn navigation_rail(scale: f32) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8. * scale))
        .px(px(8. * scale))
        .py(px(24. * scale))
}

pub fn shell_content(scale: f32) -> Div {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .gap(px(CARD_GAP * scale))
        .p(px(SHELL_PADDING * scale))
        .pt(px(16. * scale))
}

pub fn page(c: crate::Palette) -> Div {
    scaled_page(c, 1.)
}

pub fn scaled_page(c: crate::Palette, scale: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .p(px(CONTENT_INSET * scale))
        .gap(px(CARD_GAP * scale))
        .text_color(c.text)
}
pub fn heading(name: String) -> Stateful<Div> {
    div()
        .id(SharedString::from(name.clone()))
        .role(Role::Heading)
        .aria_label(name.clone())
        .text_size(px(16.))
        .font_weight(FontWeight::BOLD)
        .child(name)
}

pub fn group_heading(name: String) -> Stateful<Div> {
    heading(name)
        .aria_level(3)
        .text_size(px(14.))
        .line_height(px(20.))
}
pub fn continuous_frame(radius: Pixels, border: Rgba, fill: Rgba) -> Div {
    div().relative().flex().min_w_0().min_h_0().p(px(1.)).child(
        gpui_kit::canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                crate::continuous_corner::paint_frame(bounds, radius, border, fill, window);
            },
        )
        .absolute()
        .inset_0(),
    )
}

pub fn content_card(border: Rgba, fill: Rgba) -> Div {
    scaled_content_card(border, fill, 1.)
}

pub fn scaled_content_card(border: Rgba, fill: Rgba, scale: f32) -> Div {
    continuous_frame(px(16.), border, fill)
        .flex_col()
        .p(px(CONTENT_INSET * scale) + px(1.))
}

pub fn popover_scroll_body(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(8.))
}

pub fn page_title_row(name: String, icon: crate::Icon, c: crate::Palette) -> Div {
    scaled_page_title_row(name, icon, c, 1.)
}

pub fn scaled_page_title_row(
    name: String,
    icon: crate::Icon,
    c: crate::Palette,
    scale: f32,
) -> Div {
    continuous_frame(px(16.), c.border, c.panel)
        .flex_row()
        .flex_none()
        .h(px(64. * scale))
        .px(px(CONTENT_INSET * scale + 1.))
        .items_center()
        .gap(px(8. * scale))
        .child(crate::glyph(icon, c.secondary).size(px(20. * scale)))
        .child(
            heading(name)
                .accessibility_id("page-title")
                .aria_level(1)
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(18. * scale))
                .line_height(px(24. * scale)),
        )
}
pub fn page_actions() -> Div {
    div().flex().flex_none().items_center().gap(px(8.))
}

/// Adjacent icon controls share an edge without overlapping their hit areas.
pub fn icon_actions() -> Div {
    div().flex().flex_none().items_center().gap(px(0.))
}

#[cfg(test)]
mod tests {
    #[test]
    #[should_panic(expected = "off-grid spacing or corner radius")]
    fn spacing_rejects_a_half_step() {
        super::grid_px(6);
    }
}

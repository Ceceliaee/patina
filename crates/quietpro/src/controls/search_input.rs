use crate::{Icon, Palette, continuous_corner_layer, glyph};
use gpui_kit::{
    base::{
        Button, Input,
        input::{InputEditorStyle, InputState},
    },
    prelude::*,
    *,
};

const CORNER_RADIUS: f32 = 16.;

pub fn search_input(
    id: impl Into<ElementId>,
    input: &Entity<InputState>,
    clear_label: String,
    colors: Palette,
    win: &Window,
    cx: &mut App,
) -> Stateful<Div> {
    scaled_search_input(id, input, clear_label, colors, 1., win, cx)
}

pub fn scaled_search_input(
    id: impl Into<ElementId>,
    input: &Entity<InputState>,
    clear_label: String,
    colors: Palette,
    scale: f32,
    win: &Window,
    cx: &mut App,
) -> Stateful<Div> {
    let focus = input.focus_handle(cx);
    let focused = focus.is_focused(win);
    let fill = search_fill(colors, focused);
    input.update(cx, |state, _| {
        state.set_editor_style(InputEditorStyle {
            foreground: colors.text.into(),
            muted_foreground: colors.secondary.into(),
            background: fill.into(),
            caret: colors.text.into(),
            selection: colors.secondary.opacity(0.2).into(),
            ..Default::default()
        });
    });
    let outside_focus = focus.clone();
    let has_text = !input.read(cx).value().is_empty();
    let clear_input = input.clone();
    scaled_search_input_frame(id, colors, focused, has_text, scale)
        .on_click(move |_, win, cx| win.focus(&focus, cx))
        .on_mouse_down_out(move |_, win, cx| {
            if outside_focus.is_focused(win) {
                win.blur(cx);
            }
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(20. * scale))
                .text_color(colors.text)
                .line_height(px(20. * scale))
                .font_weight(FontWeight::NORMAL)
                .child(Input::new(input)),
        )
        .when(has_text, |frame| {
            frame.child(
                Button::new("clear")
                    .accessibility_label(clear_label)
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24. * scale))
                    .cursor_pointer()
                    .text_color(transparent_black())
                    .hover(move |s| s.text_color(colors.secondary.opacity(0.08)))
                    .focus_visible(move |s| s.text_color(colors.secondary.opacity(0.14)))
                    .child(continuous_corner_layer(px(12. * scale), px(0.)))
                    .child(glyph(Icon::X, colors.secondary).size(px(16. * scale)))
                    .on_click(move |_, win, cx| {
                        clear_input.update(cx, |state, cx| {
                            state.set_value("", win, cx);
                            state.focus(win, cx);
                        });
                    }),
            )
        })
}

fn search_fill(colors: Palette, focused: bool) -> Rgba {
    if focused {
        colors.panel.blend(colors.secondary.opacity(0.03))
    } else {
        colors.panel
    }
}

pub fn search_input_frame(
    id: impl Into<ElementId>,
    colors: Palette,
    focused: bool,
    has_text: bool,
) -> Stateful<Div> {
    scaled_search_input_frame(id, colors, focused, has_text, 1.)
}

pub fn scaled_search_input_frame(
    id: impl Into<ElementId>,
    colors: Palette,
    focused: bool,
    has_text: bool,
    scale: f32,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(32. * scale))
        .pl(px(12. * scale))
        .pr(px(if has_text { 8. } else { 12. }) * scale)
        .gap(px(8. * scale))
        .text_size(px(12. * scale))
        .line_height(px(20. * scale))
        .font_weight(FontWeight::NORMAL)
        .text_color(colors.border)
        .when(!focused, |s| {
            s.hover(move |s| s.text_color(colors.border_strong))
        })
        .child(continuous_corner_layer(px(CORNER_RADIUS), px(0.)))
        .child(
            div()
                .absolute()
                .inset_0()
                .text_color(search_fill(colors, focused))
                .child(continuous_corner_layer(px(CORNER_RADIUS), px(1.))),
        )
        .child(glyph(Icon::Search, colors.secondary).size(px(16. * scale)))
}

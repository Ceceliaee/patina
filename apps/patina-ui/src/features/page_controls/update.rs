use super::{label, scrollable_rows};
use crate::windows::main::MainLayout;
use gpui_kit::{base::TestSupportExt, prelude::*, *};
use patina_i18n::{Locale, text};
use quietpro::Palette;

pub(crate) fn scaled_update_button(
    id: &'static str,
    caption: String,
    c: Palette,
    enabled: bool,
    scale: f32,
) -> gpui_kit::base::Button {
    quietpro::scaled_text_button(id, caption, c, enabled, scale).font_weight(FontWeight::MEDIUM)
}

pub(crate) fn update_dialog_surface(c: Palette, win: &Window) -> Div {
    let scale = MainLayout::for_window(win).scale;
    quietpro::scaled_dialog_surface(c, win.viewport_size(), scale).w(px(500. * scale))
}

/// Keep the version, heading and actions in place when the release notes are long.
pub(crate) fn with_release_notes(
    body: Stateful<Div>,
    notes: String,
    scroll: &ScrollHandle,
    locale: Locale,
    c: Palette,
    win: &Window,
) -> Stateful<Div> {
    let scale = MainLayout::for_window(win).scale;
    let title = text(locale, "update.releaseNotes");
    let viewport = div()
        .id("update-release-notes")
        .flex_1()
        .min_w_0()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .child(label(notes).test_support())
        .test_support();
    body.child(
        quietpro::heading(title.clone())
            .text_size(px(16. * scale))
            .flex_none(),
    )
    .child(
        scrollable_rows(
            "update-notes-scrollbar",
            viewport,
            (scroll, win.line_height() * scale),
            title,
            locale,
            c,
            scale,
        )
        .flex_initial()
        .min_h(win.line_height() * scale),
    )
}

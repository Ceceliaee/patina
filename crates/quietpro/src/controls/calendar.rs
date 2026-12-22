use crate::{ControlSize, Palette, continuous_corner_layer, continuous_frame};
use gpui_kit::{prelude::*, *};

fn calendar_control_face(c: Palette) -> Rgba {
    c.panel.blend(c.secondary.opacity(0.025))
}

pub fn calendar_controls() -> Div {
    scaled_calendar_controls(1.)
}

pub fn scaled_calendar_controls(scale: f32) -> Div {
    crate::page_actions().gap(px(4. * scale))
}

pub fn calendar_caption(label: impl Into<SharedString>, c: Palette) -> Div {
    scaled_calendar_caption(label, c, 1.)
}

pub fn scaled_calendar_caption(label: impl Into<SharedString>, c: Palette, scale: f32) -> Div {
    continuous_frame(px(12.), c.border, calendar_control_face(c))
        .h(px(28. * scale))
        .min_w(px(80. * scale))
        .px(px(12. * scale))
        .flex_none()
        .items_center()
        .justify_center()
        .text_size(px(12. * scale))
        .line_height(px(20. * scale))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c.secondary)
        .hover(move |caption| caption.text_color(c.text))
        .child(label.into())
}

pub fn calendar_trigger(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    c: Palette,
) -> gpui_kit::base::Button {
    scaled_calendar_trigger(id, label, c, 1.)
}

pub fn scaled_calendar_trigger(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    c: Palette,
    scale: f32,
) -> gpui_kit::base::Button {
    crate::scaled_text_button(
        id,
        label,
        Palette {
            panel: calendar_control_face(c),
            ..c
        },
        true,
        scale,
    )
}

pub fn calendar_arrow_frame(control: gpui_kit::base::Button, size: ControlSize, c: Palette) -> Div {
    scaled_calendar_arrow_frame(control, size, c, 1.)
}

pub fn scaled_calendar_arrow_frame(
    control: gpui_kit::base::Button,
    size: ControlSize,
    c: Palette,
    scale: f32,
) -> Div {
    let edge = size.height() * scale;
    continuous_frame(edge * 0.5, c.border, calendar_control_face(c))
        .size(edge)
        .flex_none()
        .p_0()
        .child(control.size_full())
}

#[derive(Clone, Copy, Default)]
pub struct CalendarDayState {
    pub enabled: bool,
    pub selected: bool,
    pub in_range: bool,
    pub active: bool,
    pub keyboard: bool,
    pub outside_month: bool,
    pub today: bool,
}

pub fn calendar_surface(c: Palette) -> Div {
    scaled_calendar_surface(c, 1.)
}

pub fn scaled_calendar_surface(c: Palette, scale: f32) -> Div {
    continuous_frame(px(16. * scale), c.border, c.panel)
        .w(px(228. * scale))
        .p(px(16. * scale))
        .flex_col()
        .gap(px(8. * scale))
        .occlude()
}

pub fn calendar_month_header(
    previous: impl IntoElement,
    title: String,
    next: impl IntoElement,
) -> Div {
    scaled_calendar_month_header(previous, title, next, 1.)
}

pub fn scaled_calendar_month_header(
    previous: impl IntoElement,
    title: String,
    next: impl IntoElement,
    scale: f32,
) -> Div {
    div()
        .flex()
        .items_center()
        .h(px(28. * scale))
        .flex_none()
        .gap(px(4. * scale))
        .child(previous)
        .child(
            div()
                .id("calendar-month-title")
                .role(Role::Label)
                .aria_value(title.clone())
                .flex_1()
                .text_center()
                .text_size(px(14. * scale))
                .font_weight(FontWeight::BOLD)
                .child(title),
        )
        .child(next)
}

pub fn calendar_weekdays(names: [String; 7], c: Palette) -> Div {
    scaled_calendar_weekdays(names, c, 1.)
}

pub fn scaled_calendar_weekdays(names: [String; 7], c: Palette, scale: f32) -> Div {
    div()
        .flex()
        .h(px(24. * scale))
        .flex_none()
        .children(names.into_iter().map(|name| {
            div()
                .w(px(28. * scale))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12. * scale))
                .text_color(c.secondary)
                .child(name)
        }))
}

pub fn calendar_week(id: impl Into<ElementId>) -> Stateful<Div> {
    scaled_calendar_week(id, 1.)
}

pub fn scaled_calendar_week(id: impl Into<ElementId>, scale: f32) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Row)
        .flex()
        .h(px(28. * scale))
        .flex_none()
}

pub fn calendar_day(
    id: impl Into<ElementId>,
    name: String,
    number: u32,
    state: CalendarDayState,
    c: Palette,
) -> gpui_kit::base::Button {
    scaled_calendar_day(id, name, number, state, c, 1.)
}

pub fn scaled_calendar_day(
    id: impl Into<ElementId>,
    name: String,
    number: u32,
    state: CalendarDayState,
    c: Palette,
    scale: f32,
) -> gpui_kit::base::Button {
    let face = if state.selected {
        c.panel.blend(c.secondary.opacity(0.08))
    } else if state.in_range {
        c.panel.opacity(0.)
    } else if state.active && state.keyboard {
        c.panel.blend(c.secondary.opacity(0.05))
    } else {
        c.panel
    };
    gpui_kit::base::Button::new(id)
        .disabled(!state.enabled)
        .tab_stop(false)
        .focusable(false)
        .role(Role::GridCell)
        .aria_label(name)
        .aria_selected(state.selected || state.in_range)
        .when(state.active, |d| d.aria_active_descendant())
        .relative()
        .group("quietpro-calendar-day")
        .size(px(28. * scale))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .text_color(transparent_black())
        .when(state.enabled, |d| d.cursor_pointer())
        .when(state.enabled, |d| d.hover(move |d| d.text_color(c.border)))
        .child(continuous_corner_layer(px(12. * scale), px(0.)))
        .child(
            div()
                .absolute()
                .inset_0()
                .text_color(face)
                .when(state.enabled && !state.selected, |d| {
                    d.group_hover("quietpro-calendar-day", move |d| {
                        d.text_color(c.panel.blend(c.secondary.opacity(0.03)))
                    })
                })
                .child(continuous_corner_layer(px(12. * scale), px(1.))),
        )
        .child(
            div()
                .text_size(px(12. * scale))
                .line_height(px(16. * scale))
                .font_weight(FontWeight::NORMAL)
                .text_color(if !state.enabled {
                    c.disabled_text
                } else if state.outside_month {
                    c.secondary.opacity(0.6)
                } else {
                    c.text
                })
                .child(number.to_string()),
        )
        .when(state.today, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom(px(2. * scale))
                    .size(px(4. * scale))
                    .rounded_full()
                    .bg(c.secondary),
            )
        })
}

/// A range cell keeps the existing day target while joining adjacent selected dates.
pub fn calendar_range_cell(
    day: impl IntoElement,
    in_range: bool,
    joins_left: bool,
    joins_right: bool,
    c: Palette,
) -> Div {
    scaled_calendar_range_cell(day, in_range, joins_left, joins_right, c, 1.)
}

pub fn scaled_calendar_range_cell(
    day: impl IntoElement,
    in_range: bool,
    joins_left: bool,
    joins_right: bool,
    c: Palette,
    scale: f32,
) -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .size(px(28. * scale))
        .items_center()
        .justify_center()
        .when(in_range, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(2. * scale))
                    .bottom(px(2. * scale))
                    .left(if joins_left {
                        relative(0.)
                    } else {
                        relative(0.5)
                    })
                    .right(if joins_right {
                        relative(0.)
                    } else {
                        relative(0.5)
                    })
                    .bg(c.panel.blend(c.secondary.opacity(0.035))),
            )
        })
        .child(day)
}

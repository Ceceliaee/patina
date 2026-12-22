use crate::{
    ControlSize, Icon, Palette, ScaledControlSize, continuous_corner_layer, glyph, layout::grid_px,
};
use gpui_kit::{
    App, Axis, ElementId, FocusHandle, FontWeight, KeyDownEvent, Pixels, Window,
    base::{Radio, RadioGroup, TestSupportExt},
    div,
    prelude::*,
    px, transparent_black,
};
use std::rc::Rc;

const TRACK_RADIUS: f32 = grid_px(16);
const OPTION_RADIUS: f32 = grid_px(12);
const OPTION_PADDING: f32 = grid_px(8);
const TRACK_PADDING: f32 = grid_px(4);
const FOCUS_RING: f32 = 1.;

pub fn medium_segmented_width<'a>(
    labels: impl IntoIterator<Item = &'a str>,
    size: Pixels,
    win: &Window,
) -> Pixels {
    scaled_medium_segmented_width(labels, size, win, 1.)
}

pub fn scaled_medium_segmented_width<'a>(
    labels: impl IntoIterator<Item = &'a str>,
    size: Pixels,
    win: &Window,
    scale: f32,
) -> Pixels {
    labels
        .into_iter()
        .enumerate()
        .fold(px(2. * TRACK_PADDING * scale), |width, (index, label)| {
            let mut run = win.text_style().to_run(label.len());
            run.font.weight = FontWeight::MEDIUM;
            let line = win
                .text_system()
                .shape_line(label.to_owned().into(), size, &[run], None);
            let gap = if index == 0 { 0. } else { 2. * FOCUS_RING };
            width + line.width.ceil() + px(2. * OPTION_PADDING * scale + gap)
        })
}

pub struct SegmentSelection<T> {
    pub displayed: T,
    pub requested: T,
}

impl<T: Copy> From<T> for SegmentSelection<T> {
    fn from(value: T) -> Self {
        Self {
            displayed: value,
            requested: value,
        }
    }
}

/// A controlled, horizontal single-choice group. Only its selected option is a tab stop.
pub fn segmented<T: Copy + Eq + 'static>(
    id: impl Into<ElementId>,
    label: String,
    options: impl IntoIterator<Item = (T, String, Option<Icon>, FocusHandle)>,
    selected: T,
    enabled: bool,
    colors: Palette,
    select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> RadioGroup {
    choice_group(
        (id, label),
        options,
        selected,
        enabled,
        colors,
        Layout::Row,
        select,
    )
}

/// Medium-weight labels use the primary text color on selection or hover.
/// The option's hit area spans the full height of the track.
pub fn segmented_with_medium_labels<T: Copy + Eq + 'static>(
    identity: (impl Into<ElementId>, String),
    options: impl IntoIterator<Item = (T, String, Option<Icon>, FocusHandle)>,
    selected: impl Into<SegmentSelection<T>>,
    enabled: bool,
    colors: Palette,
    option_size: impl Into<ScaledControlSize>,
    select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> RadioGroup {
    choice_group(
        identity,
        options,
        selected,
        enabled,
        colors,
        Layout::MediumLabels(option_size.into()),
        select,
    )
}

/// A page header's view switch, with larger bold labels.
pub fn page_tabs<T: Copy + Eq + 'static>(
    identity: (impl Into<ElementId>, String),
    options: impl IntoIterator<Item = (T, String, Option<Icon>, FocusHandle)>,
    selected: impl Into<SegmentSelection<T>>,
    colors: Palette,
    select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> RadioGroup {
    scaled_page_tabs(identity, options, selected, colors, 1., select)
}

pub fn scaled_page_tabs<T: Copy + Eq + 'static>(
    identity: (impl Into<ElementId>, String),
    options: impl IntoIterator<Item = (T, String, Option<Icon>, FocusHandle)>,
    selected: impl Into<SegmentSelection<T>>,
    colors: Palette,
    scale: f32,
    select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> RadioGroup {
    choice_group(
        identity,
        options,
        selected,
        true,
        colors,
        Layout::PageTabs(scale),
        select,
    )
}

#[derive(Clone, Copy)]
enum Layout {
    Row,
    PageTabs(f32),
    MediumLabels(ScaledControlSize),
    Rail { labels: bool },
}

pub fn section_rail<T: Copy + Eq + 'static>(
    identity: (impl Into<ElementId>, String),
    options: impl IntoIterator<Item = (T, String, Option<Icon>, FocusHandle)>,
    selected: T,
    enabled: bool,
    colors: Palette,
    labels: bool,
    select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> RadioGroup {
    choice_group(
        identity,
        options,
        selected,
        enabled,
        colors,
        Layout::Rail { labels },
        select,
    )
}

fn choice_group<T: Copy + Eq + 'static>(
    (id, label): (impl Into<ElementId>, String),
    options: impl IntoIterator<Item = (T, String, Option<Icon>, FocusHandle)>,
    selected: impl Into<SegmentSelection<T>>,
    enabled: bool,
    colors: Palette,
    layout: Layout,
    select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> RadioGroup {
    let selection = selected.into();
    let selected = selection.displayed;
    let vertical = matches!(layout, Layout::Rail { .. });
    let labels = matches!(layout, Layout::Rail { labels: true });
    let medium_labels = matches!(layout, Layout::MediumLabels(_));
    let (item_height, group_padding_y, scale) = match layout {
        Layout::Row => (ControlSize::Small.height(), TRACK_PADDING, 1.),
        Layout::PageTabs(scale) => (ControlSize::Small.height() * scale, TRACK_PADDING, scale),
        Layout::MediumLabels(size) => (size.base.height() * size.scale, 0., size.scale),
        Layout::Rail { .. } => (px(40.), TRACK_PADDING, 1.),
    };
    let scaled = |value: f32| px(value * scale);
    // Apply the whole inset once, so fractional DPI cannot round two parts differently.
    let face_inset_y = scaled(TRACK_PADDING - group_padding_y);
    let surface = |inset, color| {
        div()
            .absolute()
            .inset_0()
            .text_color(color)
            .child(continuous_corner_layer(scaled(TRACK_RADIUS), px(inset)))
    };
    let track_fill = colors.chrome.blend(colors.canvas.opacity(0.6));
    let option_hover = track_fill.blend(colors.track.opacity(0.35));
    let mut group = RadioGroup::new(id)
        .aria_label(label)
        .text_size(scaled(if matches!(layout, Layout::PageTabs(_)) {
            14.
        } else {
            12.
        }))
        .font_weight(if medium_labels {
            FontWeight::MEDIUM
        } else {
            FontWeight::BOLD
        })
        .axis(if vertical {
            Axis::Vertical
        } else {
            Axis::Horizontal
        })
        .relative()
        .flex()
        .flex_none()
        .when(vertical, |this| this.flex_col().gap(px(4.)))
        .items_center()
        .px(scaled(TRACK_PADDING))
        .py(scaled(group_padding_y))
        .child(surface(0., colors.border))
        .child(surface(1., track_fill));
    let select = Rc::new(select);
    let options = Rc::new(options.into_iter().collect::<Vec<_>>());
    let count = options.len();
    // Each neighbor owns half of the visible gap, keeping the hit targets contiguous.
    let half_gap = px(if vertical { 0. } else { FOCUS_RING });
    let tab_index = options
        .iter()
        .position(|(value, ..)| *value == selected)
        .unwrap_or(0);
    for (index, (value, label, icon, focus)) in options.iter().enumerate() {
        let left = if index == 0 { px(0.) } else { half_gap };
        let right = if index + 1 == count { px(0.) } else { half_gap };
        let value = *value;
        let checked = value == selected;
        let keyboard_options = options.clone();
        let keyboard_select = select.clone();
        let click_select = select.clone();
        let fill = if checked { colors.panel } else { track_fill };
        let ink = if !enabled {
            colors.disabled_text
        } else if checked {
            colors.text
        } else {
            colors.secondary
        };
        let caption = div()
            .text_color(ink)
            .when(
                enabled && matches!(layout, Layout::PageTabs(_) | Layout::MediumLabels(_)),
                |s| s.group_hover("segment", move |s| s.text_color(colors.text)),
            )
            .line_height(scaled(18.))
            .max_w_full()
            .truncate()
            .child(label.clone());
        let content = match icon {
            Some(icon) => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(glyph(*icon, ink).size(scaled(if vertical && !labels { 20. } else { 16. })))
                .when(labels, |this| this.child(caption))
                .into_any_element(),
            None => caption.into_any_element(),
        };
        let radio = Radio::new(("segment", index))
            .accessibility_label(label.clone())
            .set_position(index + 1, count)
            .checked(checked)
            .disabled(!enabled)
            .track_focus(focus)
            .tab_stop(index == tab_index)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(item_height)
            .when(vertical, |s| s.w(px(if labels { 88. } else { 40. })))
            .pl(scaled(OPTION_PADDING) + left)
            .pr(scaled(OPTION_PADDING) + right)
            .whitespace_nowrap()
            .group("segment")
            .text_color(transparent_black())
            .when(enabled, |s| {
                s.cursor_pointer()
                    .focus_visible(move |s| s.text_color(colors.secondary))
            })
            .child(
                div()
                    .absolute()
                    .left(left)
                    .right(right)
                    .top(face_inset_y)
                    .bottom(face_inset_y)
                    .child(continuous_corner_layer(
                        scaled(OPTION_RADIUS),
                        -px(FOCUS_RING),
                    ))
                    .child(
                        div()
                            .id("fill")
                            .absolute()
                            .inset_0()
                            .text_color(fill)
                            .when(enabled && !checked, |s| {
                                s.group_hover("segment", move |s| s.text_color(option_hover))
                            })
                            .child(continuous_corner_layer(scaled(OPTION_RADIUS), px(0.)))
                            .test_support(),
                    ),
            )
            .child(content)
            .when(
                enabled && checked && value != selection.requested,
                |radio| {
                    let select = select.clone();
                    radio.on_click(move |_, win, cx| select(value, win, cx))
                },
            )
            .on_change(move |_, _, win, cx| click_select(value, win, cx))
            .when(enabled, |radio| {
                radio.on_key_down(move |event: &KeyDownEvent, win, cx| {
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    let next = match event.keystroke.key.as_str() {
                        "left" if !vertical => (index + count - 1) % count,
                        "right" if !vertical => (index + 1) % count,
                        "up" if vertical => (index + count - 1) % count,
                        "down" if vertical => (index + 1) % count,
                        _ => return,
                    };
                    let (next_value, _, _, handle) = &keyboard_options[next];
                    win.focus(handle, cx);
                    keyboard_select(*next_value, win, cx);
                    cx.stop_propagation();
                })
            });
        group = group.child(radio);
    }
    group
}

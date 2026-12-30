use crate::{
    ControlSize, Icon, Palette, ScaledControlSize, continuous_corner_layer, glyph,
    superellipse::superellipse_layer,
};
use gpui_kit::{
    base::{Align, POPUP_PRIORITY, Placement, Positioner, Select, TestSupportExt},
    prelude::*,
    *,
};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
enum TriggerWidth {
    WidestOption,
    Limited { trigger: Pixels, menu: Pixels },
    SelectedValue,
    Fill,
}

enum OptionStyle<T> {
    Text,
    CheckedText,
    Icons(fn(T) -> Icon),
    LeadingIcons {
        active: bool,
        render: Box<dyn Fn(T) -> AnyElement>,
    },
}

struct MenuState {
    focus: FocusHandle,
    scroll: OptionScroll,
    bounds: Bounds<Pixels>,
    highlighted: Option<usize>,
}

enum OptionScroll {
    All(ScrollHandle),
    Virtual(UniformListScrollHandle),
}

type Choose<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
const FRAME_RADIUS: f32 = 16.;
const ARROW_SIZE: f32 = 12.;
const MARK_SIZE: f32 = 16.;
const LEADING_WIDTH: f32 = 32.;

#[derive(IntoElement)]
pub struct Dropdown<T: Copy + Eq + 'static> {
    id: ElementId,
    label: SharedString,
    options: Rc<[(T, SharedString)]>,
    selected: T,
    colors: Palette,
    disabled: bool,
    icon: Option<(Icon, bool)>,
    option_style: OptionStyle<T>,
    tooltip: bool,
    trigger_size: Option<ScaledControlSize>,
    value_font_size: Option<Pixels>,
    value_font_weight: FontWeight,
    option_font_size: Option<Pixels>,
    subdued_value: bool,
    selected_option_color: Rgba,
    trigger_width: TriggerWidth,
    virtual_width_sample: Option<SharedString>,
    choose: Choose<T>,
}

impl<T: Copy + Eq> Dropdown<T> {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        options: impl IntoIterator<Item = (T, impl Into<SharedString>)>,
        selected: T,
        colors: Palette,
        choose: impl Fn(T, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self::with_shared_options(
            id,
            label,
            options.into_iter().map(|(v, n)| (v, n.into())).collect(),
            selected,
            colors,
            choose,
        )
    }

    pub fn with_shared_options(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        options: Rc<[(T, SharedString)]>,
        selected: T,
        colors: Palette,
        choose: impl Fn(T, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            options,
            selected,
            colors,
            disabled: false,
            icon: None,
            option_style: OptionStyle::Text,
            tooltip: false,
            trigger_size: None,
            value_font_size: None,
            value_font_weight: FontWeight::BOLD,
            option_font_size: None,
            subdued_value: false,
            selected_option_color: colors.secondary,
            trigger_width: TriggerWidth::WidestOption,
            virtual_width_sample: None,
            choose: Rc::new(choose),
        }
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn icon(mut self, icon: Icon, active: bool) -> Self {
        self.icon = Some((icon, active));
        self
    }

    pub fn icon_options(mut self, icon: fn(T) -> Icon) -> Self {
        self.icon = Some((icon(self.selected), false));
        self.option_style = OptionStyle::Icons(icon);
        self
    }

    /// Text options with a trailing checkmark on the selected row.
    pub fn with_selection_mark(mut self) -> Self {
        self.icon = None;
        if !matches!(self.option_style, OptionStyle::LeadingIcons { .. }) {
            self.option_style = OptionStyle::CheckedText;
        }
        self
    }

    /// Show only the selected icon in the trigger and a leading icon on each checked-text row.
    pub fn with_leading_icons(
        mut self,
        active: bool,
        render: impl Fn(T) -> AnyElement + 'static,
    ) -> Self {
        self.icon = None;
        self.option_style = OptionStyle::LeadingIcons {
            active,
            render: Box::new(render),
        };
        self
    }

    pub fn trigger_size(mut self, size: impl Into<ScaledControlSize>) -> Self {
        self.trigger_size = Some(size.into());
        self
    }

    pub fn with_tooltip(mut self) -> Self {
        self.tooltip = true;
        self
    }

    pub fn fit_trigger_to_value(mut self) -> Self {
        self.trigger_width = TriggerWidth::SelectedValue;
        self
    }

    /// Keep short labels at their natural width, with more room in the open menu.
    pub fn width_limits(mut self, trigger: Pixels, menu: Pixels) -> Self {
        self.trigger_width = TriggerWidth::Limited { trigger, menu };
        self
    }

    pub fn fill_width(mut self) -> Self {
        self.trigger_width = TriggerWidth::Fill;
        self
    }

    pub fn virtualized(mut self, widest_label: impl Into<SharedString>) -> Self {
        self.virtual_width_sample = Some(widest_label.into());
        self
    }

    pub fn value_typography(mut self, size: Pixels, weight: FontWeight) -> Self {
        self.value_font_size = Some(size);
        self.value_font_weight = weight;
        self
    }

    pub fn subdued_value(mut self) -> Self {
        self.subdued_value = true;
        self
    }

    pub fn medium_labels(mut self, size: Pixels) -> Self {
        self.option_font_size = Some(size);
        self.value_typography(size, FontWeight::MEDIUM)
    }

    pub fn selected_option_color(mut self, color: Rgba) -> Self {
        self.selected_option_color = color;
        self
    }
}

fn layer(radius: f32, inset: f32, color: Rgba) -> Div {
    div()
        .absolute()
        .inset_0()
        .text_color(color)
        .child(continuous_corner_layer(px(radius), px(inset)))
}

fn highlight(state: &Entity<MenuState>, index: Option<usize>, cx: &mut App) {
    state.update(cx, |s, cx| {
        if s.highlighted != index {
            s.highlighted = index;
            if let Some(index) = index {
                match &s.scroll {
                    OptionScroll::All(list) => list.scroll_to_item(index),
                    OptionScroll::Virtual(list) => {
                        list.scroll_to_item(index, ScrollStrategy::Nearest)
                    }
                }
            }
            cx.notify();
        }
    });
}

impl<T: Copy + Eq> RenderOnce for Dropdown<T> {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let virtualized = self.virtual_width_sample.is_some();
        let state_id = if virtualized {
            (self.id.clone(), "virtual-options").into()
        } else {
            self.id.clone()
        };
        let state = win.use_keyed_state(state_id, cx, |win, cx| {
            let focus = cx.focus_handle();
            cx.on_blur(&focus, win, |s: &mut MenuState, _, cx| {
                if s.highlighted.take().is_some() {
                    cx.notify();
                }
            })
            .detach();
            MenuState {
                focus,
                scroll: if virtualized {
                    OptionScroll::Virtual(UniformListScrollHandle::new())
                } else {
                    OptionScroll::All(ScrollHandle::new())
                },
                bounds: Bounds::default(),
                highlighted: None,
            }
        });
        let s = state.read(cx);
        let focus = s.focus.clone();
        let bounds = s.bounds;
        let active = s
            .highlighted
            .filter(|i| !self.disabled && *i < self.options.len());
        let selected = self.options.iter().position(|(v, _)| *v == self.selected);
        let value = selected
            .map(|i| self.options[i].1.clone())
            .unwrap_or_default();
        let c = self.colors;
        let disabled = self.disabled || self.options.is_empty();
        let icon = self.icon;
        let option_style = self.option_style;
        let icon_only = matches!(option_style, OptionStyle::Icons(_));
        let leading_icons = matches!(option_style, OptionStyle::LeadingIcons { .. });
        let size = self.trigger_size.unwrap_or_else(|| {
            if icon.is_some() || leading_icons {
                ControlSize::Medium
            } else {
                ControlSize::Large
            }
            .into()
        });
        let scale = size.scale;
        let value_font_size = self.value_font_size.unwrap_or(px(12. * scale));
        let option_font_size = self.option_font_size.unwrap_or(px(12. * scale));
        let trigger_inset = px(1. + super::CONTROL_HORIZONTAL_PADDING * scale);
        let arrow_gap = px(super::LABEL_ARROW_GAP * scale);
        let checked_text = matches!(option_style, OptionStyle::CheckedText);
        let leading_width = px(LEADING_WIDTH * scale);
        let icon_trigger_width = leading_width + px(4. * scale);
        let icon_row_extra = leading_width + arrow_gap * 2. + px(MARK_SIZE * scale);
        let text_width = |name: &SharedString, size, weight| {
            let mut run = win.text_style().to_run(name.len());
            run.font.weight = weight;
            win.text_system()
                .shape_line(name.clone(), size, &[run], None)
                .width
                .ceil()
        };
        let width_for = |name: &SharedString| {
            if leading_icons {
                return text_width(name, option_font_size, FontWeight::MEDIUM)
                    + trigger_inset * 2.
                    + icon_row_extra;
            }
            let trailing_size = if checked_text { MARK_SIZE } else { ARROW_SIZE };
            text_width(name, value_font_size, self.value_font_weight)
                + trigger_inset * 2.
                + arrow_gap
                + px(trailing_size * scale)
        };
        let open = active.is_some();
        let width = if leading_icons && !open {
            // A fixed icon trigger does not need to measure closed menu labels.
            icon_trigger_width
        } else if icon_only {
            px(42. * scale)
        } else {
            self.virtual_width_sample
                .as_ref()
                .map(&width_for)
                .unwrap_or_else(|| {
                    self.options
                        .iter()
                        .map(|(_, name)| width_for(name))
                        .max()
                        .unwrap_or_else(|| width_for(&value))
                })
        };
        let trigger_height = size.base.height() * scale;
        let clipped_value = matches!(
            self.trigger_width,
            TriggerWidth::Limited { trigger, .. } if width > trigger && width_for(&value) > trigger
        );
        let trigger_width: Length = match (icon, self.trigger_width) {
            _ if leading_icons => icon_trigger_width.into(),
            (Some(_), _) => trigger_height.into(),
            (_, TriggerWidth::SelectedValue) => width_for(&value).into(),
            (_, TriggerWidth::WidestOption) => width.into(),
            (_, TriggerWidth::Limited { trigger, .. }) => width.min(trigger).into(),
            (_, TriggerWidth::Fill) => relative(1.).into(),
        };
        let toggle = {
            let state = state.clone();
            move |open: bool, win: &mut Window, cx: &mut App| {
                if open {
                    win.focus(&state.read(cx).focus.clone(), cx);
                }
                highlight(
                    &state,
                    if open {
                        Some(selected.unwrap_or(0))
                    } else {
                        None
                    },
                    cx,
                );
            }
        };
        let measure = state.clone();
        let ink = if disabled { c.disabled_text } else { c.text };
        let face = div()
            .id("trigger")
            .relative()
            .size_full()
            .flex()
            .items_center()
            .when(!disabled, |d| {
                d.cursor_pointer().on_click({
                    let toggle = toggle.clone();
                    move |_, win, cx| {
                        toggle(!open, win, cx);
                        cx.stop_propagation();
                    }
                })
            });
        let keyboard_focus = focus.is_focused(win) && win.last_input_was_keyboard();
        let trigger_icon = match &option_style {
            OptionStyle::LeadingIcons { active, render } => Some((render(self.selected), *active)),
            _ => icon.map(|(icon, active)| {
                (
                    glyph(icon, ink).size(px(16. * scale)).into_any_element(),
                    active,
                )
            }),
        };
        let face = if let Some((mark, filtered)) = trigger_icon {
            face.justify_center()
                .text_color(if open || filtered {
                    c.secondary.opacity(0.08)
                } else {
                    transparent_black().into()
                })
                .when(!disabled, |d| {
                    d.hover(move |d| d.text_color(c.secondary.opacity(0.08)))
                })
                .child(superellipse_layer(false))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .text_color(if keyboard_focus {
                            c.secondary
                        } else if icon_only {
                            c.border
                        } else {
                            transparent_black().into()
                        })
                        .child(superellipse_layer(true)),
                )
                .child(mark)
        } else {
            face.group("dropdown-trigger")
                .when(clipped_value && !open, |d| {
                    crate::with_text_tooltip(d, value.clone(), c)
                })
                .when(self.trigger_width != TriggerWidth::SelectedValue, |d| {
                    d.justify_between()
                })
                .px(trigger_inset)
                .gap(arrow_gap)
                .text_color(if !disabled && keyboard_focus {
                    c.secondary
                } else {
                    c.border
                })
                .child(continuous_corner_layer(px(FRAME_RADIUS), px(0.)))
                .child(layer(FRAME_RADIUS, 1., c.panel))
                .child(
                    div()
                        .id("value")
                        .text_color(ink)
                        .when(self.subdued_value && !disabled, |d| {
                            d.text_color(c.secondary)
                                .group_hover("dropdown-trigger", move |s| s.text_color(c.text))
                                .group_active("dropdown-trigger", move |s| s.text_color(c.text))
                        })
                        .whitespace_nowrap()
                        .when(checked_text || clipped_value, |d| d.min_w_0().truncate())
                        .font_weight(self.value_font_weight)
                        .text_size(value_font_size)
                        .child(value.clone()),
                )
                .child(
                    glyph(
                        if open {
                            Icon::ChevronUp
                        } else {
                            Icon::ChevronDown
                        },
                        ink,
                    )
                    .size(px(ARROW_SIZE * scale)),
                )
        };
        let face = face.child(
            canvas(
                move |b, _, cx| {
                    measure.update(cx, |s, cx| {
                        if s.bounds != b {
                            s.bounds = b;
                            if s.highlighted.is_some() {
                                cx.notify();
                            }
                        }
                    })
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
            .size_full(),
        );
        let options = self.options;
        if disabled {
            return Select::new(self.id)
                .disabled(true)
                .accessibility_label(self.label)
                .accessibility_value(value)
                .when(checked_text, |d| d.flex_initial().min_w_0())
                .w(trigger_width)
                .h(trigger_height)
                .child(face)
                .into_any_element();
        }
        let choose = {
            let state = state.clone();
            let options = options.clone();
            move |i: usize, win: &mut Window, cx: &mut App| {
                highlight(&state, None, cx);
                win.focus(&state.read(cx).focus.clone(), cx);
                (self.choose)(options[i].0, win, cx);
            }
        };
        let mut root = div()
            .id(self.id)
            .test_support()
            .role(Role::ComboBox)
            .aria_label(self.label.clone())
            .aria_value(value)
            .aria_expanded(open)
            .when(self.tooltip && !open, |d| {
                crate::with_text_tooltip(d, self.label.clone(), c)
            })
            .track_focus(&focus.tab_stop(true))
            .on_a11y_action(AccessibleAction::Expand, {
                let toggle = toggle.clone();
                move |_, win, cx| toggle(true, win, cx)
            })
            .on_a11y_action(AccessibleAction::Collapse, {
                let toggle = toggle.clone();
                move |_, win, cx| toggle(false, win, cx)
            })
            .on_a11y_action(AccessibleAction::Click, {
                let toggle = toggle.clone();
                move |_, win, cx| toggle(!open, win, cx)
            })
            .relative()
            .flex_none()
            .when(checked_text, |d| d.flex_initial().min_w_0())
            .w(trigger_width)
            .h(trigger_height)
            .on_key_down({
                let state = state.clone();
                let choose = choose.clone();
                let toggle = toggle.clone();
                let count = options.len();
                move |e, win, cx| {
                    if e.keystroke.modifiers.modified() {
                        return;
                    }
                    match (e.keystroke.key.as_str(), active) {
                        ("enter" | "space" | "down" | "up", None) => toggle(true, win, cx),
                        ("enter" | "space", Some(i)) => choose(i, win, cx),
                        ("up", Some(i)) => highlight(&state, Some((i + count - 1) % count), cx),
                        ("down", Some(i)) => highlight(&state, Some((i + 1) % count), cx),
                        ("home", Some(_)) => highlight(&state, Some(0), cx),
                        ("end", Some(_)) => highlight(&state, Some(count - 1), cx),
                        ("escape", Some(_)) => highlight(&state, None, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }
            })
            .child(face);
        if let Some(i) = active
            && icon_only
            && keyboard_focus
        {
            let hint = options[i].1.clone();
            root = root.child(
                deferred(
                    Positioner::side(bounds)
                        .placement(Placement::Left)
                        .offset(px(8. * scale))
                        .margin(px(4. * scale))
                        .child(
                            crate::tooltip_surface(c, scale)
                                .id("option-hint")
                                .test_support()
                                .role(Role::Tooltip)
                                .aria_label(hint.clone())
                                .child(hint),
                        ),
                )
                .with_priority(POPUP_PRIORITY),
            );
        }
        if let Some(active) = active {
            let margin = px(8. * scale);
            let inset = px(1. + 4. * scale);
            let row_padding = px(8. * scale);
            let viewport = win.viewport_size();
            let mut menu_width = match self.trigger_width {
                _ if checked_text => bounds.size.width,
                TriggerWidth::Fill => width.max(bounds.size.width),
                TriggerWidth::Limited { menu, .. } => width.min(menu),
                _ => width,
            };
            if leading_icons || crate::MainLayout::for_window(win).maximized {
                menu_width = menu_width.min((viewport.width - margin * 2.).max(px(0.)));
            }
            let clipped_options = (menu_width < width && !icon_only && !checked_text).then(|| {
                let mut available = menu_width - (inset + row_padding) * 2.;
                if leading_icons {
                    available -= icon_row_extra;
                }
                options
                    .iter()
                    .map(|(_, name)| {
                        text_width(name, option_font_size, FontWeight::MEDIUM) > available
                    })
                    .collect::<Vec<_>>()
            });
            let menu = div()
                .id("options")
                .test_support()
                .role(Role::ListBox)
                .aria_label(self.label)
                .relative()
                .w(menu_width)
                .flex()
                .flex_col()
                .p(inset)
                .occlude()
                .child(layer(FRAME_RADIUS, 0., c.border))
                .child(layer(FRAME_RADIUS, 1., c.panel))
                .on_mouse_down_out({
                    let state = state.clone();
                    move |e, _, cx| {
                        if !state.read(cx).bounds.contains(&e.position) {
                            highlight(&state, None, cx);
                        }
                    }
                });
            let selected_fill = c.panel.blend(c.secondary.opacity(0.055));
            let hover_fill = c.panel.blend(c.secondary.opacity(0.03));
            let selected_ink = self.selected_option_color;
            let row_height = if matches!(option_style, OptionStyle::Text) {
                28.
            } else {
                32.
            } * scale;
            let count = options.len();
            let render_row = move |i: usize| {
                let name = &options[i].1;
                let is_selected = selected == Some(i);
                let pick = choose.clone();
                div()
                    .id(("option", i))
                    .test_support()
                    .group("dropdown-option")
                    .role(Role::ListBoxOption)
                    .aria_label(name.clone())
                    .aria_selected(is_selected)
                    .when(i == active, |d| d.aria_active_descendant())
                    .relative()
                    .flex_none()
                    .h(px(row_height))
                    .px(row_padding)
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_color(if is_selected {
                        selected_fill
                    } else if i == active {
                        hover_fill
                    } else {
                        c.panel
                    })
                    .when(!is_selected, |d| d.hover(move |d| d.text_color(hover_fill)))
                    .when(
                        clipped_options.as_ref().is_some_and(|flags| flags[i]),
                        |row| crate::with_text_tooltip(row, name.clone(), c),
                    )
                    .child(continuous_corner_layer(px(12.), px(0.)))
                    .map(|row| match &option_style {
                        OptionStyle::LeadingIcons { render, .. } => row.child(
                            div()
                                .w(leading_width)
                                .flex_none()
                                .flex()
                                .justify_center()
                                .items_center()
                                .child(render(options[i].0)),
                        ),
                        _ => row,
                    })
                    .map(|row| match &option_style {
                        OptionStyle::CheckedText | OptionStyle::LeadingIcons { .. } => row
                            .gap(arrow_gap)
                            .child(
                                div()
                                    .id("option-label")
                                    .test_support()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(c.text)
                                    .text_size(option_font_size)
                                    .when(is_selected, |d| d.font_weight(FontWeight::MEDIUM))
                                    .child(name.clone()),
                            )
                            .when(is_selected, |d| {
                                d.child(
                                    glyph(Icon::Check, c.secondary)
                                        .size(px(MARK_SIZE * scale))
                                        .id("option-check")
                                        .test_support(),
                                )
                            }),
                        OptionStyle::Icons(icon) => {
                            let row = row
                                .justify_center()
                                .child(glyph(icon(options[i].0), c.text).size(px(16. * scale)));
                            crate::with_text_tooltip(row, name.clone(), c)
                        }
                        OptionStyle::Text => row.child(
                            div()
                                .text_color(if is_selected {
                                    selected_ink
                                } else {
                                    c.secondary
                                })
                                .group_hover("dropdown-option", move |s| s.text_color(selected_ink))
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(option_font_size)
                                .whitespace_nowrap()
                                .when(clipped_options.is_some(), |d| d.min_w_0().truncate())
                                .child(name.clone()),
                        ),
                    })
                    .on_mouse_down(MouseButton::Left, |_, win, _| win.prevent_default())
                    .on_a11y_action(AccessibleAction::Click, {
                        let pick = pick.clone();
                        move |_, win, cx| pick(i, win, cx)
                    })
                    .on_click(move |_, win, cx| {
                        pick(i, win, cx);
                        cx.stop_propagation();
                    })
            };
            let height = px(row_height * count.min(7) as f32)
                .min((viewport.height - (margin + inset) * 2.).max(px(0.)));
            let list = match &state.read(cx).scroll {
                OptionScroll::All(scroll) => div()
                    .id("option-scroll")
                    .flex()
                    .flex_col()
                    .max_h(height)
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .children((0..count).map(render_row))
                    .into_any_element(),
                OptionScroll::Virtual(scroll) => {
                    uniform_list("option-scroll", count, move |range, _, _| {
                        range.map(&render_row).collect()
                    })
                    .w_full()
                    .h(height)
                    .track_scroll(scroll)
                    .into_any_element()
                }
            };
            root = root.child(
                deferred(
                    Positioner::side(bounds)
                        .placement(Placement::Bottom)
                        .align(if icon_only || leading_icons {
                            Align::Center
                        } else if checked_text
                            || icon.is_some()
                            || self.trigger_width == TriggerWidth::SelectedValue
                        {
                            Align::End
                        } else {
                            Align::Start
                        })
                        .offset(px(4. * scale))
                        .margin(margin)
                        .occlude()
                        .child(menu.child(list)),
                )
                .with_priority(POPUP_PRIORITY),
            );
        }
        root.into_any_element()
    }
}

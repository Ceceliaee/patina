use crate::{
    Palette,
    layout::{axis_label_width, chart_axis_labels},
};
use gpui_kit::{
    base::{Align, Button, POPUP_PRIORITY, Placement, Positioner, TestSupportExt},
    prelude::*,
    *,
};
use std::{cell::Cell, rc::Rc};

pub const HEATMAP_CELL_SIZE: f32 = 12.;
pub const HEATMAP_CELL_GAP: f32 = 4.;
mod paint;

struct GridState {
    bounds: Box<[Cell<Bounds<Pixels>>]>,
    hovered: Cell<Option<usize>>,
    focused: Cell<Option<usize>>,
    dismissed: Cell<bool>,
    tab_stop: Rc<Cell<usize>>,
}

impl GridState {
    fn new(slots: usize, tab_stop: Rc<Cell<usize>>) -> Self {
        Self {
            bounds: (0..slots).map(|_| Cell::default()).collect(),
            hovered: Cell::new(None),
            focused: Cell::new(None),
            dismissed: Cell::new(false),
            tab_stop,
        }
    }
}

/// An activity sample, not a general-purpose icon button.
pub struct HeatmapCell {
    pub focus: FocusHandle,
    pub id: SharedString,
    pub label: String,
    pub description: String,
    pub intensity: f32,
    pub enabled: bool,
    pub future: bool,
    pub colors: Palette,
    pub activate: Option<Activate>,
}

type Activate = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;
type Navigate = Rc<dyn Fn(usize, &KeyDownEvent, &mut Window, &mut App) -> bool>;

impl HeatmapCell {
    fn button(self, index: usize, state: &Rc<GridState>, navigate: Navigate) -> Button {
        let c = self.colors;
        let active = self.enabled
            && (state.hovered.get() == Some(index)
                || (state.focused.get() == Some(index) && !state.dismissed.get()));
        let fill = if self.future {
            c.panel.blend(c.canvas.opacity(0.35))
        } else if self.intensity > 0. {
            c.panel.blend(c.accent.opacity(self.intensity))
        } else {
            c.canvas
        };
        let border = if self.future {
            c.panel.blend(c.border.opacity(0.4))
        } else if active {
            c.border.blend(c.secondary.opacity(0.2))
        } else if self.intensity == 0. {
            c.border
        } else {
            fill
        };
        let measure = state.clone();
        let hover = state.clone();
        let keys = state.clone();
        let activate = self.activate;
        let mut cell = Button::new(self.id.clone())
            .accessibility_id(self.id)
            .accessibility_label(self.label)
            .aria_description(self.description.clone())
            .disabled(!self.enabled)
            .track_focus(&self.focus)
            .tab_stop(state.tab_stop.get() == index)
            .absolute()
            .inset_0()
            .size_full()
            .flex_none()
            .p_0()
            .text_color(transparent_black())
            .when(self.enabled, |s| s.cursor_pointer())
            .child(
                canvas(
                    move |bounds, _, _| measure.bounds[index].set(bounds),
                    move |bounds, (), window, cx| {
                        paint::cell(bounds, border, fill, window, cx);
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .on_hover(move |over, win, _| {
                if *over {
                    hover.hovered.set(Some(index));
                } else if hover.hovered.get() == Some(index) {
                    hover.hovered.set(None);
                } else {
                    return;
                }
                win.refresh();
            })
            .on_key_down(move |e, win, cx| {
                if navigate(index, e, win, cx) {
                    cx.stop_propagation();
                }
                if e.keystroke.key == "escape" {
                    if keys.hovered.get() == Some(index) {
                        keys.hovered.set(None);
                    }
                    keys.dismissed.set(true);
                    win.refresh();
                    cx.stop_propagation();
                }
            })
            .on_click(move |e, win, cx| {
                if (e.is_keyboard() || e.click_count() == 2)
                    && let Some(action) = &activate
                {
                    action(win, cx);
                }
            });
        if active {
            cell = cell.child(
                deferred(
                    Positioner::side(state.bounds[index].get())
                        .placement(Placement::Top)
                        .align(Align::Center)
                        .offset(px(8.))
                        .margin(px(8.))
                        .child(
                            crate::tooltip_surface(c)
                                .id("heatmap-tooltip")
                                .test_support()
                                .role(Role::Tooltip)
                                .aria_label(self.description.clone())
                                .text_size(px(12.))
                                .text_color(c.text)
                                .child(self.description),
                        ),
                )
                .with_priority(POPUP_PRIORITY),
            );
        }
        cell
    }
}

/// Month and weekday captions are localized by the feature owning the dates.
pub fn heatmap_layout(
    id: impl Into<ElementId>,
    months: Vec<String>,
    weekdays: [String; 7],
    columns: Vec<Vec<Option<HeatmapCell>>>,
    tab_stop: Rc<Cell<usize>>,
    navigate: Navigate,
    c: Palette,
) -> impl IntoElement {
    HeatmapLayout {
        id: id.into(),
        months,
        weekdays,
        columns,
        tab_stop,
        navigate,
        colors: c,
    }
}

#[derive(IntoElement)]
struct HeatmapLayout {
    id: ElementId,
    months: Vec<String>,
    weekdays: [String; 7],
    columns: Vec<Vec<Option<HeatmapCell>>>,
    tab_stop: Rc<Cell<usize>>,
    navigate: Navigate,
    colors: Palette,
}

impl RenderOnce for HeatmapLayout {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            months,
            weekdays,
            columns,
            tab_stop,
            navigate,
            colors: c,
        } = self;
        let slots = columns.len() * 7;
        let grid = win.use_keyed_state(id.clone(), cx, |_, _| {
            Rc::new(GridState::new(slots, tab_stop.clone()))
        });
        if !Rc::ptr_eq(&grid.read(cx).tab_stop, &tab_stop) {
            grid.update(cx, |state, _| {
                *state = Rc::new(GridState::new(slots, tab_stop))
            });
        }
        let state = grid.read(cx).clone();
        let focused = columns.iter().enumerate().find_map(|(week, days)| {
            days.iter()
                .position(|cell| cell.as_ref().is_some_and(|c| c.focus.is_focused(win)))
                .map(|day| week * 7 + day)
        });
        if state.focused.replace(focused) != focused {
            state.dismissed.set(false);
            if let Some(index) = focused {
                state.tab_stop.set(index);
            }
        }
        let weekday_width = weekdays
            .iter()
            .step_by(2)
            .map(|label| axis_label_width(label, win))
            .fold(0_f32, f32::max)
            .ceil();
        let slot = || {
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .max_w(px(HEATMAP_CELL_SIZE))
        };
        let track = || {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .justify_between()
                .items_start()
                .gap(px(HEATMAP_CELL_GAP))
                .pr(px(4.))
        };
        let row = || div().flex().w_full().gap(px(8.)).items_center();
        let weekday = || div().relative().w(px(weekday_width)).flex_none();
        let month_row = row()
            .child(weekday())
            .child(track().children(months.into_iter().map(|month| {
                slot().h(px(16.)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .whitespace_nowrap()
                        .child(month),
                )
            })));
        let mut columns: Vec<_> = columns.into_iter().map(Vec::into_iter).collect();
        let mut grid = div().flex().flex_col().gap(px(HEATMAP_CELL_GAP));
        for (index, label) in weekdays.into_iter().enumerate() {
            let day_label = weekday().when(index % 2 == 0, |axis| {
                axis.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(-8.))
                        .line_height(px(16.))
                        .whitespace_nowrap()
                        .child(label),
                )
            });
            let cells = columns.iter_mut().enumerate().map(|(week_index, week)| {
                slot().aspect_square().children(
                    week.next()
                        .flatten()
                        .map(|cell| cell.button(week_index * 7 + index, &state, navigate.clone())),
                )
            });
            grid = grid.child(row().child(day_label).child(track().children(cells)));
        }
        chart_axis_labels(c)
            .id(id)
            .w_full()
            .min_w_0()
            .flex_col()
            .gap(px(8.))
            .child(month_row)
            .child(grid)
    }
}

use crate::{
    Palette,
    layout::{scaled_axis_label_width, scaled_chart_axis_labels},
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
    fn button(self, index: usize, state: &Rc<GridState>, navigate: Navigate, scale: f32) -> Button {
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
                        .offset(px(8. * scale))
                        .margin(px(8. * scale))
                        .child(
                            crate::tooltip_surface(c, scale)
                                .id("heatmap-tooltip")
                                .test_support()
                                .role(Role::Tooltip)
                                .aria_label(self.description.clone())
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
) -> HeatmapLayout {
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
pub struct HeatmapLayout {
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
        self.grid(1., None, win, cx)
    }
}

fn fitted_cell(width: f32, height: f32, weeks: usize, scale: f32) -> (f32, f32) {
    let pitch = (width / weeks.max(1) as f32).min(height / 7.).max(0.);
    let gap = (pitch * 0.2).min(HEATMAP_CELL_GAP * scale);
    ((pitch - gap).min(20. * scale), gap)
}

impl HeatmapLayout {
    /// Use the current frame's remaining space after the card header and controls.
    pub fn fit(self, scale: f32) -> impl IntoElement {
        container_query(move |size, win, cx| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(self.grid(scale, Some(size), win, cx))
        })
    }

    fn grid(
        self,
        scale: f32,
        size: Option<Size<Pixels>>,
        win: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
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
            .map(|label| scaled_axis_label_width(label, scale, win))
            .fold(0_f32, f32::max)
            .ceil();
        let weeks = columns.len();
        let label_gap = 8. * scale;
        let month_height = 16. * scale;
        let end_inset = 4. * scale;
        let axes = weekday_width + label_gap + end_inset;
        let (cell_size, gap) = size.map_or((HEATMAP_CELL_SIZE, HEATMAP_CELL_GAP), |size| {
            fitted_cell(
                f32::from(size.width) - axes,
                f32::from(size.height) - month_height - label_gap,
                weeks,
                scale,
            )
        });
        let slot = || div().relative().flex_1().min_w_0().max_w(px(cell_size));
        let track = || {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .justify_between()
                .items_start()
                .gap(px(gap))
                .pr(px(end_inset))
        };
        let row = || div().flex().w_full().gap(px(label_gap)).items_center();
        let weekday = || div().relative().w(px(weekday_width)).flex_none();
        let month_row =
            row()
                .child(weekday())
                .child(
                    track().children(months.into_iter().enumerate().map(|(i, month)| {
                        let last = size.is_some() && i + 1 == weeks;
                        slot().h(px(month_height)).child(
                            div()
                                .absolute()
                                .when(last, |d| d.right_0())
                                .when(!last, |d| d.left_0())
                                .top_0()
                                .whitespace_nowrap()
                                .child(month),
                        )
                    })),
                );
        let mut columns: Vec<_> = columns.into_iter().map(Vec::into_iter).collect();
        let mut grid = div().flex().flex_col().gap(px(gap));
        for (index, label) in weekdays.into_iter().enumerate() {
            let day_label = weekday().when(index % 2 == 0, |axis| {
                axis.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(-month_height / 2.))
                        .line_height(px(month_height))
                        .whitespace_nowrap()
                        .child(label),
                )
            });
            let cells = columns.iter_mut().enumerate().map(|(week_index, week)| {
                slot()
                    .aspect_square()
                    .children(week.next().flatten().map(|cell| {
                        cell.button(week_index * 7 + index, &state, navigate.clone(), scale)
                    }))
            });
            grid = grid.child(row().child(day_label).child(track().children(cells)));
        }
        scaled_chart_axis_labels(c, scale)
            .id(id)
            .w_full()
            .when(size.is_some(), |grid| {
                grid.w(px(axes
                    + cell_size * weeks as f32
                    + gap * weeks.saturating_sub(1) as f32))
            })
            .min_w_0()
            .flex_col()
            .gap(px(label_gap))
            .child(month_row)
            .child(grid)
    }
}

#[cfg(test)]
mod tests {
    use super::fitted_cell;

    #[test]
    fn fitted_years_keep_all_seven_rows_and_cap_the_square_size() {
        for (width, height, scale) in [
            (540., 76., 1.),
            (1072., 112., 1.),
            (1710., 225., 1.25),
            (3200., 700., 1.25),
        ] {
            for weeks in [53, 54] {
                let (cell, gap) = fitted_cell(width, height, weeks, scale);
                assert!(cell > 0. && cell <= 20. * scale);
                assert!(cell * 7. + gap * 6. <= height);
                assert!(cell * weeks as f32 + gap * (weeks - 1) as f32 <= width);
            }
        }
    }
}

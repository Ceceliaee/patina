use crate::Palette;
use gpui_kit::{
    base::{
        Button, SignedDuration, TestSupportExt, Transition, TransitionState,
        animation::ease_in_out_cubic,
    },
    prelude::*,
    *,
};
use std::time::{Duration, Instant};

const GUTTER: f32 = crate::CONTENT_INSET;
const THUMB_END_INSET: f32 = 6.;
const HIDE_DELAY: Duration = Duration::from_millis(700);
const FADE_DURATION: Duration = Duration::from_millis(300);

/// Place beside the tracked viewport, after it in layout order, at the same height.
#[derive(IntoElement)]
pub struct VerticalScrollbar {
    pub id: &'static str,
    pub scroll: ScrollHandle,
    /// UI scale for the gutter and thumb. The caller supplies the actual row step.
    pub scale: f32,
    pub step: Pixels,
    pub label: SharedString,
    pub up_label: SharedString,
    pub down_label: SharedString,
    pub colors: Palette,
    /// Use the system preference when no override is supplied.
    pub auto_hide: Option<bool>,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Geometry {
    top: Pixels,
    height: Pixels,
    scale: f32,
    max: Pixels,
    position: Pixels,
}

impl Geometry {
    fn read(scroll: &ScrollHandle, top: Pixels, height: Pixels, scale: f32) -> Self {
        Self {
            top,
            height,
            scale,
            max: scroll.max_offset().y,
            position: scroll_position(scroll),
        }
    }

    fn inset(self) -> Pixels {
        px(THUMB_END_INSET * self.scale)
    }

    fn thumb(self) -> (Pixels, Pixels) {
        let rail = (self.height - self.inset() * 2.).max(px(0.));
        let length = (rail * (self.height / (self.height + self.max)))
            .max(px(28. * self.scale))
            .min(rail);
        (length, rail - length)
    }

    fn thumb_top(self) -> Pixels {
        let (_, travel) = self.thumb();
        self.top + self.inset() + travel * (self.position / self.max)
    }

    fn drag_to(self, y: Pixels, grab: Pixels, scroll: &ScrollHandle, win: &mut Window) {
        let (_, travel) = self.thumb();
        if travel > px(0.) {
            let top = y - self.top - self.inset() - grab;
            set_position(scroll, self.max * (top / travel), win);
        }
    }
}

enum Visibility {
    Hidden,
    Pinned,
    AutoHide { fade_at: Instant, _wake: Task<()> },
}

struct State {
    focus: FocusHandle,
    system_auto_hide: bool,
    geometry: Geometry,
    hovered: bool,
    grab: Option<Pixels>,
    visibility: Visibility,
    fade: TransitionState<f32>,
}

impl State {
    fn new(win: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        cx.on_focus(&focus, win, |_, _, cx| cx.notify()).detach();
        cx.on_blur(&focus, win, |_, _, cx| cx.notify()).detach();
        cx.observe_window_activation(win, |s, win, cx| {
            if win.is_window_active() {
                let auto_hide = cx.should_auto_hide_scrollbars();
                if auto_hide != s.system_auto_hide {
                    s.system_auto_hide = auto_hide;
                    cx.notify();
                }
            } else {
                s.grab = None;
                s.hovered = false;
                cx.notify();
            }
        })
        .detach();
        Self {
            focus,
            system_auto_hide: cx.should_auto_hide_scrollbars(),
            geometry: Geometry::default(),
            hovered: false,
            grab: None,
            visibility: Visibility::Hidden,
            fade: TransitionState::default(),
        }
    }

    fn schedule_hide(&mut self, cx: &mut Context<Self>) {
        let executor = cx.background_executor();
        let fade_at = executor.now() + HIDE_DELAY;
        let timer = executor.timer(HIDE_DELAY);
        self.visibility = Visibility::AutoHide {
            fade_at,
            _wake: cx.spawn(async move |state, cx| {
                timer.await;
                let _ = state.update(cx, |_, cx| cx.notify());
            }),
        };
    }

    fn opacity(
        &mut self,
        auto_hide: bool,
        position: Pixels,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<f32> {
        let pinned = !auto_hide
            || self.hovered
            || self.grab.is_some()
            || (self.focus.contains_focused(win, cx) && win.last_input_was_keyboard());
        if pinned {
            self.visibility = Visibility::Pinned;
        } else if matches!(self.visibility, Visibility::Pinned) {
            self.schedule_hide(cx);
        }
        let duration = if auto_hide {
            FADE_DURATION
        } else {
            Duration::ZERO
        };
        let mut policy = Transition::new(duration).ease(ease_in_out_cubic);
        let mut show = pinned || self.geometry.position != position;
        if !show && let Visibility::AutoHide { fade_at, .. } = self.visibility {
            if let Some(elapsed) = cx
                .background_executor()
                .now()
                .checked_duration_since(fade_at)
            {
                // A late frame samples the fade from the end of the hold.
                policy = policy.delay(SignedDuration::negative(elapsed));
                if elapsed >= FADE_DURATION || cx.reduce_motion() {
                    self.visibility = Visibility::Hidden;
                }
            } else {
                show = true;
            }
        }
        let opacity = self.fade.sample(f32::from(show), policy, win, cx).value;
        (show || opacity > 0.).then_some(opacity)
    }

    fn measured(&mut self, next: Geometry, auto_hide: bool, cx: &mut Context<Self>) {
        if next == self.geometry {
            return;
        }
        if next.max <= px(0.) {
            self.grab = None;
            self.hovered = false;
            self.visibility = Visibility::Hidden;
            self.fade = TransitionState::default();
        } else if auto_hide
            && self.geometry.position != next.position
            && !matches!(self.visibility, Visibility::Pinned)
        {
            self.schedule_hide(cx);
        }
        self.geometry = next;
        cx.notify();
    }
}

fn scroll_position(scroll: &ScrollHandle) -> Pixels {
    // Wheel input can update the offset before layout clamps it to the viewport.
    (-scroll.offset().y).clamp(px(0.), scroll.max_offset().y)
}

fn set_position(scroll: &ScrollHandle, position: Pixels, win: &mut Window) {
    let y = -position.clamp(px(0.), scroll.max_offset().y);
    if scroll.offset().y != y {
        scroll.set_offset(point(scroll.offset().x, y));
        win.refresh();
    }
}

fn step_by(scroll: &ScrollHandle, amount: Pixels, win: &mut Window) {
    set_position(scroll, scroll_position(scroll) + amount, win);
}

fn arrow_path(canvas: Bounds<Pixels>, up: bool, scale: f32, dpi: f32) -> Option<Path<Pixels>> {
    let inward = if up { 1. } else { -1. };
    // Move the centered chevron by whole device pixels to preserve its antialiasing.
    let tip_inset = canvas.size.height * 0.5 - px((1.25 + std::f32::consts::FRAC_1_SQRT_2) * scale);
    let shift = (tip_inset * dpi).floor() / dpi;
    let center = canvas.center() - point(px(0.), shift * inward);
    let arm_y = px(1.25 * inward * scale);
    let mut path = PathBuilder::stroke(px(scale));
    path.move_to(center + point(px(-2.5 * scale), arm_y));
    path.line_to(center - point(px(0.), arm_y));
    path.line_to(center + point(px(2.5 * scale), arm_y));
    path.build().ok()
}

impl VerticalScrollbar {
    fn arrow(&self, up: bool, disabled: bool) -> Button {
        let id = if up { "scrollbar-up" } else { "scrollbar-down" };
        let label = if up { &self.up_label } else { &self.down_label };
        let step = if up { -self.step } else { self.step };
        let scroll = self.scroll.clone();
        let c = self.colors;
        let scale = self.scale;
        Button::new(id)
            .accessibility_label(label.clone())
            .tab_stop(false)
            .disabled(disabled)
            .size(px(GUTTER * scale))
            .flex_none()
            .when_else(up, |b| b.items_start(), |b| b.items_end())
            .text_color(if disabled {
                c.scrollbar_thumb.opacity(0.45)
            } else {
                c.scrollbar_thumb
            })
            .when(!disabled, |b| {
                b.hover(move |s| s.text_color(c.scrollbar_dragged))
            })
            .on_click(move |_, win, _| step_by(&scroll, step, win))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), win, _| {
                        if let Some(path) = arrow_path(bounds, up, scale, win.scale_factor()) {
                            win.paint_path(path, win.text_style().color);
                        }
                    },
                )
                .size(px(6. * scale)),
            )
    }

    fn observer(&self, state: Entity<State>, auto_hide: bool) -> Canvas<()> {
        let scroll = self.scroll.clone();
        let drag_scroll = self.scroll.clone();
        let measure = state.clone();
        let scale = self.scale;
        canvas(
            move |bounds, _, cx| {
                let next = Geometry::read(&scroll, bounds.top(), bounds.size.height, scale);
                // Layout can change the range or clamp the offset after render.
                if measure.read(cx).geometry != next {
                    cx.defer(move |cx| measure.update(cx, |s, cx| s.measured(next, auto_hide, cx)));
                }
            },
            move |bounds, (), win, _| {
                // Keep the thumb under the pointer when a drag leaves the gutter.
                let moving = state.clone();
                let release_scroll = drag_scroll.clone();
                win.on_mouse_event(move |e: &MouseMoveEvent, phase, win, cx| {
                    let s = moving.read(cx);
                    if phase.capture()
                        && let Some(grab) = s.grab
                    {
                        if e.pressed_button != Some(MouseButton::Left) {
                            moving.update(cx, |s, cx| {
                                s.grab = None;
                                cx.notify();
                            });
                            return;
                        }
                        s.geometry.drag_to(e.position.y, grab, &drag_scroll, win);
                        cx.stop_propagation();
                    }
                });
                win.on_mouse_event(move |e: &MouseUpEvent, phase, win, cx| {
                    if phase.capture()
                        && e.button == MouseButton::Left
                        && let Some(grab) = state.read(cx).grab
                    {
                        state.update(cx, |s, cx| {
                            s.geometry.drag_to(e.position.y, grab, &release_scroll, win);
                            s.grab = None;
                            s.hovered &= bounds.contains(&e.position);
                            cx.notify();
                        });
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

impl RenderOnce for VerticalScrollbar {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state(self.id, cx, State::new);
        let s = state.read(cx);
        let auto_hide = self.auto_hide.unwrap_or(s.system_auto_hide);
        let g = Geometry::read(&self.scroll, s.geometry.top, s.geometry.height, self.scale);
        let side = px(GUTTER * self.scale);
        let mut gutter = div()
            .id(self.id)
            .test_support()
            .relative()
            .w(side)
            .h_full()
            .flex_none()
            .child(self.observer(state.clone(), auto_hide));
        if g.max <= px(0.) || g.height <= side * 2. {
            return gutter;
        }
        let focus = s.focus.clone();
        let colors = self.colors;
        let thumb_color = if s.grab.is_some() {
            colors.scrollbar_dragged
        } else {
            colors.scrollbar_thumb
        };
        let opacity = state.update(cx, |s, cx| s.opacity(auto_hide, g.position, win, cx));
        let step = self.step;
        let scroll = self.scroll.clone();
        let wheel = self.scroll.clone();
        let hovering = state.clone();
        gutter = gutter
            .flex()
            .flex_col()
            .track_focus(&focus)
            .role(Role::ScrollBar)
            .aria_label(self.label.clone())
            .aria_orientation(Orientation::Vertical)
            .aria_min_numeric_value(0.)
            .aria_numeric_value(f32::from(g.position).into())
            .aria_max_numeric_value(f32::from(g.max).into())
            .aria_numeric_value_step(f32::from(step).into())
            .focus_visible(move |s| {
                s.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), colors.secondary.into()).spread_radius(px(1.)),
                ])
            })
            .on_hover(move |over, _, cx| {
                hovering.update(cx, |s, cx| {
                    s.hovered = *over;
                    cx.notify();
                })
            })
            .on_scroll(move |event, win, cx| {
                step_by(&wheel, -event.delta.pixel_delta(win.line_height()).y, win);
                cx.stop_propagation();
            })
            .on_key_down(move |event, win, cx| {
                let position = scroll_position(&scroll);
                let next = match event.keystroke.key.as_str() {
                    "up" => position - step,
                    "down" => position + step,
                    "pageup" => position - g.height,
                    "pagedown" => position + g.height,
                    "home" => px(0.),
                    "end" => g.max,
                    _ => return,
                };
                set_position(&scroll, next, win);
                cx.stop_propagation();
            });
        for (action, delta) in [
            (AccessibleAction::Increment, step),
            (AccessibleAction::Decrement, -step),
        ] {
            let scroll = self.scroll.clone();
            gutter = gutter.on_a11y_action(action, move |_, win, _| step_by(&scroll, delta, win));
        }
        let Some(opacity) = opacity else {
            return gutter;
        };
        let scroll = self.scroll.clone();
        let thumb_top = g.thumb_top();
        let (length, _) = g.thumb();
        let start_drag = move |event: &MouseDownEvent, win: &mut Window, cx: &mut App| {
            state.update(cx, |s, cx| {
                s.grab = Some((event.position.y - thumb_top).clamp(px(0.), length));
                cx.notify();
            });
            win.prevent_default();
            cx.stop_propagation();
        };
        let thumb = div()
            .absolute()
            .top(thumb_top - g.top)
            .w_full()
            .h(length)
            .flex()
            .justify_center()
            .child(
                div()
                    .id("scrollbar-thumb")
                    .test_support()
                    .w(px(4. * self.scale))
                    .h_full()
                    .rounded_full()
                    .bg(thumb_color)
                    .on_mouse_down(MouseButton::Left, start_drag.clone()),
            );
        let lane = div()
            .id("scrollbar-lane")
            .flex_1()
            .w_full()
            .min_h_0()
            .on_mouse_down(MouseButton::Left, move |event, win, cx| {
                let y = event.position.y;
                if y >= thumb_top && y <= thumb_top + length {
                    return start_drag(event, win, cx);
                }
                step_by(
                    &scroll,
                    if y < thumb_top { -g.height } else { g.height },
                    win,
                );
                win.prevent_default();
                cx.stop_propagation();
            });
        gutter
            .opacity(opacity)
            .child(self.arrow(true, g.position <= px(0.)))
            .child(lane)
            .child(self.arrow(false, g.position >= g.max))
            .child(thumb)
    }
}

#[cfg(test)]
mod tests {
    use super::{Geometry, arrow_path};
    use gpui_kit::{Bounds, PathBuilder, point, px, size};

    #[test]
    fn minimum_thumb_keeps_equal_insets_at_both_scroll_limits() {
        for scale in [1., 1.125, 1.25] {
            let mut geometry = Geometry {
                top: px(40.),
                height: px(200.),
                scale,
                max: px(5000.),
                position: px(0.),
            };
            let (length, _) = geometry.thumb();
            assert_eq!(length, px(28. * scale));
            assert_eq!(geometry.thumb_top(), geometry.top + px(6. * scale));
            geometry.position = geometry.max;
            assert_eq!(
                geometry.thumb_top() + length,
                geometry.top + geometry.height - px(6. * scale)
            );
        }
    }

    #[test]
    fn edge_arrows_keep_the_centered_chevrons_pixel_alignment() {
        for (scale, device_side) in [(1., 6.), (1.25, 7.), (1.5, 9.)] {
            let side = px(device_side) / scale;
            let canvas = Bounds::new(point(px(20.), px(30.)) / scale, size(side, side));
            for up in [true, false] {
                let center = canvas.center();
                let y = if up { px(1.25) } else { px(-1.25) };
                let mut reference = PathBuilder::stroke(px(1.));
                reference.move_to(center + point(px(-2.5), y));
                reference.line_to(center - point(px(0.), y));
                reference.line_to(center + point(px(2.5), y));
                let original = reference.build().unwrap();
                let arrow = arrow_path(canvas, up, 1., scale).unwrap();
                let margin = if up {
                    arrow.bounds.top() - canvas.top()
                } else {
                    canvas.bottom() - arrow.bounds.bottom()
                } * scale;
                assert!((px(0.)..px(1.)).contains(&margin));
                let dy = (arrow.bounds.top() - original.bounds.top()) * scale;
                assert!((dy - dy.round()).abs() < px(0.001));
                assert_eq!(arrow.vertices.len(), original.vertices.len());
                for (actual, old) in arrow.vertices.iter().zip(&original.vertices) {
                    let shift = (actual.xy_position - old.xy_position) * scale;
                    assert!(shift.x.abs() < px(0.001));
                    assert!((shift.y - dy).abs() < px(0.001));
                }
            }
        }
    }
}

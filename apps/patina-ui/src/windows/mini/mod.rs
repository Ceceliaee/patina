mod activity;
mod appearance;
mod drag;
#[cfg(all(test, feature = "native-tests", feature = "test-support"))]
mod frame_tests;
pub(crate) mod geometry;
mod interaction;
mod native;
use geometry::{CORNER_RADIUS, Layout, Monitor, initial_bounds};
use gpui_kit::{prelude::*, *};
use interaction::{INPUT_INTERVAL, Interaction, OpeningPath, motion_progress};
use patina_activity_model::CurrentActivity;
use patina_activity_model::views::mini::{Edge, MiniPreferences};
use quietpro::{Icon, IconControl, Palette};
use std::{rc::Rc, time::Instant};

const HEADER_HEIGHT: f32 = 32.;

#[derive(Clone, Copy, Eq, PartialEq)]
enum StatusTone {
    Idle,
    Recording,
    Sustained,
    Paused,
    Failed,
}

impl StatusTone {
    fn for_activity(activity: &CurrentActivity) -> Self {
        match activity {
            CurrentActivity::Recording {
                sustained: true, ..
            } => Self::Sustained,
            CurrentActivity::Recording { .. } => Self::Recording,
            CurrentActivity::Paused => Self::Paused,
            CurrentActivity::Unavailable => Self::Failed,
            CurrentActivity::Waiting | CurrentActivity::Inactive => Self::Idle,
        }
    }

    fn color(self, palette: Palette) -> Rgba {
        match self {
            Self::Idle => palette.secondary,
            Self::Recording => palette.success,
            Self::Sustained => palette.participation,
            Self::Paused => palette.warning,
            Self::Failed => palette.danger,
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Idle => "miniWindow.idle",
            Self::Recording => "miniWindow.tracking",
            Self::Sustained => "miniWindow.sustainedTracking",
            Self::Paused => "miniWindow.paused",
            Self::Failed => "miniWindow.failed",
        }
    }
}

pub struct Mini {
    tone: StatusTone,
    focus: FocusHandle,
    interaction: Interaction,
    preferences: MiniPreferences,
    saved: MiniPreferences,
    save_revision: u64,
    saved_revision: u64,
    appearance_window: Option<(AnyWindowHandle, WeakEntity<appearance::AppearancePanel>)>,
    appearance_focus: FocusHandle,
    dock: Option<(Monitor, Layout)>,
    drag: Option<drag::Drag>,
    leave: Option<Task<()>>,
    pointer_inside: Option<bool>,
    recent: Option<Result<patina_activity_model::Recent, patina_desktop_protocol::RequestError>>,
    read: Option<Task<()>>,
    client: Rc<crate::client::Client>,
    motion: Option<(Instant, f32)>,
    progress: f32,
    clipped: Option<(Bounds<Pixels>, f32)>,
}

impl Mini {
    pub(super) fn background_update_state(&self, window: &Window) -> Option<bool> {
        (self.drag.is_none()
            && self.appearance_window.is_none()
            && self.saved == self.preferences
            && !window.is_window_active())
        .then_some(self.interaction.expanded)
    }
    pub fn open(
        cx: &mut App,
        client: Rc<crate::client::Client>,
        focus: bool,
        expanded: bool,
        preferences: MiniPreferences,
    ) -> Result<(AnyWindowHandle, WeakEntity<Self>)> {
        let monitor = native::restore_monitor(preferences.placement.monitor.as_ref())
            .map_err(std::io::Error::other)?;
        let appearance = preferences.appearance.normalized();
        let preferences = MiniPreferences {
            appearance,
            ..preferences
        };
        let panel = monitor
            .layout(&preferences.placement, appearance.scale())
            .panel;
        let expanded = expanded || preferences.held || preferences.placement.edge.is_none();
        let options = WindowOptions {
            display_id: Some(native::display_for(panel)),
            window_bounds: Some(WindowBounds::Windowed(initial_bounds(panel, monitor.scale))),
            app_id: Some(crate::SHELL_APP_ID.into()),
            kind: WindowKind::PopUp,
            window_background: WindowBackgroundAppearance::Transparent,
            titlebar: None,
            show: false,
            focus: false,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let (handle, view) = gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("Patina Mini");
            crate::windows::handle_close(window, cx);
            cx.new(|cx: &mut Context<Self>| {
                cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                    .detach();
                cx.observe_window_activation(window, |mini, window, cx| {
                    if mini.drag.is_some() && !native::captured(window) {
                        mini.cancel_drag(window, cx);
                    }
                    mini.sync_pointer(window, cx);
                })
                .detach();
                let mut mini = Self {
                    tone: StatusTone::for_activity(&client.current_activity()),
                    focus: cx.focus_handle(),
                    interaction: Interaction {
                        expanded,
                        opening_input: expanded.then(native::input_sample),
                        ..Default::default()
                    },
                    saved: preferences.clone(),
                    preferences,
                    save_revision: 0,
                    saved_revision: 0,
                    appearance_window: None,
                    appearance_focus: cx.focus_handle().tab_stop(true),
                    dock: None,
                    drag: None,
                    leave: None,
                    pointer_inside: None,
                    recent: None,
                    read: None,
                    client,
                    motion: None,
                    progress: if expanded { 1. } else { 0. },
                    clipped: None,
                };
                mini.read_recent(cx);
                if focus {
                    window.focus(&mini.focus, cx);
                }
                mini
            })
        })?;
        handle
            .update(cx, |_, win, cx| {
                let placed = view
                    .update(cx, |mini, cx| mini.place_on(monitor, win, cx))
                    .and_then(|()| {
                        native::transparency(win, appearance.transparency_percent)?;
                        if appearance.size_percent != 100 {
                            // The layout-width message takes effect before this hidden frame is presented.
                            win.on_next_frame(move |win, cx| {
                                win.spawn(cx, async move |cx| {
                                    let _ = cx.update(|win, _| {
                                        if let Err(error) =
                                            native::show(win, expanded.then_some(panel), focus)
                                        {
                                            eprintln!("show Mini: {error}");
                                            win.remove_window();
                                        }
                                    });
                                })
                                .detach();
                            });
                            return gpui_kit::platform::request_frame_before_show(
                                crate::windows::placement::hwnd(win)?,
                            )
                            .map_err(|e| e.to_string());
                        }
                        win.draw(cx).clear(cx);
                        native::show(win, expanded.then_some(panel), focus)
                    });
                if placed.is_err() {
                    win.remove_window();
                }
                placed
            })?
            .map_err(std::io::Error::other)?;
        Ok((handle, view.downgrade()))
    }

    pub fn reopen(&mut self, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.expand(true, cx);
        if focus {
            native::activate(window);
            window.focus(&self.focus, cx);
        }
        self.sync_pointer(window, cx);
    }

    fn expand(&mut self, value: bool, cx: &mut Context<Self>) {
        if !value && (self.preferences.held || self.preferences.placement.edge.is_none()) {
            return;
        }
        self.leave = None;
        self.pointer_inside = None;
        let mut next = self.interaction.clone();
        next.opening_input = (value && self.drag.is_none()).then(native::input_sample);
        if value {
            next.reveal();
        } else {
            next.expanded = false;
            next.require_leave = true;
            next.leave_deadline = None;
        }
        self.apply(next, cx);
    }

    fn apply(&mut self, next: Interaction, cx: &mut Context<Self>) {
        let changed = self.interaction.expanded != next.expanded;
        self.interaction = next;
        if !changed {
            return;
        }
        self.motion = (!cx.reduce_motion() && native::animations_enabled())
            .then(|| (Instant::now(), self.progress));
        if self.interaction.expanded {
            self.read_recent(cx);
        } else {
            self.read = None;
        }
        cx.notify();
    }

    fn read_recent(&mut self, cx: &mut Context<Self>) {
        if !self.interaction.expanded {
            return;
        }
        // Dropping the GPUI waiter on hide/replacement prevents delivery into
        // a newer view. SQL only reads the experiment database.
        let client = self.client.clone();
        self.read = Some(cx.spawn(async move |view, cx| {
            loop {
                let data = client.recent().await;
                if view
                    .update(cx, |v, cx| {
                        v.recent = Some(data);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(60))
                    .await;
            }
        }));
    }

    fn sync_pointer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, layout)) = &self.dock else {
            return;
        };
        let panel = layout.panel;
        if self.drag.is_some() {
            return;
        }
        let inside = native::contains_cursor(window);
        let protected = self.appearance_window.is_some()
            || self.preferences.held
            || self.preferences.placement.edge.is_none()
            || (window.is_window_active()
                && window.last_input_was_keyboard()
                && !self.focus.is_focused(window)
                && self.focus.contains_focused(window, cx));
        if self.pointer_inside == Some(inside) && self.interaction.protected == protected {
            return;
        }
        self.pointer_inside = Some(inside);
        self.leave = None;
        let mut next = self.interaction.clone();
        next.protected = protected;
        next.observe_pointer(inside, Instant::now());
        let opening = next.opening_input;
        let deadline = next.leave_deadline;
        self.apply(next, cx);
        if opening.is_some() || deadline.is_some() {
            self.leave = Some(cx.spawn_in(window, async move |view, cx| {
                let elapsed_deadline = if let Some(opened) = opening {
                    let mut path = OpeningPath::new(opened);
                    loop {
                        cx.background_executor().timer(INPUT_INTERVAL).await;
                        if let Some(end) =
                            path.observe(native::input_sample(), panel, Instant::now())
                        {
                            break end;
                        }
                    }
                } else {
                    let Some(deadline) = deadline else { return };
                    cx.background_executor()
                        .timer(deadline.saturating_duration_since(Instant::now()))
                        .await;
                    deadline
                };
                let _ = view.update_in(cx, |v, window, cx| {
                    v.interaction.opening_input = None;
                    v.interaction.leave_deadline = Some(elapsed_deadline);
                    v.pointer_inside = None;
                    v.sync_pointer(window, cx)
                });
            }));
        }
    }
}

impl Mini {
    fn text(&self, key: &str) -> String {
        patina_i18n::text(self.client.locale.get(), key)
    }

    fn header(&self, colors: Palette, cx: &Context<Self>) -> Div {
        let view = cx.weak_entity();
        let pin = IconControl::new("pin", self.text("miniWindow.hold"), Icon::Pin)
            .with_tooltip()
            .with_selected_background()
            .toggle(colors, self.preferences.held, move |held, _, window, cx| {
                let _ = view.update(cx, |mini, cx| {
                    mini.preferences.held = held;
                    mini.persist(window, cx);
                    mini.sync_pointer(window, cx);
                    cx.notify();
                });
            });
        let client = self.client.clone();
        let main = IconControl::new(
            "open-main",
            self.text("accessibility.miniWindow.openMainWindow"),
            Icon::SquareArrowOutUpRight,
        )
        .with_tooltip()
        .action(colors, move |_, _, _| {
            client.open(patina_desktop_protocol::Target::Main(
                patina_desktop_protocol::MainTarget::Resume,
            ));
        });
        let close = super::caption::Caption::Mini
            .button("close", self.text("common.close"), Icon::X, colors)
            .on_click(|_, window, _| window.remove_window());
        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .flex_none()
            .h(px(HEADER_HEIGHT))
            .px(px(8.))
            .border_b_1()
            .border_color(colors.border)
            .child(
                self.drag_region(cx)
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(quietpro::glyph(Icon::AppWindow, self.tone.color(colors)).size(px(16.))),
            )
            .child(
                quietpro::icon_actions()
                    .children(self.client.shortcut_buttons(colors, 1.))
                    .child(self.appearance_button(colors, cx))
                    .child(pin)
                    .child(main)
                    .child(close),
            )
    }

    pub fn recording_changed(&mut self, cx: &mut Context<Self>) {
        let next = StatusTone::for_activity(&self.client.current_activity());
        if self.interaction.expanded || next != self.tone {
            self.tone = next;
            cx.notify();
        }
    }

    fn content(&self, colors: Palette, dark: bool) -> Div {
        match &self.recent {
            Some(Ok(data)) => activity::render(data, colors, dark),
            other => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(colors.secondary)
                .child(self.text(if other.is_some() {
                    "miniWindow.failed"
                } else {
                    "common.loading"
                })),
        }
    }

    fn expand_button(&self, colors: Palette, cx: &Context<Self>) -> gpui_kit::base::Button {
        let status = self.text(self.tone.label_key());
        gpui_kit::base::Button::new("expand")
            .accessibility_label(format!("{} ･ {status}", self.text("miniWindow.open")))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .focus_visible(move |s| s.border_1().border_color(colors.secondary))
            .child(self.mark(self.tone.color(colors)))
            .on_click(cx.listener(|this, _, _, cx| this.expand(true, cx)))
    }

    fn mark(&self, color: Rgba) -> Div {
        let side = matches!(
            self.preferences.placement.edge,
            Some(Edge::Left | Edge::Right)
        );
        div()
            .w(px(if side { 4. } else { 38. }))
            .h(px(if side { 38. } else { 4. }))
            .rounded(px(3.))
            .bg(color)
    }
}

fn titlebar_fill(color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |frame, (), window, _| {
            let mut band = frame;
            band.size.height = band.size.height.min(px(HEADER_HEIGHT));
            window.with_content_mask(Some(ContentMask { bounds: band }), |window| {
                window.paint_quad(fill(frame, color).corner_radii(px(CORNER_RADIUS)));
            });
        },
    )
    .absolute()
    .inset_0()
}

impl Render for Mini {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Windows reports a native mouse leave as a hover-status refresh. It may not
        // deliver another MouseMove to the panel, especially across a child control.
        self.sync_environment(window, cx);
        self.sync_pointer(window, cx);
        let target = if self.interaction.expanded { 1. } else { 0. };
        self.progress = motion_progress(target, self.motion, Instant::now(), cx.reduce_motion());
        if self.progress == target {
            self.motion = None;
            if !self.interaction.expanded {
                self.recent = None;
            }
        } else {
            window.request_animation_frame();
        }
        let p = self.progress * self.progress * (3. - 2. * self.progress);
        // The swap chain can already be resized while GPUI waits for the posted bounds update.
        let viewport = native::client_size(window).unwrap_or_else(|| window.viewport_size());
        let bounds = self.dock.as_ref().map_or(
            Bounds {
                origin: point(px(0.), px(0.)),
                size: viewport,
            },
            |(_, layout)| layout.visible(viewport, p),
        );
        let Size { width, height } = bounds.size;
        let clip = (bounds, window.scale_factor());
        if width > px(0.) && height > px(0.) && self.clipped != Some(clip) {
            match native::clip(window, bounds) {
                Ok(()) => self.clipped = Some(clip),
                Err(error) => eprintln!("clip Mini: {error}"),
            }
        }
        let colors = self.client.palette(window);
        let panel = div()
            .id("panel")
            .track_focus(&self.focus)
            .aria_label(self.text("miniWindow.title"))
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(width)
            .h(height)
            .flex()
            .flex_col()
            .bg(if p == 0. { colors.panel } else { colors.canvas })
            .rounded(px(CORNER_RADIUS))
            .border_1()
            .border_color(colors.border)
            .overflow_hidden()
            .text_size(px(14.))
            .text_color(colors.text)
            .on_hover(cx.listener(|this, _: &bool, win, cx| {
                this.sync_pointer(win, cx);
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "escape" {
                    if this.drag.is_some() {
                        this.cancel_drag(win, cx);
                    } else {
                        this.expand(false, cx);
                    }
                    cx.stop_propagation();
                }
            }));
        let panel = panel
            .when(p > 0., |panel| {
                panel.child(titlebar_fill(colors.chrome.opacity(p))).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .w(viewport.width)
                        .h(viewport.height)
                        .opacity(p)
                        .flex()
                        .flex_col()
                        .child(self.header(colors, cx))
                        .child(self.content(colors, self.client.dark(window))),
                )
            })
            .when(p < 1., |panel| {
                let folded = self
                    .dock
                    .as_ref()
                    .map_or(bounds.size, |(_, layout)| layout.visible(viewport, 0.).size);
                panel.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(1. - p)
                        .when(
                            self.interaction.expanded || self.motion.is_some(),
                            |marker| {
                                marker.flex().items_center().justify_center().child(
                                    self.drag_region(cx)
                                        .w(folded.width)
                                        .h(folded.height)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(self.mark(self.tone.color(colors))),
                                )
                            },
                        )
                        .when(
                            !self.interaction.expanded && self.motion.is_none(),
                            |marker| {
                                marker.child(
                                    self.drag_region(cx)
                                        .size_full()
                                        .child(self.expand_button(colors, cx)),
                                )
                            },
                        ),
                )
            });
        div()
            .relative()
            .size_full()
            .child(panel)
            .child(self.drag_events(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{CurrentActivity, Palette, StatusTone, rgb};

    #[test]
    fn sustained_recording_changes_the_marker_and_accessible_status() {
        for (dark, blue) in [(false, 0x3f74c2), (true, 0x93a9c8)] {
            let palette = Palette::for_scheme(dark, "default");
            for sustained in [false, true, false] {
                let tone = StatusTone::for_activity(&CurrentActivity::Recording {
                    app_name: Some("Douyin".into()),
                    sustained,
                });
                let (color, key) = if sustained {
                    (rgb(blue), "miniWindow.sustainedTracking")
                } else {
                    (palette.success, "miniWindow.tracking")
                };
                assert_eq!(tone.color(palette), color);
                assert_eq!(tone.label_key(), key);
                for &locale in patina_i18n::Locale::ALL {
                    assert!(patina_i18n::has_message(locale, key));
                }
            }
        }
    }
}

use super::{CORNER_RADIUS, Mini, geometry::initial_bounds, native};
use crate::{client::Client, windows::placement::hwnd};
use gpui_kit::{
    base::slider::{SliderEvent, SliderState, SliderValue},
    prelude::*,
    *,
};
use patina_activity_model::views::mini::MiniAppearance;
use quietpro::{Icon, IconControl, Palette};
use std::rc::Rc;

impl Mini {
    pub(super) fn appearance_button(
        &self,
        colors: Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let open = self.appearance_window.is_some();
        let view = cx.weak_entity();
        let control = IconControl::new(
            "mini-appearance",
            self.text("miniWindow.appearance"),
            Icon::SlidersHorizontal,
        )
        .with_tooltip()
        .track_focus(&self.appearance_focus)
        .with_selected_background()
        .toggle(colors, open, move |open, _, win, cx| {
            let _ = view.update(cx, |mini, cx| {
                if open {
                    if let Err(error) = mini.open_appearance(win, cx) {
                        eprintln!("open Mini appearance: {error}");
                    }
                } else {
                    mini.close_appearance(cx);
                }
            });
        });
        div()
            .when(open, |d| {
                d.on_mouse_down_out(cx.listener(|mini, _, _, cx| mini.close_appearance(cx)))
            })
            .child(control)
    }

    fn close_appearance(&mut self, cx: &mut Context<Self>) {
        if let Some((handle, _)) = self.appearance_window.as_ref() {
            let _ = handle.update(cx, |_, win, _| win.remove_window());
        }
    }

    fn open_appearance(&mut self, owner: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let Some((monitor, layout)) = &self.dock else {
            return Ok(());
        };
        let rect = monitor.appearance_panel(layout.panel);
        let options = WindowOptions {
            display_id: Some(native::display_for(rect)),
            window_bounds: Some(WindowBounds::Windowed(initial_bounds(rect, monitor.scale))),
            app_id: Some(crate::SHELL_APP_ID.into()),
            kind: WindowKind::PopUp,
            titlebar: None,
            show: false,
            focus: false,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let owner_hwnd = hwnd(owner).map_err(std::io::Error::other)?;
        owner.focus(&self.appearance_focus, cx);
        let parent = cx.entity();
        let (handle, editor) = gpui_kit::open_window(options, cx, |win, cx| {
            win.set_window_title(&self.text("miniWindow.appearance"));
            crate::windows::handle_close(win, cx);
            cx.new(|cx: &mut Context<AppearancePanel>| {
                cx.observe_release_in(&parent, win, |_, _, win, _| win.remove_window())
                    .detach();
                cx.observe_window_activation(win, move |_, win, _| {
                    if !win.is_window_active()
                        && unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }
                            != owner_hwnd
                    {
                        win.remove_window();
                    }
                })
                .detach();
                AppearancePanel::new(
                    self.client.clone(),
                    self.preferences.appearance,
                    owner.window_handle(),
                    win,
                    cx,
                )
            })
        })?;
        handle
            .update(cx, |_, win, cx| {
                let result = native::place(win, rect).and_then(|()| {
                    // The synchronous resize arrives while this window is borrowed by GPUI.
                    win.bounds_changed(cx);
                    win.draw(cx).clear(cx);
                    native::show(win, Some(rect), true)
                });
                if result.is_err() {
                    win.remove_window();
                }
                result
            })?
            .map_err(std::io::Error::other)?;
        cx.subscribe_in(&editor, owner, |mini, _, appearance, win, cx| {
            mini.change_appearance(*appearance, win, cx);
        })
        .detach();
        cx.observe_release_in(&editor, owner, |mini, _, win, cx| {
            mini.appearance_window = None;
            mini.pointer_inside = None;
            mini.sync_pointer(win, cx);
            cx.notify();
        })
        .detach();
        self.appearance_window = Some((handle, editor.downgrade()));
        self.leave = None;
        cx.notify();
        Ok(())
    }

    fn change_appearance(
        &mut self,
        next: MiniAppearance,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old = self.preferences.appearance;
        let next = next.normalized();
        if next == old {
            return;
        }
        self.preferences.appearance = next;
        let result = if next.size_percent != old.size_percent
            && let Some((monitor, _)) = &self.dock
        {
            self.place_on(monitor.clone(), win, cx)
        } else {
            Ok(())
        }
        .and_then(|()| {
            if next.transparency_percent != old.transparency_percent {
                native::transparency(win, next.transparency_percent)
            } else {
                Ok(())
            }
        });
        if let Err(error) = result {
            eprintln!("adjust Mini appearance: {error}");
            self.preferences.appearance = old;
            let _ = self.restore(win, cx);
            self.reset_appearance_editor(cx);
            return;
        }
        self.persist(win, cx);
        cx.notify();
    }

    pub(super) fn reset_appearance_editor(&self, cx: &mut Context<Self>) {
        if let Some((handle, editor)) = &self.appearance_window {
            let value = self.preferences.appearance;
            let _ = handle.update(cx, |_, win, cx| {
                editor.update(cx, |panel, cx| {
                    for (slider, percent) in panel
                        .sliders
                        .iter()
                        .zip([value.size_percent, value.transparency_percent])
                    {
                        slider.update(cx, |s, cx| s.set_value(f32::from(percent), win, cx));
                    }
                    panel.error = true;
                    cx.notify();
                })
            });
        }
    }
}

pub(super) struct AppearancePanel {
    client: Rc<Client>,
    owner: AnyWindowHandle,
    sliders: [Entity<SliderState>; 2],
    focus: [FocusHandle; 2],
    error: bool,
}

impl EventEmitter<MiniAppearance> for AppearancePanel {}

impl AppearancePanel {
    fn new(
        client: Rc<Client>,
        value: MiniAppearance,
        owner: AnyWindowHandle,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sliders = [
            (
                MiniAppearance::MIN_SIZE,
                MiniAppearance::MAX_SIZE,
                value.size_percent,
            ),
            (
                0,
                MiniAppearance::MAX_TRANSPARENCY,
                value.transparency_percent,
            ),
        ]
        .map(|(min, max, percent)| {
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(f32::from(min))
                    .max(f32::from(max))
                    .step(f32::from(MiniAppearance::STEP))
                    .default_value(f32::from(percent))
            });
            cx.subscribe(&slider, |panel: &mut Self, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(SliderValue::Single(_)) = event {
                    panel.error = false;
                    cx.emit(MiniAppearance {
                        size_percent: panel.sliders[0].read(cx).value().end() as u16,
                        transparency_percent: panel.sliders[1].read(cx).value().end() as u16,
                    });
                    cx.notify();
                }
            })
            .detach();
            slider
        });
        let focus = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
        win.focus(&focus[0], cx);
        Self {
            client,
            owner,
            sliders,
            focus,
            error: false,
        }
    }

    fn text(&self, key: &str) -> String {
        patina_i18n::text(self.client.locale.get(), key)
    }

    fn row(
        &self,
        index: usize,
        name: &str,
        colors: Palette,
        win: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let name = self.text(name);
        let slider = &self.sliders[index];
        let value = slider.read(cx).value().end();
        let focus = &self.focus[index];
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .line_height(px(20.))
                    .text_color(colors.secondary)
                    .child(name.clone())
                    .child(format!("{value:.0}%")),
            )
            .child(
                div()
                    .id(("mini-appearance-track", index))
                    .relative()
                    .capture_any_mouse_down(cx.listener(
                        move |p, event: &MouseDownEvent, win, cx| {
                            if event.button == MouseButton::Left {
                                win.focus(&p.focus[index], cx);
                            }
                        },
                    ))
                    .on_key_down(cx.listener(move |p, event: &KeyDownEvent, win, cx| {
                        let step = f32::from(MiniAppearance::STEP);
                        let delta = match event.keystroke.key.as_str() {
                            "left" | "down" => -step,
                            "right" | "up" => step,
                            "home" => -f32::from(MiniAppearance::MAX_SIZE),
                            "end" => f32::from(MiniAppearance::MAX_SIZE),
                            _ => return,
                        };
                        p.sliders[index].update(cx, |s, cx| s.step_thumb(false, delta, win, cx));
                        cx.stop_propagation();
                    }))
                    .child(
                        quietpro::value_slider(slider, name, true, colors, cx)
                            .w_full()
                            .track_focus(focus),
                    )
                    .when(
                        focus.is_focused(win) && win.last_input_was_keyboard(),
                        |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(colors.secondary),
                            )
                        },
                    ),
            )
    }
}

impl Render for AppearancePanel {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.client.palette(win);
        let owner = self.owner;
        div()
            .id("mini-appearance-panel")
            .size_full()
            .flex()
            .flex_col()
            .p(px(12.))
            .gap(px(8.))
            .bg(colors.panel)
            .border_1()
            .border_color(colors.border)
            .rounded(px(CORNER_RADIUS))
            .text_size(px(12.))
            .text_color(colors.text)
            .on_key_down(move |event, win, cx| {
                if event.keystroke.key == "escape" {
                    win.remove_window();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |_, win, _| native::activate(win));
                    });
                    cx.stop_propagation();
                }
            })
            .child(
                div()
                    .line_height(px(22.))
                    .child(self.text("miniWindow.appearance")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(self.row(0, "miniWindow.size", colors, win, cx))
                    .child(self.row(1, "miniWindow.transparency", colors, win, cx)),
            )
            .when(self.error, |el| {
                el.child(
                    div()
                        .text_color(colors.danger)
                        .text_size(px(11.))
                        .child(self.text("settings.saveFailed")),
                )
            })
    }
}

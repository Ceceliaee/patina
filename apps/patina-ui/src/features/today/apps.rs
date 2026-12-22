use super::*;
use crate::features::history::{DetailHost, DetailLoad, DetailSource, History, detail_button};
use gpui_kit::base::input::{InputAccessibility, InputEvent, InputState};
use patina_activity_model::AppEdit;
mod menu;

pub(super) struct Popup {
    pub(super) key: String,
    menu: Option<menu::Menu>,
    detail: Option<Entity<History>>,
    name: Option<Entity<InputState>>,
    rename_error: bool,
    trigger: Option<FocusHandle>,
    focus: FocusHandle,
}

impl DetailHost for Today {
    fn detail_load(&mut self) -> &mut DetailLoad {
        &mut self.detail_load
    }

    fn detail_source(&self, key: &str, cx: &App) -> Option<DetailSource> {
        let snapshot = self.snapshot.as_ref()?;
        let now = chrono::Local::now().timestamp_millis();
        if self.popup.is_some() || now >= snapshot.summary.day_end_ms {
            return None;
        }
        let app = snapshot
            .summary
            .apps
            .iter()
            .find(|app| !app.anonymous && app.key == key)?;
        let icon = snapshot.icons.get(key).and_then(|icon| {
            let icon = icon.read(cx);
            Some((icon.image.clone(), icon.prepared()?.color))
        });
        Some(DetailSource {
            client: self.client.clone(),
            date: now,
            name: app.name.clone(),
            web: false,
            icon,
        })
    }

    fn show_detail(
        &mut self,
        key: &str,
        view: Entity<History>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show(key, Some(view), win, cx);
    }
}

impl Today {
    fn show(
        &mut self,
        key: &str,
        detail: Option<Entity<History>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.detail_load.cancel();
        let trigger = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.popup = Some(Popup {
            key: key.into(),
            menu: None,
            detail,
            name: None,
            rename_error: false,
            trigger,
            focus,
        });
        cx.notify();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.writing && self.popup.as_ref().is_some_and(|p| p.name.is_some()) {
            return;
        }
        if let Some(trigger) = self.popup.take().and_then(|p| p.trigger) {
            window.focus(&trigger, cx);
        }
        cx.notify();
    }

    fn save_name(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.popup.as_ref() else {
            return;
        };
        let Some(input) = &popup.name else {
            return;
        };
        if self.writing {
            return;
        }
        let name = input.read(cx).value().trim().to_owned();
        if name.encode_utf16().count() > 80
            || self.summary().is_some_and(|data| {
                data.apps
                    .iter()
                    .any(|app| app.key == popup.key && app.name == name)
            })
        {
            return;
        }
        let write = self.client.edit_app(popup.key.clone(), AppEdit::Name(name));
        self.popup.as_mut().unwrap().rename_error = false;
        self.writing = true;
        self.read = None;
        cx.notify();
        cx.spawn_in(win, async move |view, cx| {
            let result = write.await;
            let _ = view.update_in(cx, |this, win, cx| {
                this.writing = false;
                match result {
                    Ok(()) => {
                        this.dismiss(win, cx);
                        this.refresh(win.is_window_active(), cx);
                    }
                    Err(error) => {
                        eprintln!("rename Today app: {error}");
                        if let Some(popup) = &mut this.popup {
                            popup.rename_error = true;
                            if let Some(input) = &popup.name {
                                input.update(cx, |input, cx| input.focus(win, cx));
                            }
                        }
                        this.refresh(win.is_window_active(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn row(
        &self,
        app: &AppUsage,
        total: i64,
        colors: Palette,
        layout: TodayLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = app.key.clone();
        let app_icon = self
            .snapshot
            .as_ref()
            .and_then(|s| s.icons.get(&key))
            .and_then(|icon| icon.read(cx).prepared())
            .map(|icon| (icon.pixels.clone(), icon.color));
        let source_color = app.source_color(app_icon.as_ref().and_then(|(_, color)| *color));
        let bar_color =
            quietpro::activity_display_color(source_color, colors.track, self.client.dark(window));
        let pointer = key.clone();
        let keyboard = key.clone();
        let anchor = window.use_keyed_state(
            SharedString::from(format!("menu-anchor-{key}")),
            cx,
            |_, cx| {
                (
                    cx.focus_handle().tab_stop(true),
                    Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default())),
                )
            },
        );
        let (trigger, bounds) = anchor.read(cx).clone();
        let pointer_focus = trigger.clone();
        let keyboard_focus = trigger.clone();
        let keyboard_bounds = bounds.clone();
        let share = (100. * app.duration_ms as f64 / total as f64).round();
        let elapsed = duration(app.duration_ms);
        let icon_size = layout.scaled(24.);
        let face = quietpro::app_icon_frame(rgb(source_color), colors)
            .size(layout.scaled(40.))
            .child(if app.anonymous {
                super::anonymous::icon(rgb(source_color), app.name.clone(), f32::from(icon_size))
                    .into_any_element()
            } else {
                match app_icon {
                    Some((pixels, _)) => img(pixels).size(icon_size).into_any_element(),
                    None => glyph(Icon::AppWindow, rgb(source_color))
                        .size(icon_size)
                        .into_any_element(),
                }
            });
        let icon = if app.anonymous {
            face.into_any_element()
        } else {
            let button = Button::new(SharedString::from(format!("app-{key}")))
                .track_focus(&trigger)
                .cursor_pointer()
                .relative()
                .accessibility_label(format_text(
                    self.client.locale.get(),
                    "destinationDetail.open",
                    &[("name", app.name.clone())],
                ))
                .focus_visible(move |s| s.border_1().border_color(colors.secondary))
                .child(face)
                .child(
                    canvas(move |rect, _, _| bounds.set(rect), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, win, cx| {
                        win.focus(&pointer_focus, cx);
                        this.show_menu(&pointer, e.position, win, cx);
                        cx.stop_propagation();
                    }),
                )
                .on_key_down(cx.listener(move |this, e: &KeyDownEvent, win, cx| {
                    if matches!(e.keystroke.key.as_str(), "menu" | "contextmenu")
                        || (e.keystroke.key == "f10" && e.keystroke.modifiers.shift)
                    {
                        win.focus(&keyboard_focus, cx);
                        this.show_menu(&keyboard, keyboard_bounds.get().bottom_left(), win, cx);
                        cx.stop_propagation();
                    }
                }));
            detail_button(button, &key, cx).into_any_element()
        };
        let stacked = layout.stacked_ranking();
        let row = content_card(colors.border, colors.canvas)
            .id(SharedString::from(format!("row-{}", app.key)))
            .flex_row()
            .flex_none()
            .items_center()
            .gap(layout.scaled(if stacked { 8. } else { 16. }))
            .h(layout.row_height())
            .px(layout.inset())
            .when(stacked, |s| s.px(px(9.)))
            .py(layout.scaled(8.))
            .child(icon);
        let name = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(layout.scaled(4.))
            .when_else(
                app.anonymous,
                |s| s.child(super::anonymous::scaled_name(colors.text, layout.scale)),
                |s| {
                    s.child(
                        label(app.name.clone())
                            .text_size(layout.scaled(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    )
                },
            )
            .when(!app.anonymous && app.category == "other", |s| {
                s.child(
                    regular_caption(self.label("mapping.quickUnclassified"), colors)
                        .text_size(layout.scaled(12.)),
                )
            });
        let usage = div()
            .flex()
            .flex_col()
            .items_end()
            .gap(layout.scaled(if stacked { 4. } else { 8. }))
            .child(quietpro::duration_share(&elapsed, share, colors).text_size(layout.scaled(14.)))
            .child(
                div()
                    .w(layout.track_width())
                    .when(stacked, |s| s.max_w_full())
                    .h(layout.scaled(4.))
                    .bg(colors.track)
                    .rounded_full()
                    .child(
                        div()
                            .relative()
                            .overflow_hidden()
                            .h_full()
                            .w(relative(share as f32 / 100.))
                            .rounded_full()
                            .bg(bar_color)
                            .when(app.anonymous, |s| {
                                s.child(quietpro::dot_pattern(colors.secondary))
                            }),
                    ),
            );
        if stacked {
            row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(name)
                    .child(usage),
            )
        } else {
            row.child(name).child(usage)
        }
    }

    pub(super) fn dialog(
        &self,
        popup: &Popup,
        app: &AppUsage,
        data: &DaySummary,
        colors: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if let Some(detail) = &popup.detail {
            let view = cx.weak_entity();
            return crate::features::history::History::detail_dialog(
                detail.clone(),
                &popup.focus,
                self.label("common.close"),
                colors,
                move |win, cx| {
                    let _ = view.update(cx, |t, cx| t.dismiss(win, cx));
                },
                window,
                cx,
            )
            .into_any_element();
        }
        if let Some(menu) = self.context_menu(popup, app, data, colors, window, cx) {
            return menu.into_any_element();
        }
        let scale = crate::windows::main::MainLayout::for_window(window).scale;
        let measure = |label: &str, size: f32, weight| {
            let mut run = window.text_style().to_run(label.len());
            run.font.weight = weight;
            f32::from(
                window
                    .text_system()
                    .shape_line(label.to_owned().into(), px(size * scale), &[run], None)
                    .width,
            )
        };
        let title = self.label("mapping.quickRenameTitle");
        let action_width = measure(&self.label("common.cancel"), 14., FontWeight::BOLD)
            + measure(&self.label("mapping.quickSave"), 14., FontWeight::BOLD).max(measure(
                &self.label("common.saving"),
                14.,
                FontWeight::BOLD,
            ))
            + 2. * (24. * scale + 2.)
            + 8. * scale;
        // Size from the original value, not the live draft, so typing cannot resize the dialog.
        let width = measure(&app.name, 14., FontWeight::NORMAL).ceil() + 24. * scale + 2.;
        let width = width
            .max(measure(&title, 16., FontWeight::BOLD))
            .max(action_width)
            + 2. * (1. + quietpro::CONTENT_INSET * scale);
        let mut content = quietpro::scaled_dialog_surface(colors, window.viewport_size(), scale)
            .id("quick-rename-dialog")
            .role(Role::Group)
            .accessibility_id("quick-rename-dialog")
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .w(px((width / 4.).ceil() * 4.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(
                        heading(title.clone())
                            .text_size(px(16. * scale))
                            .line_height(px(24. * scale)),
                    )
                    .when(popup.name.is_none(), |header| {
                        header.child(
                            IconControl::new("dismiss", self.label("common.close"), Icon::X)
                                .scaled(scale)
                                .disabled(self.writing)
                                .action(
                                    colors,
                                    cx.listener(|this, _, win, cx| this.dismiss(win, cx)),
                                ),
                        )
                    }),
            );
        if let Some(input) = &popup.name {
            let body = div()
                .id("quick-rename-body")
                .flex()
                .flex_col()
                .min_h_0()
                .gap(px(8. * scale))
                .overflow_y_scroll()
                .child(
                    div().flex().flex_none().h(px(32. * scale)).child(
                        quietpro::TextInput::new("quick-rename-input", input, colors)
                            .scaled(scale)
                            .disabled(self.writing),
                    ),
                )
                .when(popup.rename_error, |content| {
                    content.child(
                        div()
                            .id("rename-error")
                            .role(Role::Alert)
                            .aria_label(self.label("mapping.quickSaveFailed"))
                            .text_size(px(12. * scale))
                            .text_color(colors.danger)
                            .child(self.label("mapping.quickSaveFailed")),
                    )
                });
            content = content.child(body).child(
                quietpro::scaled_dialog_actions(scale)
                    .child(
                        quietpro::scaled_text_button(
                            "cancel-name",
                            self.label("common.cancel"),
                            colors,
                            !self.writing,
                            scale,
                        )
                        .on_click(cx.listener(|this, _, win, cx| this.dismiss(win, cx))),
                    )
                    .child(
                        quietpro::scaled_text_button(
                            "save-name",
                            self.label(if self.writing {
                                "common.saving"
                            } else {
                                "mapping.quickSave"
                            }),
                            colors,
                            !self.writing && input.read(cx).value().trim() != app.name,
                            scale,
                        )
                        .on_click(cx.listener(|this, _, win, cx| this.save_name(win, cx))),
                    ),
            );
        }
        let view = cx.weak_entity();
        quietpro::modal_dialog(
            if popup.name.is_some() {
                title
            } else {
                app.name.clone()
            },
            popup.focus.clone(),
            content,
            move |win, cx| {
                let _ = view.update(cx, |this, cx| this.dismiss(win, cx));
            },
            cx,
        )
        .close_on_backdrop_press(!self.writing)
        .close_on_escape(!self.writing)
        .into_any_element()
    }
}

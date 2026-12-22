use super::{Installed, Route, Tools, call, tool_name};
use gpui_kit::{
    base::{Align, Button, POPUP_PRIORITY, Placement, Positioner, TestSupportExt},
    prelude::*,
    *,
};
use patina_i18n::text;
use quietpro::{Icon, IconControl};

struct Trigger {
    focus: FocusHandle,
    bounds: Bounds<Pixels>,
}

pub(super) struct Menu {
    tool: Installed,
    trigger: Entity<Trigger>,
    focus: FocusHandle,
    _blur: Subscription,
    active: usize,
}

#[derive(Clone, Copy)]
enum Command {
    Details,
    Directory,
    Remove,
}

const COMMANDS: [Command; 3] = [Command::Details, Command::Directory, Command::Remove];

impl Tools {
    pub(super) fn actions_button(
        &self,
        tool: &Installed,
        ready: bool,
        restore: bool,
        scale: f32,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Button {
        let id = &tool.manifest.id;
        let locale = self.client.locale.get();
        let key = SharedString::from(format!("plugin-actions-{id}"));
        let trigger = win.use_keyed_state(key.clone(), cx, |_, cx| Trigger {
            focus: cx.focus_handle(),
            bounds: Bounds::default(),
        });
        let focus = trigger.read(cx).focus.clone();
        if restore {
            win.focus(&focus, cx);
        }
        let open = self
            .store
            .menu
            .as_ref()
            .is_some_and(|menu| menu.trigger == trigger);
        let measure = trigger.clone();
        let selected = tool.clone();
        let label = format!(
            "{} · {}",
            text(locale, "tools.pluginActions"),
            tool_name(tool, locale)
        );
        IconControl::new(key, label, Icon::EllipsisVertical)
            .scaled(scale)
            .disabled(!ready)
            .track_focus(&focus)
            .action(
                self.client.palette(win),
                cx.listener(move |t, _, win, cx| {
                    if open {
                        t.dismiss_actions(win, cx);
                        return;
                    }
                    let focus = cx.focus_handle();
                    // The root can handle Tab before a menu key event reaches us.
                    let blur = cx.on_blur(&focus, win, |t, win, cx| {
                        if win.last_input_was_keyboard() && t.store.menu.take().is_some() {
                            cx.notify();
                        }
                    });
                    win.focus(&focus, cx);
                    t.store.menu = Some(Menu {
                        tool: selected.clone(),
                        trigger: trigger.clone(),
                        focus,
                        _blur: blur,
                        active: 0,
                    });
                    cx.notify();
                }),
            )
            .aria_expanded(open)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        if measure.read(cx).bounds != bounds {
                            measure.update(cx, |trigger, cx| {
                                trigger.bounds = bounds;
                                if open {
                                    cx.notify();
                                }
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }

    pub(super) fn dismiss_actions(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Installed, FocusHandle)> {
        let menu = self.store.menu.take()?;
        let opener = menu.trigger.read(cx).focus.clone();
        win.focus(&opener, cx);
        cx.notify();
        Some((menu.tool, opener))
    }

    fn choose_action(&mut self, action: Command, win: &mut Window, cx: &mut Context<Self>) {
        let Some((tool, opener)) = self.dismiss_actions(win, cx) else {
            return;
        };
        if self.busy || self.pending.is_some() || self.store.fetching() {
            return;
        }
        self.store.failure = None;
        self.error = None;
        match action {
            Command::Details => {
                self.store.detail_opener = Some(tool.manifest.id.clone());
                self.store.route = Route::Detail(tool.manifest.id);
                self.store.sample_tab = 0;
                if let Some(focus) = &self.store_focus {
                    win.focus(&focus.back, cx);
                }
            }
            Command::Directory => self.fetch_store(
                call::reveal_directory(tool.manifest.id, tool.generation),
                "tools.revealFailed",
                |_, (), _| {},
                cx,
            ),
            Command::Remove => self.request_removal(tool, opener, cx),
        }
    }

    fn actions_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.store.menu else {
            return;
        };
        let active = menu.active;
        let count = COMMANDS.len();
        match event.keystroke.key.as_str() {
            "up" => menu.active = (active + count - 1) % count,
            "down" => menu.active = (active + 1) % count,
            "home" => menu.active = 0,
            "end" => menu.active = count - 1,
            "escape" | "tab" => {
                self.dismiss_actions(win, cx);
            }
            "enter" | "space" if !event.is_held => self.choose_action(COMMANDS[active], win, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn actions_menu(&self, win: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let menu = self.store.menu.as_ref()?;
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let bounds = menu.trigger.read(cx).bounds;
        let entries = COMMANDS.map(|command| {
            let (id, name, icon) = match command {
                Command::Details => ("details", "tools.viewDetails", Icon::Info),
                Command::Directory => ("directory", "tools.openDirectory", Icon::FolderOpen),
                Command::Remove => ("remove", "tools.uninstall", Icon::Trash),
            };
            (command, id, text(locale, name), icon)
        });
        let margin = px(8. * scale);
        let available = win.viewport_size();
        let width = entries
            .iter()
            .map(|(_, _, label, _)| {
                quietpro::scaled_menu_width(win, label, false, scale) + px(24. * scale)
            })
            .max()?
            .min((available.width - margin * 2.).max(px(0.)));
        let mut popup = quietpro::scaled_menu_surface(
            "plugin-menu",
            tool_name(&menu.tool, locale),
            width,
            colors,
            scale,
        )
        .test_support()
        .track_focus(&menu.focus)
        .max_h((available.height - margin * 2.).max(px(0.)))
        .overflow_y_scroll()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_key_down(cx.listener(Self::actions_key))
        .on_mouse_down_out(cx.listener(move |t, event: &MouseDownEvent, win, cx| {
            if !bounds.contains(&event.position) {
                t.dismiss_actions(win, cx);
            }
        }));
        for (index, (command, id, label, icon)) in entries.into_iter().enumerate() {
            let key = SharedString::from(format!("{id}-{}", menu.tool.manifest.id));
            let danger = matches!(command, Command::Remove);
            let weak = cx.weak_entity();
            popup = popup.child(
                quietpro::scaled_menu_item_frame(key, menu.active == index, false, colors, scale)
                    .test_support()
                    .role(Role::MenuItem)
                    .aria_label(label.clone())
                    .child(
                        quietpro::glyph(
                            icon,
                            if danger {
                                colors.danger
                            } else {
                                colors.secondary
                            },
                        )
                        .size(px(16. * scale)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if danger { colors.danger } else { colors.text })
                            .child(label),
                    )
                    .on_hover(cx.listener(move |t, hovered: &bool, _, cx| {
                        if *hovered
                            && let Some(menu) = &mut t.store.menu
                            && menu.active != index
                        {
                            menu.active = index;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |t, _, win, cx| t.choose_action(command, win, cx)))
                    .on_a11y_action(AccessibleAction::Click, move |_, win, cx| {
                        let _ = weak.update(cx, |t, cx| t.choose_action(command, win, cx));
                    }),
            );
        }
        Some(
            div().absolute().child(
                deferred(
                    Positioner::side(bounds)
                        .placement(Placement::Bottom)
                        .align(Align::End)
                        .offset(px(4. * scale))
                        .margin(margin)
                        .occlude()
                        .child(popup),
                )
                .with_priority(POPUP_PRIORITY),
            ),
        )
    }
}

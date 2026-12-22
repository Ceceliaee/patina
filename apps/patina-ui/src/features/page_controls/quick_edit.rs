use crate::client::Client;
use gpui_kit::{base::input::InputState, prelude::*, *};
use patina_activity_model::{ClassificationRules, text};
use std::rc::Rc;

#[derive(Clone)]
pub(crate) struct Trigger {
    pub(crate) focus: FocusHandle,
    bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
}

impl Trigger {
    pub(crate) fn for_row(key: &str, win: &mut Window, cx: &mut App) -> Self {
        win.use_keyed_state(
            SharedString::from(format!("quick-edit-anchor-{key}")),
            cx,
            |_, cx| Self {
                focus: cx.focus_handle().tab_stop(true),
                bounds: Default::default(),
            },
        )
        .read(cx)
        .clone()
    }

    pub(crate) fn anchor(&self) -> impl IntoElement + use<> {
        let bounds = self.bounds.clone();
        canvas(move |rect, _, _| bounds.set(rect), |_, _, _, _| {})
            .absolute()
            .inset_0()
    }

    pub(crate) fn position(&self, event: &KeyDownEvent) -> Option<Point<Pixels>> {
        (matches!(event.keystroke.key.as_str(), "menu" | "contextmenu")
            || (event.keystroke.key == "f10" && event.keystroke.modifiers.shift))
            .then(|| self.bounds.get().bottom_left())
    }
}

pub(crate) struct Closed(pub bool);
pub(crate) struct QuickEdit {
    client: Rc<Client>,
    key: String,
    web: bool,
    position: Point<Pixels>,
    focus: FocusHandle,
    rules: Option<ClassificationRules>,
    input: Entity<InputState>,
    rename: bool,
    categories: bool,
    busy: bool,
    error: bool,
}
impl EventEmitter<Closed> for QuickEdit {}
impl QuickEdit {
    pub(crate) fn new(
        client: Rc<Client>,
        key: String,
        name: String,
        web: bool,
        position: Point<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        win.focus(&focus, cx);
        let input = cx.new(|cx| {
            InputState::new(win, cx)
                .default_value(name)
                .validate(|s, _| s.encode_utf16().count() <= 80)
        });
        input.update(cx, |state, _| {
            state.set_accessibility(
                gpui_kit::base::input::InputAccessibility::new(Some(Role::TextInput)).with_label(
                    Some(text(client.locale.get(), "mapping.quickRenameTitle").into()),
                ),
            );
        });
        cx.subscribe(&input, |this: &mut Self, _, event, cx| {
            if matches!(event, gpui_kit::base::input::InputEvent::PressEnter { .. }) && this.rename
            {
                this.save(None, cx);
            }
        })
        .detach();
        let read = client.load_classification_rules();
        cx.spawn(async move |view, cx| {
            let result = read.await;
            let _ = view.update(cx, |this, cx| {
                match result {
                    Ok(rules) => this.rules = Some(rules),
                    Err(_) => this.error = true,
                }
                cx.notify();
            });
        })
        .detach();
        Self {
            client,
            key,
            web,
            position,
            focus,
            rules: None,
            input,
            rename: false,
            categories: false,
            busy: false,
            error: false,
        }
    }
    fn save(&mut self, category: Option<String>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(rules) = &self.rules else {
            return;
        };
        let name = self.input.read(cx).value().trim().to_owned();
        if category.is_none() && name.encode_utf16().count() > 80 {
            return;
        }
        let mut apps = Vec::new();
        let web = if self.web {
            let mut draft = rules.websites.clone();
            let Some(mut rule) = draft.cards().into_iter().find(|r| r.identity == self.key) else {
                return;
            };
            if let Some(category) = category {
                rule.category = category;
            } else {
                rule.name = name;
            }
            draft.assign(&rule);
            Some(draft)
        } else {
            let Some(mut rule) = rules.apps.iter().find(|r| r.exe == self.key).cloned() else {
                return;
            };
            if let Some(category) = category {
                rule.category = category;
            } else {
                rule.name = name;
            }
            apps.push(rule);
            None
        };
        self.busy = true;
        self.error = false;
        let write = self
            .client
            .save_classification_rules(apps, web, Vec::new(), Vec::new());
        cx.spawn(async move |view, cx| {
            let result = write.await;
            let _ = view.update(cx, |this, cx| {
                this.busy = false;
                this.error = result.is_err();
                if result.is_ok() {
                    cx.emit(Closed(true));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
impl Render for QuickEdit {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.client.palette(win);
        let locale = self.client.locale.get();
        let tr = |k| text(locale, k);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let panel = quietpro::scaled_content_card(c.border, c.panel, scale)
            .id("quick-edit")
            .track_focus(&self.focus)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if !this.busy {
                    cx.emit(Closed(false));
                }
            }))
            .max_h(px(
                (f32::from(win.viewport_size().height) - 32. * scale).max(100.)
            ))
            .p(px(12. * scale))
            .w(px(if self.rename { 320. } else { 200. }) * scale)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, win, cx| {
                if !this.rename {
                    match e.keystroke.key.as_str() {
                        "down" => {
                            win.focus_next(cx);
                            cx.stop_propagation();
                        }
                        "up" => {
                            win.focus_prev(cx);
                            cx.stop_propagation();
                        }
                        _ => {}
                    }
                }
                if e.keystroke.key == "escape" && !this.busy {
                    cx.emit(Closed(false));
                    cx.stop_propagation();
                }
            }));
        let mut body = quietpro::popover_scroll_body("quick-edit-scroll").gap(px(8. * scale));
        if self.rename {
            body = body
                .child(quietpro::heading(tr("mapping.quickRenameTitle")).text_size(px(16. * scale)))
                .child(quietpro::TextInput::new("quick-name", &self.input, c).scaled(scale))
                .child(
                    quietpro::scaled_text_button(
                        "save-quick-name",
                        tr("common.save"),
                        c,
                        !self.busy && self.rules.is_some(),
                        scale,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.save(None, cx))),
                );
        } else if self.categories {
            if let Some(rules) = &self.rules {
                for (id, name) in &rules.categories {
                    let id = id.clone();
                    body = body.child(
                        quietpro::scaled_text_button(
                            SharedString::from(format!("quick-category-{id}")),
                            name.clone(),
                            c,
                            !self.busy,
                            scale,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.save(Some(id.clone()), cx)),
                        ),
                    );
                }
            }
        } else {
            body = body
                .child(
                    quietpro::scaled_text_button(
                        "quick-rename",
                        tr("mapping.quickRenameTitle"),
                        c,
                        self.rules.is_some(),
                        scale,
                    )
                    .on_click(cx.listener(|this, _, win, cx| {
                        this.rename = true;
                        this.input.update(cx, |input, cx| {
                            input.focus(win, cx);
                            input.select_all(win, cx);
                        });
                        cx.notify();
                    })),
                )
                .child(
                    quietpro::scaled_text_button(
                        "quick-category",
                        tr("mapping.quickSetCategory"),
                        c,
                        self.rules.is_some(),
                        scale,
                    )
                    .on_click(cx.listener(|this, _, win, cx| {
                        this.categories = true;
                        win.focus(&this.focus, cx);
                        cx.notify();
                    })),
                );
        }
        if self.error {
            body = body.child(super::label(tr("mapping.saveFailed")).text_size(px(14. * scale)));
        }
        body = body.child(
            quietpro::scaled_text_button(
                "close-quick-edit",
                tr("common.cancel"),
                c,
                !self.busy,
                scale,
            )
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed(false)))),
        );
        deferred(
            div().absolute().inset_0().child(
                gpui_kit::base::Positioner::side(Bounds::new(self.position, size(px(1.), px(1.))))
                    .placement(gpui_kit::base::Placement::Bottom)
                    .margin(px(8. * scale))
                    .occlude()
                    .child(panel.child(body.test_support()).test_support()),
            ),
        )
        .with_priority(gpui_kit::base::POPUP_PRIORITY)
    }
}

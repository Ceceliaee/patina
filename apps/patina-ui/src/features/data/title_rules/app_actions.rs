use super::super::titles::ROW_HEIGHT;
use super::*;
use gpui_kit::base::{Button, Popup};
use patina_activity_model::window_titles::TitleUsage;
use std::time::Duration;

// Match the other application icons rendered with gpui-base's HoverCard.
const OPEN_DELAY: Duration = Duration::from_millis(600);
const CLOSE_DELAY: Duration = Duration::from_millis(300);

impl DataPage {
    fn open_title_actions(&mut self, target: &(String, String), cx: &mut Context<Self>) {
        let rules = &mut self.titles.rules;
        rules.opening = None;
        rules.closing = None;
        rules.pointer_on_icon = true;
        if rules.flyout.as_ref() != Some(target) {
            rules.pointer_in_card = false;
            rules.flyout = Some(target.clone());
            cx.notify();
        }
    }

    fn hover_title_actions(
        &mut self,
        target: &(String, String),
        over: bool,
        card: bool,
        cx: &mut Context<Self>,
    ) {
        let rules = &mut self.titles.rules;
        if rules.screen.is_some() {
            return;
        }
        if !card && rules.opening.as_ref().is_some_and(|(key, _)| key == target) {
            rules.opening = None;
        }
        if rules.flyout.as_ref() != Some(target) {
            if over && !card {
                let key = target.clone();
                let timer = cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(OPEN_DELAY).await;
                    let _ = view.update(cx, |this, cx| this.open_title_actions(&key, cx));
                });
                rules.opening = Some((target.clone(), timer));
            }
            return;
        }
        if card {
            rules.pointer_in_card = over;
        } else {
            rules.pointer_on_icon = over;
        }
        if over {
            rules.opening = None;
            rules.closing = None;
        } else if !rules.pointer_in_card && !rules.pointer_on_icon {
            let target = target.clone();
            rules.closing = Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(CLOSE_DELAY).await;
                let _ = view.update(cx, |this, cx| {
                    if this.titles.rules.flyout.as_ref() == Some(&target) {
                        this.titles.rules.flyout = None;
                        cx.notify();
                    }
                });
            }));
        }
    }

    pub(in super::super) fn title_app_actions(
        &self,
        idx: usize,
        row: &TitleUsage,
        c: Palette,
        scale: f32,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = (row.app.clone(), row.title.clone());
        let open = self.titles.rules.flyout.as_ref() == Some(&key);
        let focus = win
            .use_keyed_state(("title-app-focus", idx), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let trigger = Button::new(("usage-app-icon", idx))
            .accessibility_label(format!("{} · {}", row.name, row.title))
            .track_focus(&focus)
            .aria_expanded(open)
            .w(px(28. * scale))
            .h(px(ROW_HEIGHT * scale))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .focus_visible(move |s| s.bg(c.track))
            .child(
                quietpro::unframed_app_icon(
                    "icon",
                    row.name.clone(),
                    self.cache
                        .icons
                        .app(&row.app)
                        .and_then(|icon| Some(icon.raster()?.pixels.clone())),
                    quietpro::Icon::AppWindow,
                    c,
                )
                .size(px(quietpro::UNFRAMED_APP_ICON_SIZE * scale))
                .test_support(),
            )
            .on_click(cx.listener({
                let key = key.clone();
                move |this, event: &ClickEvent, win, cx| {
                    this.open_title_actions(&key, cx);
                    if event.is_keyboard() {
                        let focus = if this.titles.report().is_some_and(|r| r.titles_enabled)
                            && !this.titles.saving_policy
                        {
                            &this.titles.rules.capture_action
                        } else {
                            &this.titles.rules.block_action
                        };
                        win.focus(focus, cx);
                    }
                }
            }));
        let wrap = div()
            .id(("title-app-actions", idx))
            .relative()
            .flex_none()
            .on_hover(cx.listener({
                let key = key.clone();
                move |this, over, _, cx| this.hover_title_actions(&key, *over, false, cx)
            }))
            .on_key_down(cx.listener({
                let key = key.clone();
                let focus = focus.clone();
                move |this, e: &KeyDownEvent, win, cx| {
                    if e.keystroke.key == "escape"
                        && this.titles.rules.flyout.as_ref() == Some(&key)
                    {
                        this.titles.rules.close_actions();
                        win.focus(&focus, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }));
        let popup = Popup::new(("title-app-fly", idx), trigger).anchor(Anchor::BottomCenter);
        if !open {
            return wrap.child(popup);
        }
        let block = text(self.client.locale.get(), "data.blockTitle");
        let (app, title) = key.clone();
        let content =
            div()
                .id("usage-app-card")
                .occlude()
                .role(Role::Group)
                .aria_label(row.name.clone())
                .on_hover(cx.listener(move |this, over, _, cx| {
                    this.hover_title_actions(&key, *over, true, cx)
                }))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.titles.rules.close_actions();
                    cx.notify();
                }))
                .child(
                    quietpro::tooltip_surface(c, scale)
                        .id("usage-app-surface")
                        .test_support()
                        .flex_row()
                        .items_center()
                        .gap(px(6. * scale))
                        .py(px(3. * scale))
                        .child(
                            label(row.name.to_owned())
                                .min_w_0()
                                .truncate()
                                .test_support(),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_none()
                                .child(self.title_capture_button(
                                    &row.app,
                                    &row.name,
                                    Some(&self.titles.rules.capture_action),
                                    c,
                                    cx,
                                ))
                                .child(
                                    quietpro::IconControl::new(
                                        "usage-title-block",
                                        format!("{} · {} · {}", block, row.name, row.title),
                                        quietpro::Icon::CircleSlash,
                                    )
                                    .icon_size(px(13.))
                                    .scaled(scale)
                                    .with_tooltip_text(block)
                                    .track_focus(&self.titles.rules.block_action)
                                    .disabled(self.titles.rules.saving)
                                    .button(c)
                                    .on_click(cx.listener(
                                        move |this, _, win, cx| {
                                            this.titles.rules.close_actions();
                                            win.focus(&focus, cx);
                                            this.write_title_rule(
                                                app.clone(),
                                                title.clone(),
                                                TitleRuleEdit::Block {
                                                    clear_history: false,
                                                },
                                                win,
                                                cx,
                                            );
                                        },
                                    )),
                                ),
                        ),
                );
        wrap.child(popup.content(content))
    }
}

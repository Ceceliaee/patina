use super::super::consent::access_key;
use super::{
    Installed, OfficialListing, Route, StoreFocus, Tools, action_button, danger_colors, settings,
    tool_name,
};
use gpui_kit::{base::TestSupportExt, prelude::*, *};
use patina_i18n::{Locale, text};
use quietpro::{CONTENT_INSET, ControlSize, Icon, Palette, SECTION_GROUP_GAP, SUBHEADING_GAP};

// One frame for both views. Only the lists and the article can grow.
pub(super) fn size(viewport: Size<Pixels>, scale: f32) -> Size<Pixels> {
    let edge = px(2. * quietpro::DIALOG_WINDOW_MARGIN * scale);
    Size {
        width: (viewport.width - edge).clamp(px(0.), px(948. * scale)),
        height: (viewport.height - edge).clamp(px(0.), px(592. * scale)),
    }
}

struct Entry<'a> {
    id: &'a str,
    installed: Option<&'a Installed>,
    offer: Option<&'a OfficialListing>,
    official: bool,
    name: String,
    purchase_label: Option<String>,
}

impl Entry<'_> {
    fn metadata(&self, locale: Locale) -> String {
        let source = if self.official {
            "Patina".to_owned()
        } else {
            text(locale, "tools.localPlugin")
        };
        let version = match (self.installed, self.offer) {
            (Some(tool), _) => &tool.manifest.version,
            (None, Some(offer)) => &offer.version,
            (None, None) => unreachable!("entries come from an installation or an offer"),
        };
        let mut meta = format!("{source} · v{version}");
        if self.official && self.purchase_label.is_none() {
            meta.push_str(" · ");
            meta.push_str(&text(locale, "tools.free"));
        }
        if let (Some(_), Some(offer)) = (self.installed, self.offer) {
            meta.push_str(" → v");
            meta.push_str(&offer.version);
        }
        meta
    }

    fn summary(&self, compact: bool, locale: Locale) -> String {
        let key = match self.id {
            "patina.reminders" if compact => "tools.reminderShort",
            "patina.reminders" => "tools.reminderSummary",
            "patina.focus" if compact => "tools.focusShort",
            "patina.focus" => "tools.focusSummary",
            _ => return self.id.to_owned(),
        };
        text(locale, key)
    }

    fn title(&self, detail: bool, colors: Palette, locale: Locale, scale: f32) -> Div {
        let name = if detail {
            quietpro::heading(self.name.clone())
                .aria_level(3)
                .text_size(px(16. * scale))
                .line_height(px(24. * scale))
        } else {
            settings::row_label(self.name.clone(), scale).line_height(px(20. * scale))
        };
        let mut title = div()
            .flex()
            .flex_wrap()
            .items_center()
            .min_w_0()
            .gap(px(SUBHEADING_GAP * scale))
            .child(
                name.id("market-name")
                    .min_w_0()
                    .truncate()
                    .text_color(colors.text),
            );
        let purchase = self
            .purchase_label
            .as_ref()
            .map(|label| (label.clone(), colors.secondary));
        let installed = self.installed.map(|plugin| {
            if plugin.disabled {
                (text(locale, "tools.disabled"), colors.secondary)
            } else {
                (text(locale, "tools.installed"), colors.accent)
            }
        });
        for (state, color) in [installed, purchase].into_iter().flatten() {
            title = title.child(
                quietpro::caption(state, colors)
                    .text_size(px(12. * scale))
                    .min_w_0()
                    .whitespace_normal()
                    .rounded(px(4. * scale))
                    .px(px(4. * scale))
                    .line_height(px(20. * scale))
                    .text_color(color)
                    .bg(color.opacity(0.10)),
            );
        }
        title
    }
}

fn card_focus(id: &str, win: &mut Window, cx: &mut Context<Tools>) -> FocusHandle {
    win.use_keyed_state(
        SharedString::from(format!("market-focus-{id}")),
        cx,
        |_, cx| cx.focus_handle(),
    )
    .read(cx)
    .clone()
}

impl Tools {
    fn market_entries(&self) -> Vec<Entry<'_>> {
        let locale = self.client.locale.get();
        let offers = self.store.available();
        // Offers are deltas. Join updates to their installed plugin, including disabled ones.
        let mut entries = self
            .tools
            .iter()
            .map(|tool| {
                let id = &tool.manifest.id;
                let offer = offers.iter().find(|o| o.id == *id);
                let paid =
                    tool.manifest.requires_service || offer.is_some_and(|o| o.requires_service);
                Entry {
                    id,
                    installed: Some(tool),
                    offer,
                    official: self
                        .store
                        .status
                        .as_ref()
                        .is_some_and(|s| s.official_installed.contains(id)),
                    name: tool_name(tool, locale),
                    purchase_label: self.purchase_label(id, paid),
                }
            })
            .collect::<Vec<_>>();
        for offer in offers {
            if entries.iter().any(|e| e.id == offer.id) {
                continue;
            }
            let name =
                offer
                    .names
                    .get(locale.tag())
                    .cloned()
                    .unwrap_or_else(|| match offer.id.as_str() {
                        "patina.reminders" => text(locale, "tools.remindersTitle"),
                        "patina.focus" => text(locale, "tools.pomodoroTitle"),
                        _ => offer.name.clone(),
                    });
            entries.push(Entry {
                id: &offer.id,
                installed: None,
                offer: Some(offer),
                official: true,
                name,
                purchase_label: self.purchase_label(&offer.id, offer.requires_service),
            });
        }
        entries.sort_by_key(|item| match item.id {
            "patina.reminders" => 0,
            "patina.focus" => 1,
            _ => 2,
        });
        entries
    }

    pub(super) fn back_to_grid(&mut self, cx: &mut Context<Self>) {
        if let Route::Detail(id) = &self.store.route {
            // A narrow detail has no cards. Resolve the focus handle while
            // rendering the restored grid, when its keyed state exists again.
            self.store.focus_card = Some(id.clone());
        }
        self.store.open_browser();
        cx.notify();
    }

    pub(super) fn market_content(
        &mut self,
        width: Pixels,
        focus: &StoreFocus,
        ready: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let focus_card = self.store.focus_card.take();
        let entries = self.market_entries();
        let detail = match &self.store.route {
            Route::Detail(id) => entries.iter().find(|item| item.id == id),
            _ => None,
        };
        let mut content = div()
            .flex()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .text_size(px(14. * scale))
            .line_height(px(20. * scale))
            .font_weight(quietpro::REGULAR_TEXT_WEIGHT);
        if detail.is_none() && focus.back.is_focused(win) {
            // Removing a local-only plugin also removes its detail and card.
            win.focus(&focus.title, cx);
        }
        if entries.is_empty() && !self.busy && self.error.is_none() {
            let failed = self.store.failure == Some("update.checkFailed");
            let message = if self.store.checking {
                "update.checking"
            } else if failed {
                "update.checkFailed"
            } else {
                "tools.noOffers"
            };
            return content
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(SECTION_GROUP_GAP * scale))
                .child(
                    super::super::status_label(text(locale, message))
                        .test_support()
                        .when(failed, |msg| {
                            msg.role(Role::Alert).text_color(colors.danger)
                        }),
                )
                .child(
                    action_button(
                        "retry-market",
                        text(locale, "common.retry"),
                        colors,
                        ready && !self.store.checking,
                        scale,
                    )
                    .on_click(cx.listener(|t, _, win, cx| {
                        // A successful refresh replaces this button with the grid.
                        if let Some(focus) = &t.store_focus {
                            win.focus(&focus.title, cx);
                        }
                        t.check_catalog(cx);
                    })),
                );
        }
        let compact = detail.is_some();
        let narrow = width < px(600. * scale);
        if !compact || !narrow {
            let columns = if compact || width < px(400. * scale) {
                1
            } else if entries.len() <= 2 || width < px(820. * scale) {
                2
            } else {
                4
            };
            let mut grid = div().grid().grid_cols(columns).w_full().flex_none().gap(
                px(if compact {
                    SUBHEADING_GAP
                } else {
                    quietpro::APP_CARD_GAP
                }) * scale,
            );
            for item in &entries {
                let id = item.id.to_owned();
                let is_current = detail.is_some_and(|d| d.id == item.id);
                let handle = card_focus(&id, win, cx);
                if focus_card.as_ref() == Some(&id) {
                    win.focus(&handle, cx);
                }
                let card = quietpro::scaled_choice_card(
                    SharedString::from(format!("market-card-{id}")),
                    item.name.clone(),
                    is_current,
                    ready,
                    colors,
                    scale,
                )
                .track_focus(&handle)
                .aria_selected(is_current)
                .h_auto()
                // The one-pixel choice-card border is painted inside its bounds.
                .p(px(CONTENT_INSET * scale + 1.))
                .when(compact, |card| card.py(px(SUBHEADING_GAP * scale + 1.)))
                .items_start()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .min_w_0()
                        .gap(px(SUBHEADING_GAP * scale))
                        .child(
                            item.title(false, colors, locale, scale)
                                .id("market-title")
                                .test_support(),
                        )
                        .child(
                            div()
                                .id("market-summary")
                                .test_support()
                                .text_size(px(if compact { 12. } else { 14. }) * scale)
                                .font_weight(quietpro::REGULAR_TEXT_WEIGHT)
                                .text_color(colors.secondary)
                                .line_height(px(20. * scale))
                                .whitespace_normal()
                                .child(item.summary(compact, locale)),
                        ),
                )
                .on_click(cx.listener(move |t, _, win, cx| {
                    if is_current {
                        return;
                    }
                    t.store.route = Route::Detail(id.clone());
                    t.store.sample_tab = 0;
                    t.store.failure = None;
                    t.error = None;
                    if let Some(focus) = &t.store_focus {
                        win.focus(&focus.back, cx);
                    }
                    cx.notify();
                }));
                grid = grid.child(card);
            }
            let list = div()
                .id(if compact {
                    "market-rail"
                } else {
                    "market-grid"
                })
                .min_h_0()
                .min_w_0()
                .overflow_y_scroll()
                .when(compact, |d| {
                    d.w(px(264. * scale).min(width * 0.30))
                        .flex_none()
                        .pr(px(SECTION_GROUP_GAP * scale))
                        .border_r_1()
                        .border_color(quietpro::divider_color(colors))
                })
                .when(!compact, |d| d.flex_1())
                .child(grid)
                .test_support();
            content = content.child(list);
        }
        if let Some(entry) = detail {
            content = content.child(self.market_detail(entry, focus, ready, narrow, win, cx));
        }
        content
    }

    fn market_detail(
        &self,
        item: &Entry<'_>,
        focus: &StoreFocus,
        ready: bool,
        narrow: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let tr = |key| text(locale, key);
        let id = item.id;
        let installed = item.installed;
        let metadata = item.metadata(locale);
        let back_label = tr(if self.store.detail_opener.is_some() {
            "tools.backToManager"
        } else {
            "tools.backToList"
        });
        let back = gpui_kit::base::Button::new("market-back")
            .accessibility_label(back_label.clone())
            .disabled(!ready)
            .flex()
            .items_center()
            .gap(px(4. * scale))
            .px(px(4. * scale))
            .h(ControlSize::Medium.height() * scale)
            .rounded(px(8. * scale))
            .text_size(px(12. * scale))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if ready {
                colors.secondary
            } else {
                colors.disabled_text
            })
            .when(ready, |button| {
                button
                    .cursor_pointer()
                    .hover(move |s| s.bg(colors.hover))
                    .focus_visible(move |s| s.bg(colors.track))
            })
            .child(quietpro::glyph(Icon::ChevronLeft, colors.secondary).size(px(14. * scale)))
            .child(back_label)
            .track_focus(&focus.back)
            .on_click(cx.listener(|t, _, win, cx| t.leave_store_view(true, win, cx)));
        let mut actions = quietpro::page_actions().gap(px(8. * scale)).flex_wrap();
        // The installed version can still be free even when an update is paid.
        let locked = installed.is_some_and(|tool| self.manifest_locked(&tool.manifest));
        let offer_locked = item.offer.is_some_and(|offer| self.offer_locked(offer));
        if (locked || offer_locked) && self.account.status.configured {
            let (action, title) = if self.account.status.email.is_none() {
                ("market-login", "tools.accountLogin")
            } else {
                ("market-manage", "tools.accountManage")
            };
            actions = actions.child(
                action_button(action, tr(title), colors, ready, scale).on_click(cx.listener(
                    |t, _, _, cx| {
                        t.manager = false;
                        t.store = Default::default();
                        t.store_focus = None;
                        t.error = None;
                        t.open_plugin_login(cx);
                    },
                )),
            );
        }
        if let Some(tool) = installed.filter(|t| !t.disabled && !locked) {
            let selected = tool.clone();
            actions = actions.child(
                action_button("market-open", tr("tools.openPlugin"), colors, ready, scale)
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.manager = false;
                        t.store = Default::default();
                        t.refresh_pending = t.registry_pending;
                        t.open_plugin(selected.clone(), cx);
                    })),
            );
        }
        // Keep navigation and local examples usable while offers may change.
        let can_change = ready && !self.store.checking;
        if let Some(offer) = item.offer.filter(|_| !offer_locked) {
            actions = actions.child(self.offer_button(
                offer,
                installed.map(|i| i.generation.clone()),
                can_change,
                scale,
                win,
                cx,
            ));
        }
        if let Some(tool) = installed.filter(|_| !locked) {
            let selected = tool.clone();
            let (label, palette) = if tool.disabled {
                ("tools.enablePlugin", colors)
            } else {
                ("tools.disablePlugin", danger_colors(colors))
            };
            actions = actions.child(
                action_button("market-toggle", tr(label), palette, can_change, scale).on_click(
                    cx.listener(move |t, _, _, cx| {
                        t.set_plugin_enabled(&selected, selected.disabled, cx)
                    }),
                ),
            );
        }
        if let Some(tool) = installed {
            actions = actions.child(self.remove_button(tool, can_change, scale, win, cx));
        }
        let mut detail = div()
            .id(SharedString::from(format!("market-detail-{id}")))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .gap(px(SECTION_GROUP_GAP * scale))
            .when(!narrow, |d| d.pl(px(SECTION_GROUP_GAP * scale)))
            .child(div().flex().flex_none().child(back))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(SUBHEADING_GAP * scale))
                    .child(item.title(true, colors, locale, scale))
                    .child(
                        quietpro::caption(metadata.clone(), colors)
                            .text_size(px(12. * scale))
                            .id("market-metadata")
                            .role(Role::Label)
                            .aria_value(metadata)
                            .test_support(),
                    )
                    .child(div().child(item.summary(false, locale)))
                    .child(actions),
            );
        if matches!(id, "patina.reminders" | "patina.focus") {
            detail = detail.child(self.market_example(item, ready, win, cx));
        }
        // Catalog hints cannot assert permissions. For an uninstalled plugin,
        // the signed preview is the first authoritative source.
        if let Some(tool) = installed.filter(|tool| !tool.manifest.capabilities.is_empty()) {
            let mut access = settings::group(tr("tools.access"), colors, scale);
            for cap in &tool.manifest.capabilities {
                access = access.child(
                    quietpro::caption(tr(access_key(*cap)), colors).text_size(px(12. * scale)),
                );
            }
            detail = detail.child(access);
        }
        detail.test_support()
    }

    // These examples are local to the catalog. They must never dispatch a panel,
    // read a user's tasks, or start an uninstalled or disabled plugin.
    fn market_example(
        &self,
        item: &Entry<'_>,
        ready: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = self.client.palette(win);
        let scale = crate::windows::main::MainLayout::for_window(win).scale;
        let locale = self.client.locale.get();
        let tr = |key| text(locale, key);
        let reminder = item.id == "patina.reminders";
        let tab = self.store.sample_tab;
        let (help, options) = if reminder {
            ("tools.reminderExample", ["tools.scheduled", "tools.limits"])
        } else {
            (
                "tools.focusExample",
                ["tools.pomodoro", "native.tools.freeFocusTitle"],
            )
        };
        let view = cx.weak_entity();
        let tabs = quietpro::segmented_with_medium_labels(
            ("market-example-tabs", tr("tools.example")),
            options.into_iter().enumerate().map(|(index, label)| {
                let focus = win
                    .use_keyed_state(("market-example-tab", index), cx, |_, cx| cx.focus_handle())
                    .read(cx)
                    .clone();
                (index, tr(label), None, focus)
            }),
            tab,
            ready,
            colors,
            ControlSize::Medium.scaled(scale),
            move |value, _, cx| {
                let _ = view.update(cx, |t, cx| {
                    t.store.sample_tab = value;
                    cx.notify();
                });
            },
        );
        let mut sample = quietpro::scaled_content_card(colors.border, colors.canvas, scale)
            .flex_none()
            .gap(px(SUBHEADING_GAP * scale))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(SUBHEADING_GAP * scale))
                    .child(settings::row_label(item.name.clone(), scale))
                    .child(tabs),
            );
        let rows = match (reminder, tab) {
            (true, 0) => [
                ("tools.exampleMove", "tools.exampleWeekday"),
                ("tools.exampleReview", "tools.exampleFriday"),
            ],
            (true, _) => [
                ("tools.exampleBrowser", "tools.exampleHour"),
                ("tools.exampleVideo", "tools.exampleHalfHour"),
            ],
            (false, 0) => [
                ("tools.exampleRead", "tools.exampleRounds"),
                ("tools.exampleNotes", "tools.exampleLongRounds"),
            ],
            (false, _) => [
                ("tools.exampleFreeRead", "tools.exampleBreak"),
                ("tools.exampleWrite", "tools.exampleLongBreak"),
            ],
        };
        for (name, time) in rows {
            sample = sample.child(
                quietpro::continuous_frame(px(12. * scale), colors.border, colors.panel)
                    .min_h(px(quietpro::SETTINGS_ROW_HEIGHT * scale))
                    .px(px(CONTENT_INSET * scale + 1.))
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(SUBHEADING_GAP * scale))
                    .child(tr(name))
                    .child(quietpro::caption(tr(time), colors).text_size(px(12. * scale))),
            );
        }
        settings::group(tr("tools.example"), colors, scale)
            .child(div().child(tr(help)))
            .child(sample)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{px, size};

    #[test]
    fn market_scales_the_frame_and_preserves_the_window_margin() {
        let viewport = size(px(1920.), px(1080.));
        assert_eq!(super::size(viewport, 1.), size(px(948.), px(592.)));
        assert_eq!(super::size(viewport, 1.25), size(px(1185.), px(740.)));
        let small = size(px(860.), px(600.));
        let edge = px(2. * quietpro::DIALOG_WINDOW_MARGIN * 1.25);
        assert_eq!(
            super::size(small, 1.25),
            size(small.width - edge, small.height - edge)
        );
    }
}

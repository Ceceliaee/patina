use super::*;
use gpui_kit::base::Button;

pub(super) fn member_panel(
    id: &'static str,
    title: String,
    c: quietpro::Palette,
    scale: f32,
) -> Stateful<Div> {
    scaled_content_card(c.border, c.panel, scale)
        .id(id)
        .role(Role::Group)
        .aria_label(title)
        .w(px(280. * scale))
        .p(px(12. * scale) + px(1.))
        .max_w_full()
        .gap(px(quietpro::CARD_TITLE_GAP * scale))
}

pub(super) fn member_heading(title: String, scale: f32) -> Div {
    div()
        .flex()
        .min_h(ControlSize::Medium.height() * scale)
        .items_center()
        .child(
            quietpro::group_heading(title)
                .text_size(px(14. * scale))
                .line_height(px(20. * scale))
                .flex_1(),
        )
}

pub(super) fn member_list(id: &'static str, scale: f32) -> Stateful<Div> {
    div()
        .id(id)
        .max_h(px(240. * scale))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(4. * scale))
}

pub(super) fn member_row(name: String, scale: f32) -> Div {
    div()
        .flex()
        .h(ControlSize::Medium.height() * scale)
        .flex_none()
        .items_center()
        .child(
            label(name)
                .mr(px(8. * scale))
                .min_w_0()
                .flex_1()
                .truncate()
                .text_size(px(12. * scale)),
        )
}

pub(super) fn main_member_row(
    name: String,
    id: &'static str,
    hint: String,
    c: quietpro::Palette,
    scale: f32,
) -> Div {
    member_row(name, scale).child(quietpro::with_text_tooltip(
        div()
            .id(id)
            .relative()
            .role(Role::Image)
            .aria_label(hint.clone())
            .size(ControlSize::Medium.height() * scale)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(quietpro::glyph(Icon::House, c.secondary).size(px(16. * scale))),
        hint,
        c,
    ))
}

impl Classification {
    pub(super) fn matches_card(&self, card: &Card, query: &str) -> bool {
        query.is_empty()
            || card.matches_query(query)
            || (!card.is_web()
                && self.app_links().iter().any(|(member, parent)| {
                    parent == &card.identity
                        && self
                            .name_rule(&format!("app:{member}"))
                            .is_some_and(|m| m.matches_query(query))
                }))
    }
    pub(super) fn app_links(&self) -> BTreeMap<String, String> {
        let mut links = self
            .rules
            .as_ref()
            .map(|r| r.app_links.clone())
            .unwrap_or_default();
        for (member, edit) in &self.link_edits {
            if let Some(parent) = &edit.parent {
                links.insert(member.clone(), parent.clone());
            } else {
                links.remove(member);
            }
        }
        links
    }

    fn set_app_link(&mut self, member: &str, parent: Option<&str>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.finish_name(cx);
        let links = self.app_links();
        if parent.is_some_and(|p| {
            p == member || links.contains_key(p) || links.values().any(|v| v == member)
        }) {
            return;
        }
        let original = self
            .rules
            .as_ref()
            .and_then(|r| r.app_links.get(member))
            .cloned();
        if original.as_deref() == parent {
            self.link_edits.remove(member);
        } else {
            self.link_edits.insert(
                member.into(),
                patina_activity_model::AppLinkEdit {
                    member: member.into(),
                    parent: parent.map(str::to_owned),
                    original,
                },
            );
        }
        if let Some(parent) = parent {
            let key = format!("app:{parent}");
            if !self.pending.contains_key(&key)
                && let Some(card) = self.name_rule(&key)
            {
                // Persist the observed root name so child records cannot rename the group.
                self.pending.insert(key, card);
            }
        }
        let next = self.app_links();
        for root in links.values() {
            if next.values().any(|p| p == root) {
                continue;
            }
            let key = format!("app:{root}");
            if self
                .pending
                .get(&key)
                .and_then(Card::app_rule)
                .is_some_and(|draft| self.rules.as_ref().is_some_and(|r| r.apps.contains(&draft)))
            {
                self.pending.remove(&key);
            }
        }
        cx.notify();
    }

    fn app_member_policy(&mut self, exe: &str, title: bool, enabled: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(mut card) = self.name_rule(&format!("app:{exe}")) {
            if title {
                card.titles = enabled;
            } else {
                card.track = enabled;
            }
            self.pending.insert(card.key.clone(), card);
            cx.notify();
        }
    }

    pub(super) fn identity_control(
        &self,
        card: &Card,
        titles_enabled: bool,
        c: quietpro::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.client.locale.get();
        let layout = self.grid;
        let site = match &card.source {
            card::Source::Web(site) if site.identity == site.domain => {
                return label(card.identity.clone())
                    .id("app-filename")
                    .text_size(layout.scaled(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.secondary)
                    .into_any_element();
            }
            card::Source::Web(site) => Some(site.clone()),
            card::Source::App(_) => None,
        };
        let is_app = site.is_none();
        let (popup_id, title) = if is_app {
            ("app-links-popup", text(locale, "mapping.linkedApps"))
        } else {
            ("web-members-popup", text(locale, "mapping.webLinks"))
        };
        let key = card.key.clone();
        let parent = card.identity.clone();
        let focus = self.web_group_focus.get(&key).cloned();
        let view = cx.weak_entity();
        gpui_kit::base::Popover::new(popup_id)
            .open(self.web_group.as_ref() == Some(&key))
            .anchor(Anchor::TopLeft)
            .offset(layout.scaled(4.))
            .trigger(
                Button::new("app-filename")
                    .accessibility_label(format!("{title}: {parent}"))
                    .when_some(focus.clone(), |b, f| b.track_focus(&f))
                    .disabled(self.busy)
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_start()
                    .gap(layout.scaled(4.))
                    .text_size(layout.scaled(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.secondary)
                    .line_height(layout.scaled(18.))
                    .cursor_pointer()
                    .focus_visible(move |b| b.bg(c.track))
                    .child(label(parent.clone()).truncate())
                    .when(
                        !is_app || self.app_links().values().any(|p| p == &parent),
                        |b| {
                            b.child(
                                quietpro::glyph(Icon::ChevronDown, c.secondary)
                                    .size(layout.scaled(12.)),
                            )
                        },
                    ),
            )
            .on_open_change(cx.listener(move |t, open: &bool, win, cx| {
                t.finish_name(cx);
                t.color_picker = None;
                t.web_group = open.then(|| key.clone());
                if is_app {
                    t.adding_link = false;
                    t.link_search
                        .update(cx, |input, cx| input.set_value("", win, cx));
                }
                if !open
                    && !t.link_layout.pointer_down
                    && let Some(focus) = &focus
                {
                    win.focus(focus, cx);
                }
                cx.notify();
            }))
            .content(move |_, win, cx| {
                view.update(cx, |t, cx| match &site {
                    Some(site) => t.web_members(site, titles_enabled, c, cx),
                    None => t.app_members(&parent, titles_enabled, c, win, cx),
                })
                .unwrap_or_else(|_| div().into_any_element())
            })
            .into_any_element()
    }

    fn app_members(
        &self,
        parent: &str,
        titles_enabled: bool,
        c: quietpro::Palette,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.client.locale.get();
        let scale = self.grid.scale;
        let links = self.app_links();
        self.link_search.update(cx, |input, cx| {
            input.set_placeholder(text(locale, "mapping.appSearchPlaceholder"), win, cx);
            input.set_disabled(self.busy, cx);
        });
        let query = self.link_search.read(cx).value().trim().to_lowercase();
        let title = text(locale, "mapping.linkedApps");
        let mut body = member_panel("app-link-members", title.clone(), c, scale);
        let mut rows = member_list("app-members-list", scale);
        if self.adding_link {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8. * scale))
                    .child(
                        quietpro::IconControl::new(
                            "back-link-search",
                            text(locale, "mapping.backToLinkedApps"),
                            Icon::ChevronLeft,
                        )
                        .scaled(scale)
                        .disabled(self.busy)
                        .action(
                            c,
                            cx.listener(|t, _, win, cx| {
                                win.focus(&t.focus, cx);
                                t.adding_link = false;
                                t.link_search
                                    .update(cx, |input, cx| input.set_value("", win, cx));
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        quietpro::scaled_search_input(
                            "app-link-search",
                            &self.link_search,
                            text(locale, "mapping.clearSearch"),
                            c,
                            scale,
                            win,
                            cx,
                        )
                        .h(ControlSize::Medium.height() * scale)
                        .flex_1()
                        .min_w_0(),
                    ),
            );
            let mut count = 0;
            for app in self.rules.iter().flat_map(|r| &r.apps) {
                let card = self
                    .name_rule(&format!("app:{}", app.exe))
                    .unwrap_or_else(|| Card::from(app.clone()));
                if app.exe == parent
                    || links.values().any(|p| p == &app.exe)
                    || links.get(&app.exe).is_some_and(|p| p != parent)
                    || !card.matches_query(&query)
                {
                    continue;
                }
                count += 1;
                let member = app.exe.clone();
                let target = parent.to_owned();
                let linked = links.contains_key(&member);
                let icon = quietpro::unframed_app_icon(
                    SharedString::from(format!("link-icon-{member}")),
                    member.clone(),
                    self.icons
                        .get(&member)
                        .and_then(Option::as_ref)
                        .and_then(|i| Some(i.raster()?.pixels.clone())),
                    Icon::AppWindow,
                    c,
                )
                .size(px(quietpro::UNFRAMED_APP_ICON_SIZE * scale));
                rows = rows.child(
                    Button::new(SharedString::from(member.clone()))
                        .accessibility_label(member.clone())
                        .disabled(self.busy || linked)
                        .line_height(px(18. * scale))
                        .flex()
                        .items_center()
                        .gap(px(8. * scale))
                        .h(ControlSize::Medium.height() * scale)
                        .flex_none()
                        .cursor_pointer()
                        .child(icon)
                        .child(
                            label(member.clone())
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12. * scale)),
                        )
                        .child(
                            quietpro::glyph(
                                if linked { Icon::Check } else { Icon::Plus },
                                c.secondary,
                            )
                            .size(px(16. * scale)),
                        )
                        .on_click(cx.listener(move |t, _, win, cx| {
                            t.set_app_link(&member, Some(&target), cx);
                            t.link_search.update(cx, |input, cx| input.focus(win, cx));
                        })),
                );
            }
            if count == 0 {
                rows = rows.child(
                    label(text(locale, "mapping.searchNoResults"))
                        .text_size(px(12. * scale))
                        .text_color(c.secondary),
                );
            }
            body.child(rows).into_any_element()
        } else {
            body = body.child(
                member_heading(title, scale).child(
                    quietpro::IconControl::new(
                        "add-link",
                        text(locale, "mapping.addLinkedApp"),
                        Icon::Plus,
                    )
                    .scaled(scale)
                    .disabled(self.busy)
                    .action(
                        c,
                        cx.listener(|t, _, win, cx| {
                            t.adding_link = true;
                            t.link_search.update(cx, |input, cx| input.focus(win, cx));
                            cx.notify();
                        }),
                    ),
                ),
            );
            rows = rows.child(main_member_row(
                parent.to_owned(),
                "linked-main-app",
                text(locale, "mapping.mainApp"),
                c,
                scale,
            ));
            for (member, _) in links.iter().filter(|(_, p)| *p == parent) {
                let Some(card) = self.name_rule(&format!("app:{member}")) else {
                    continue;
                };
                let title_member = member.clone();
                let track_member = member.clone();
                let unlink_member = member.clone();
                let view = cx.weak_entity();
                let title_view = view.clone();
                let track_view = view.clone();
                rows = rows.child(
                    member_row(member.clone(), scale)
                        .id(SharedString::from(member.clone()))
                        .child(
                            quietpro::IconControl::new(
                                "title",
                                format!(
                                    "{}: {member}",
                                    text(
                                        locale,
                                        if titles_enabled {
                                            "mapping.titleRecorded"
                                        } else {
                                            "mapping.globalTitleDisabled"
                                        }
                                    )
                                ),
                                if card.titles {
                                    Icon::Captions
                                } else {
                                    Icon::CaptionsOff
                                },
                            )
                            .scaled(scale)
                            .disabled(self.busy || !titles_enabled)
                            .toggle(
                                c,
                                card.titles,
                                move |enabled, _, _, cx| {
                                    let _ = title_view.update(cx, |t, cx| {
                                        t.app_member_policy(&title_member, true, enabled, cx)
                                    });
                                },
                            ),
                        )
                        .child(
                            quietpro::IconControl::new(
                                "track",
                                format!("{}: {member}", text(locale, "mapping.excludeStats")),
                                if card.track {
                                    Icon::ListX
                                } else {
                                    Icon::ListPlus
                                },
                            )
                            .scaled(scale)
                            .disabled(self.busy)
                            .toggle(
                                c,
                                !card.track,
                                move |excluded, _, _, cx| {
                                    let _ = track_view.update(cx, |t, cx| {
                                        t.app_member_policy(&track_member, false, !excluded, cx)
                                    });
                                },
                            ),
                        )
                        .child(
                            quietpro::IconControl::new(
                                "unlink",
                                format!("{}: {member}", text(locale, "mapping.unlinkApp")),
                                Icon::X,
                            )
                            .scaled(scale)
                            .disabled(self.busy)
                            .action(c, move |_, win, cx| {
                                let _ = view.update(cx, |t, cx| {
                                    if let Some(source) = t.web_group.clone() {
                                        t.link_layout.regroup(
                                            &source,
                                            format!("app:{unlink_member}"),
                                            &t.list_scroll,
                                            t.grid,
                                        );
                                    }
                                    t.set_app_link(&unlink_member, None, cx);
                                    t.web_group = None;
                                    win.focus(&t.focus, cx);
                                });
                            }),
                        ),
                );
            }
            body.child(rows).into_any_element()
        }
    }
}

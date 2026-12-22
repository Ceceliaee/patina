use super::*;

const VISIBLE_RULES: usize = 7;

impl DataPage {
    pub(super) fn blocked_title_list(
        &self,
        rows: &[BlockedTitle],
        c: Palette,
        win: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let scale = self.layout_scale;
        let locale = self.client.locale.get();
        let tr = move |key| text(locale, key);
        let rules = &self.titles.rules;
        let busy = rules.saving;
        let danger = Palette {
            secondary: c.danger,
            text: c.danger,
            ..c
        };
        let max_height = (win.viewport_size().height - px(150. * scale)).max(px(64. * scale));
        let narrow = win.viewport_size().width < px(500. * scale);
        let mut list = div()
            .id("blocked-title-list")
            .relative()
            .block()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .max_h(max_height)
            .overflow_y_scroll()
            .track_scroll(&rules.scroll);
        // The remaining rows start after the seventh at their normal block position.
        // They extend the scroll area without adding to the dialog's natural height.
        let mut overflow_rows = div().absolute().left_0().right_0();
        #[cfg(feature = "native-tests")]
        {
            let state = if matches!(rules.read_failure, Some(ReadFailure::History)) {
                "blocked-history-error"
            } else if rows
                .iter()
                .take(VISIBLE_RULES)
                .any(|r| r.has_records.is_none())
            {
                "blocked-history-pending"
            } else {
                "blocked-history-ready"
            };
            list = list.role(Role::Group).accessibility_id(state);
        }
        for (idx, row) in rows.iter().enumerate() {
            let unblock = row.clone();
            let mut actions = div().flex().flex_none().items_center().child(
                quietpro::IconControl::new(
                    ("title-rule-unblock", idx),
                    format!("{} · {} · {}", tr("data.unblockTitle"), row.name, row.title),
                    quietpro::Icon::RotateCcw,
                )
                .scaled(scale)
                .with_tooltip_text(tr("data.unblockTitle"))
                .disabled(busy)
                .button(c)
                .on_click(cx.listener(move |this, _, win, cx| {
                    this.write_title_rule(
                        unblock.app.clone(),
                        unblock.title.clone(),
                        TitleRuleEdit::Unblock,
                        win,
                        cx,
                    )
                })),
            );
            for (id, key, icon, edit, enabled) in [
                (
                    "title-rule-purge",
                    "data.clearTitleRecords",
                    quietpro::Icon::BrushCleaning,
                    TitleRuleEdit::ClearHistory,
                    row.has_records == Some(true),
                ),
                (
                    "title-rule-purge-disable",
                    "data.clearTitleAndDisableAppCapture",
                    quietpro::Icon::CaptionsOff,
                    TitleRuleEdit::ClearHistoryAndDisableAppTitles,
                    patina_activity_model::classification::is_classifiable_app(&row.app),
                ),
            ] {
                let purge = row.clone();
                let action = if edit == TitleRuleEdit::ClearHistory && row.has_records.is_none() {
                    let status = if rules.read_failure.is_some() {
                        "data.titleError"
                    } else {
                        "common.loading"
                    };
                    format!("{} · {}", tr(key), tr(status))
                } else {
                    tr(key)
                };
                actions = actions.child(
                    quietpro::IconControl::new(
                        (id, idx),
                        format!("{} · {} · {}", action, row.name, row.title),
                        icon,
                    )
                    .scaled(scale)
                    .with_tooltip_text(action)
                    .disabled(busy || !enabled)
                    .button(danger)
                    .when(
                        rules
                            .last_purge
                            .as_ref()
                            .is_some_and(|(app, title, action)| {
                                app == &row.app && title == &row.title && *action == edit
                            }),
                        |button| button.track_focus(&rules.purge_focus),
                    )
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.titles.rules.last_purge =
                            Some((purge.app.clone(), purge.title.clone(), edit));
                        this.show_title_rule(Screen::Purge(purge.clone(), edit), win, cx);
                    })),
                );
            }
            let item = div()
                .id(("blocked-title-row", idx))
                .test_support()
                .w_full()
                .min_w_0()
                .flex()
                .py(px(8. * scale))
                .gap(px(6. * scale))
                .when(idx > 0, |s| s.border_t_1().border_color(c.border))
                .when(narrow, |s| s.flex_col())
                .when(!narrow, |s| s.items_center())
                .child(
                    self.blocked_title_identity(row, c)
                        .when(!narrow, |s| s.flex_1()),
                )
                .child(actions);
            if idx < VISIBLE_RULES {
                list = list.child(item);
            } else {
                overflow_rows = overflow_rows.child(item);
            }
        }
        let list = list.when(rows.len() > VISIBLE_RULES, |list| list.child(overflow_rows));
        crate::features::page_controls::scrollable_rows(
            "blocked-titles-scroll",
            list,
            (&rules.scroll, px(48. * scale)),
            tr("data.blockedTitles"),
            locale,
            c,
            scale,
        )
        .flex_initial()
        .max_h(max_height)
    }
}

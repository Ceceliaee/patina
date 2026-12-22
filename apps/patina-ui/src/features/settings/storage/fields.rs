use super::*;
const FIELD_GROUPS: [(&str, &[&str]); 6] = [
    (
        "export.groupActivity",
        &[
            "record_type",
            "start_time",
            "end_time",
            "duration_ms",
            "duration_minutes",
            "local_date",
            "weekday",
            "start_hour",
        ],
    ),
    (
        "export.groupApps",
        &[
            "app_name",
            "exe_name",
            "window_title",
            "session_id",
            "continuity_group_start_time",
        ],
    ),
    (
        "export.groupWeb",
        &[
            "domain",
            "normalized_domain",
            "url",
            "page_title",
            "web_segment_id",
            "browser_client_id",
            "browser_kind",
            "browser_exe_name",
            "favicon_url",
            "web_source",
        ],
    ),
    (
        "export.groupClassification",
        &["category", "category_id", "category_color"],
    ),
    ("export.groupAnalysis", &["local_week", "local_month"]),
    (
        "export.groupAudit",
        &["source_key", "source_name", "created_at", "updated_at"],
    ),
];

#[derive(IntoElement)]
pub(super) struct FieldGroups(pub(super) WeakEntity<StorageCard>);

impl RenderOnce for FieldGroups {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0
            .update(cx, |storage, cx| {
                storage.field_groups(
                    storage.client.palette(win),
                    MainLayout::for_window(win).scale,
                    cx,
                )
            })
            .unwrap_or_else(|_| div())
    }
}

impl StorageCard {
    pub(super) fn finish_fields(&mut self, apply: bool, win: &mut Window, cx: &mut Context<Self>) {
        if let Some((columns, focus)) = self.field_draft.take() {
            if !apply {
                self.columns = columns;
            } else {
                self.columns = ALL_EXPORT_FIELDS
                    .iter()
                    .filter(|key| self.columns.iter().any(|selected| selected == **key))
                    .map(|key| (*key).to_owned())
                    .collect();
            }
            if apply {
                self.remember_export(cx);
            }
            self.view = View::Export;
            win.focus(focus.as_ref().unwrap_or(&self.dialog_content_focus), cx);
            cx.notify();
        }
    }
    fn field_groups(&self, c: quietpro::Palette, scale: f32, cx: &Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(12. * scale));
        if self.columns.is_empty() {
            body = body.child(
                label(self.tr("export.configFieldsEmpty"))
                    .text_color(c.danger)
                    .role(Role::Status),
            );
        }
        for (index, &(title_key, fields)) in FIELD_GROUPS.iter().enumerate() {
            let title = self.tr(title_key);
            let count = fields
                .iter()
                .filter(|key| self.columns.iter().any(|selected| selected == **key))
                .count();
            let all = count == fields.len();
            let expanded = self.expanded_field_groups[index];
            let group_view = cx.weak_entity();
            let header = div()
                .flex()
                .items_center()
                .gap(px(8. * scale))
                .child(
                    settings_group_heading(title.clone(), scale)
                        .id("field-group-title")
                        .flex_1(),
                )
                .child(
                    label(format!("{count}/{}", fields.len()))
                        .text_size(px(12. * scale))
                        .text_color(c.secondary),
                )
                .child(
                    quietpro::scaled_checkbox(
                        "select-group",
                        format!(
                            "{} ･ {title}",
                            self.tr(if all {
                                "export.deselectGroupFields"
                            } else {
                                "export.selectGroupFields"
                            })
                        ),
                        all,
                        count > 0 && !all,
                        !self.busy,
                        c,
                        scale,
                    )
                    .on_change(move |_, _, _, cx| {
                        let _ = group_view.update(cx, |s, cx| {
                            s.columns.retain(|key| !fields.contains(&key.as_str()));
                            if !all {
                                s.columns.extend(fields.iter().map(|key| (*key).to_owned()));
                            }
                            cx.notify();
                        });
                    }),
                )
                .child(
                    IconControl::new(
                        "expand-group",
                        format!(
                            "{} ･ {title}",
                            self.tr(if expanded {
                                "export.collapseFieldGroup"
                            } else {
                                "export.expandFieldGroup"
                            })
                        ),
                        if expanded {
                            Icon::ChevronUp
                        } else {
                            Icon::ChevronDown
                        },
                    )
                    .scaled(scale)
                    .disabled(self.busy)
                    .button(c)
                    .aria_expanded(expanded)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.expanded_field_groups[index] = !expanded;
                        cx.notify();
                    })),
                );
            let mut group = scaled_content_card(c.border, c.panel, scale)
                .id(title_key)
                .p(px(12. * scale + 1.))
                .when(!expanded, |card| {
                    card.h(px(48. * scale)).py_0().justify_center()
                })
                .gap(px(12. * scale))
                .flex_none()
                .child(header);
            if expanded {
                let mut rows = div().flex().flex_col().gap_0();
                for (field_index, &key) in fields.iter().enumerate() {
                    let checked = self.columns.iter().any(|selected| selected == key);
                    let name = self.tr(&format!("export.fields.{key}.label"));
                    let field_view = cx.weak_entity();
                    rows = rows.child(
                        quietpro::scaled_field_row(field_index, fields.len(), c, scale)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_x(px(8. * scale))
                                    .text_color(if self.busy { c.disabled_text } else { c.text })
                                    .child(
                                        label(name.clone()).text_size(px(14. * scale)).flex_none(),
                                    )
                                    .child(
                                        label(self.tr(&format!("export.fields.{key}.desc")))
                                            .text_size(px(12. * scale))
                                            .min_w_0()
                                            .truncate()
                                            .text_color(c.secondary),
                                    ),
                            )
                            .child(
                                quietpro::scaled_checkbox(
                                    key, name, checked, false, !self.busy, c, scale,
                                )
                                .on_change(move |_, _, _, cx| {
                                    let _ = field_view.update(cx, |s, cx| {
                                        s.columns.retain(|selected| selected != key);
                                        if !checked {
                                            s.columns.push(key.to_owned());
                                        }
                                        cx.notify();
                                    });
                                }),
                            ),
                    );
                }
                group = group.child(rows);
            }
            body = body.child(group);
        }

        body
    }
}

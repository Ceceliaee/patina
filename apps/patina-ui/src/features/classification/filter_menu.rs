use super::{Classification, sorting::SORT_CHOICES};
use gpui_kit::{div, prelude::*};
use patina_activity_model::{text, views::preferences::ClassificationAppSort};
use quietpro::{Dropdown, Icon, Palette};
use std::rc::Rc;

impl Classification {
    pub(super) fn search_actions(
        &self,
        categories: &[(String, String)],
        category_ids: Rc<[String]>,
        colors: Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let locale = self.client.locale.get();
        let tr = |key| text(locale, key);
        let category = category_ids
            .iter()
            .position(|id| self.category_filter.as_ref() == Some(id))
            .map_or(0, |i| i + 1);
        let choices = std::iter::once(tr("mapping.filters.all"))
            .chain(categories.iter().map(|(_, name)| name.clone()))
            .enumerate();
        let view = cx.weak_entity();
        let filter = Dropdown::new(
            "category-filter",
            tr("mapping.categoryFilter"),
            choices,
            category,
            colors,
            move |index, _, cx| {
                let _ = view.update(cx, |t, cx| {
                    t.category_filter = index
                        .checked_sub(1)
                        .and_then(|i| category_ids.get(i))
                        .cloned();
                    cx.notify();
                });
            },
        )
        .icon(Icon::Funnel, category != 0);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_0()
            .child(if self.web {
                filter
            } else {
                filter.with_tooltip()
            })
            .when(!self.web, |row| {
                let sort = self.client.navigation.get().classification_app_sort;
                let view = cx.weak_entity();
                row.child(
                    Dropdown::new(
                        "app-sort",
                        tr("mapping.appSort"),
                        SORT_CHOICES.map(|(value, key)| (value, tr(key))),
                        sort,
                        colors,
                        move |value, _, cx| {
                            let _ = view.update(cx, |t, cx| t.select_app_sort(value, cx));
                        },
                    )
                    .icon(
                        Icon::ArrowDownWideNarrow,
                        sort != ClassificationAppSort::DisplayName,
                    )
                    .with_tooltip(),
                )
            })
    }
}

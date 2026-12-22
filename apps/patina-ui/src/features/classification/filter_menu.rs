use super::{Classification, sorting::sort_choices};
use gpui_kit::{div, prelude::*};
use patina_activity_model::text;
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
        let trigger_size = quietpro::ControlSize::Medium.scaled(self.grid.scale);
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
        .trigger_size(trigger_size)
        .icon(Icon::Funnel, category != 0);
        let web = self.web;
        let sort = self.client.navigation.get().classification_sort(web);
        let view = cx.weak_entity();
        let sort_menu = Dropdown::new(
            if web { "web-sort" } else { "app-sort" },
            tr(if web {
                "mapping.webSort"
            } else {
                "mapping.appSort"
            }),
            sort_choices(web).map(|(value, key)| (value, tr(key))),
            sort,
            colors,
            move |value, _, cx| {
                let _ = view.update(cx, |t, cx| t.select_sort(web, value, cx));
            },
        )
        .trigger_size(trigger_size)
        .icon(Icon::ArrowDownWideNarrow, false)
        .with_tooltip();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_0()
            .child(filter.with_tooltip())
            .child(sort_menu)
    }
}

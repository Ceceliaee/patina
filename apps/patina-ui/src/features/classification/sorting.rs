use super::{Classification, category_manager::compare_names};
use gpui_kit::{Context, Task, point, px};
use patina_activity_model::{
    ClassificationAppUsage, Locale, views::preferences::ClassificationAppSort as Sort,
};
use std::{cmp::Ordering, collections::BTreeMap};

pub(super) const SORT_CHOICES: [(Sort, &str); 5] = [
    (Sort::DisplayName, "mapping.sortDisplayName"),
    (Sort::RecentlyUsed, "mapping.sortRecentlyUsed"),
    (Sort::ActiveDays, "data.appTrendActiveDays"),
    (Sort::TotalUsage, "mapping.sortTotalUsage"),
    (Sort::ProgramName, "mapping.sortProgramName"),
];

type Usage = BTreeMap<String, ClassificationAppUsage>;

fn uses_history(sort: Sort) -> bool {
    matches!(
        sort,
        Sort::RecentlyUsed | Sort::ActiveDays | Sort::TotalUsage
    )
}

#[derive(Default)]
pub(super) struct AppSorting {
    applied: Sort,
    usage: Option<Usage>,
    read: Option<Task<()>>,
    pub(super) failed: bool,
}

impl Classification {
    pub(super) fn select_app_sort(&mut self, sort: Sort, cx: &mut Context<Self>) {
        if self.client.navigation.get().classification_app_sort != sort || self.sorting.failed {
            self.client.set_classification_app_sort(sort);
            self.sorting.failed = false;
            self.list_scroll.set_offset(point(px(0.), px(0.)));
            self.prepare_panel(cx);
            cx.notify();
        }
    }

    pub(super) fn prepare_app_sort(&mut self, cx: &mut Context<Self>) -> bool {
        let sort = self.client.navigation.get().classification_app_sort;
        if !uses_history(sort) || self.sorting.usage.is_some() {
            self.sorting.applied = sort;
            return true;
        }
        if self.sorting.failed {
            return true;
        }
        if self.sorting.read.is_none() {
            let read = self.client.classification_app_usage();
            self.sorting.read = Some(cx.spawn(async move |page, cx| {
                let result = read.await;
                let _ = page.update(cx, |page, cx| {
                    page.sorting.read = None;
                    match result {
                        Ok(usage) => page.sorting.usage = Some(usage),
                        Err(_) => {
                            page.sorting.failed =
                                uses_history(page.client.navigation.get().classification_app_sort)
                        }
                    }
                    if !page.cache.web {
                        page.prepare_panel(cx);
                    }
                    cx.notify();
                });
            }));
        }
        false
    }
}

impl AppSorting {
    pub(super) fn comparator<'a>(
        &'a self,
        locale: Locale,
        links: &'a BTreeMap<String, String>,
    ) -> impl Fn((&str, &str), (&str, &str)) -> Ordering + 'a {
        let mut groups = BTreeMap::new();
        if let Some(usage) = &self.usage
            && uses_history(self.applied)
        {
            for (member, parent) in links {
                if let Some(child) = usage.get(member) {
                    let group = groups
                        .entry(parent.as_str())
                        .or_insert_with(|| usage.get(parent).copied().unwrap_or_default());
                    group.last_used_ms = group.last_used_ms.max(child.last_used_ms);
                    group.active_days_mask |= child.active_days_mask;
                    group.total_ms = group.total_ms.saturating_add(child.total_ms);
                }
            }
        }
        move |(a_name, a_exe), (b_name, b_exe)| {
            let metric = |exe: &str| {
                let usage = groups
                    .get(exe)
                    .or_else(|| self.usage.as_ref()?.get(exe))
                    .copied()
                    .unwrap_or_default();
                match self.applied {
                    Sort::RecentlyUsed => usage.last_used_ms,
                    Sort::ActiveDays => Some(i64::from(usage.active_days_mask.count_ones())),
                    Sort::TotalUsage => Some(usage.total_ms),
                    _ => None,
                }
            };
            match self.applied {
                Sort::DisplayName => Ordering::Equal,
                Sort::ProgramName => compare_names(locale, a_exe, b_exe),
                _ => metric(b_exe).cmp(&metric(a_exe)),
            }
            .then_with(|| compare_names(locale, a_name, b_name))
            .then_with(|| a_exe.cmp(b_exe))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_programs_share_active_days_and_add_their_time() {
        let sample = |last_used, days, total| ClassificationAppUsage {
            last_used_ms: Some(last_used),
            active_days_mask: days,
            total_ms: total,
        };
        let mut sorting = AppSorting {
            usage: Some(BTreeMap::from([
                ("editor.exe".into(), sample(8, 0b0101, 12)),
                ("helper.exe".into(), sample(13, 0b1100, 10)),
                ("player.exe".into(), sample(10, 0b1111, 19)),
            ])),
            ..Default::default()
        };
        let links = BTreeMap::from([("helper.exe".into(), "editor.exe".into())]);
        for (sort, expected) in [
            (Sort::RecentlyUsed, Ordering::Less),
            (Sort::ActiveDays, Ordering::Greater),
            (Sort::TotalUsage, Ordering::Less),
        ] {
            sorting.applied = sort;
            let compare = sorting.comparator(Locale::EnUs, &links);
            assert_eq!(
                compare(("Editor", "editor.exe"), ("Player", "player.exe")),
                expected
            );
            assert_eq!(
                compare(("Player", "player.exe"), ("Empty", "empty.exe")),
                Ordering::Less
            );
        }
    }
}

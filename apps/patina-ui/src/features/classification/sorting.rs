use super::{Classification, category_manager::compare_names};
use gpui_kit::{Context, Task, point, px};
use patina_activity_model::{
    ClassificationRules, ClassificationUsage, Locale, WebsiteRule,
    views::preferences::ClassificationSort as Sort,
};
use std::{cmp::Ordering, collections::BTreeMap};

pub(super) fn sort_choices(web: bool) -> [(Sort, &'static str); 5] {
    [
        (Sort::DisplayName, "mapping.sortDisplayName"),
        (Sort::RecentlyUsed, "mapping.sortRecentlyUsed"),
        (Sort::ActiveDays, "data.appTrendActiveDays"),
        (Sort::TotalUsage, "mapping.sortTotalUsage"),
        (
            Sort::Identifier,
            if web {
                "mapping.sortDomain"
            } else {
                "mapping.sortProgramName"
            },
        ),
    ]
}

type Usage = BTreeMap<String, ClassificationUsage>;

fn uses_history(sort: Sort) -> bool {
    matches!(
        sort,
        Sort::RecentlyUsed | Sort::ActiveDays | Sort::TotalUsage
    )
}

#[derive(Default)]
pub(super) struct Sorting {
    applied: Sort,
    usage: Option<Usage>,
    read: Option<Task<()>>,
    pub(super) failed: bool,
}

impl Classification {
    pub(super) fn sorting(&self, web: bool) -> &Sorting {
        if web {
            &self.web_sorting
        } else {
            &self.app_sorting
        }
    }

    pub(super) fn sorting_mut(&mut self, web: bool) -> &mut Sorting {
        if web {
            &mut self.web_sorting
        } else {
            &mut self.app_sorting
        }
    }

    pub(super) fn select_sort(&mut self, web: bool, sort: Sort, cx: &mut Context<Self>) {
        if self.client.navigation.get().classification_sort(web) != sort || self.sorting(web).failed
        {
            self.client.set_classification_sort(web, sort);
            self.sorting_mut(web).failed = false;
            self.list_scroll.set_offset(point(px(0.), px(0.)));
            self.prepare_panel(cx);
            cx.notify();
        }
    }

    pub(super) fn refresh_web_sort(&mut self, cx: &mut Context<Self>) {
        let sort = self.client.navigation.get().classification_web_sort;
        self.web_sorting = Sorting::default();
        if !uses_history(sort) {
            self.web_sorting.applied = sort;
        } else if self.cache.web {
            self.prepare_panel(cx);
        }
    }

    pub(super) fn prepare_sort(
        &mut self,
        rules: &ClassificationRules,
        cx: &mut Context<Self>,
    ) -> bool {
        let web = self.cache.web;
        let sort = self.client.navigation.get().classification_sort(web);
        let sorting = self.sorting_mut(web);
        if !uses_history(sort) || sorting.usage.is_some() {
            sorting.applied = sort;
            return true;
        }
        if sorting.failed {
            return true;
        }
        if sorting.read.is_none() {
            let owners = web.then(|| {
                let mut owners = BTreeMap::new();
                for card in self.panel_websites(rules) {
                    for member in card.member_rules.into_iter().filter(|m| m.track) {
                        owners.insert(member.domain, card.identity.clone());
                    }
                }
                owners
            });
            let read = self.client.classification_usage(owners);
            self.sorting_mut(web).read = Some(cx.spawn(async move |page, cx| {
                let result = read.await;
                let _ = page.update(cx, |page, cx| {
                    let selected = page.client.navigation.get().classification_sort(web);
                    let sorting = page.sorting_mut(web);
                    sorting.read = None;
                    match result {
                        Ok(usage) => sorting.usage = Some(usage),
                        Err(_) => sorting.failed = uses_history(selected),
                    }
                    if page.cache.web == web {
                        page.prepare_panel(cx);
                    }
                    cx.notify();
                });
            }));
        }
        false
    }
}

impl Sorting {
    fn metric(&self, usage: Option<&ClassificationUsage>) -> Option<i64> {
        let usage = usage.copied().unwrap_or_default();
        match self.applied {
            Sort::RecentlyUsed => usage.last_used_ms,
            Sort::ActiveDays => Some(i64::from(usage.active_days_mask.count_ones())),
            Sort::TotalUsage => Some(usage.total_ms),
            _ => None,
        }
    }

    pub(super) fn sort_websites(&self, cards: &mut [WebsiteRule], locale: Locale) {
        let metric = |site: &WebsiteRule| {
            self.metric(self.usage.as_ref().and_then(|u| u.get(&site.identity)))
        };
        cards.sort_by(|a, b| {
            match self.applied {
                Sort::DisplayName => Ordering::Equal,
                Sort::Identifier => compare_names(locale, &a.domain, &b.domain),
                _ => metric(b).cmp(&metric(a)),
            }
            .then_with(|| compare_names(locale, &a.name, &b.name))
            .then_with(|| a.domain.cmp(&b.domain))
            .then_with(|| a.identity.cmp(&b.identity))
        });
    }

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
            let metric =
                |exe: &str| self.metric(groups.get(exe).or_else(|| self.usage.as_ref()?.get(exe)));
            match self.applied {
                Sort::DisplayName => Ordering::Equal,
                Sort::Identifier => compare_names(locale, a_exe, b_exe),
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
        let sample = |last_used, days, total| ClassificationUsage {
            last_used_ms: Some(last_used),
            active_days_mask: days,
            total_ms: total,
        };
        let mut sorting = Sorting {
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

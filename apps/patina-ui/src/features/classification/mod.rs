use quietpro::{
    APP_CARD_GAP, heading, page_actions, scaled_content_card, scaled_page, scaled_page_title_row,
    scaled_text_button,
};
mod card;
mod category_manager;
use card::Card;
mod color_picker;
mod filter_menu;
mod layout;
mod links;
mod presentation;
mod sorting;
use presentation::CardIcons;
pub(crate) use presentation::{ClassificationCache, PressedClassification};
mod web;

use crate::features::source_icon::cache::SourceIcon;
use crate::{
    client::Client,
    features::page_controls::{label, save_status, scrollable_rows},
};
use gpui_kit::{
    base::TestSupportExt,
    base::input::{InputAccessibility, InputEvent, InputState},
    prelude::*,
    *,
};
use patina_activity_model::{ClassificationRules, text};
use patina_desktop_protocol::RequestError;
use quietpro::{ButtonSizeExt, ControlSize, Icon};
use std::{collections::BTreeMap, rc::Rc};
pub(crate) struct Classification {
    focus: FocusHandle,
    client: Rc<Client>,
    rules: Option<Rc<ClassificationRules>>,
    app_sorting: sorting::Sorting,
    web_sorting: sorting::Sorting,
    cache: ClassificationCache,
    read: Option<Task<()>>,
    preparing: Option<Task<()>>,
    icons: Rc<CardIcons>,
    saved_reload: bool,
    external_pending: bool,
    pending: BTreeMap<String, Card>,
    search: Entity<InputState>,
    editing_name: Option<String>,
    rename_focus: BTreeMap<String, FocusHandle>,
    category_edits: BTreeMap<String, patina_activity_model::CategoryEdit>,
    category_manager: bool,
    category_editing: bool,
    category_confirmation: Option<(String, String)>,
    category_picker: Option<(String, Entity<color_picker::ColorPicker>)>,
    category_focus: BTreeMap<String, FocusHandle>,
    category_title_focus: FocusHandle,
    category_editor_focus: FocusHandle,
    category_trigger_focus: FocusHandle,
    category_cancel_focus: FocusHandle,
    category_id: Option<String>,
    category_name: Entity<InputState>,
    category_filter: Option<String>,
    color_picker: Option<(String, Entity<color_picker::ColorPicker>)>,
    color_focus: BTreeMap<String, FocusHandle>,
    color_format: usize,

    name: Entity<InputState>,
    web: bool,
    web_draft: Option<patina_activity_model::WebsiteRuleDraft>,
    web_group: Option<String>,
    web_group_focus: BTreeMap<String, FocusHandle>,
    link_edits: BTreeMap<String, patina_activity_model::AppLinkEdit>,
    adding_link: bool,
    link_layout: layout::LinkLayout,
    list_scroll: ScrollHandle,
    virtual_scroll: UniformListScrollHandle,
    grid: layout::RuleGrid,
    link_search: Entity<InputState>,
    requested_web: Option<bool>,
    search_web: Option<bool>,
    mode_focus: [FocusHandle; 2],
    filter: usize,
    filter_focus: [FocusHandle; 4],
    busy: bool,
    load_failed: bool,
    save_error: Option<RequestError>,
    deleting: Option<Card>,
    delete_failed: bool,
    delete_impact: Option<patina_activity_model::DeletionImpact>,
    delete_cancel: FocusHandle,
    delete_focus: BTreeMap<String, FocusHandle>,
}
impl Classification {
    pub(crate) fn new(
        client: Rc<Client>,
        cache: ClassificationCache,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let cache = cache.for_client(&client);
        cx.on_release(|page, cx| page.replace_icons(Rc::default(), cx))
            .detach();
        let field = |key: &str, win: &mut Window, cx: &mut Context<Self>| {
            let label = text(client.locale.get(), key);
            cx.new(|cx| {
                let mut f = InputState::new(win, cx);
                f.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput)).with_label(Some(label.into())),
                );
                f
            })
        };
        let category_name = field("mapping.renameCategoryPlaceholder", win, cx);
        let search = field("mapping.appSearchPlaceholder", win, cx);
        search.update(cx, |input, cx| {
            input.set_placeholder(
                text(client.locale.get(), "mapping.appSearchPlaceholder"),
                win,
                cx,
            );
        });
        cx.observe(&category_name, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&category_name, win, |this, _, event, win, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.accept_category_name(win, cx);
            }
        })
        .detach();
        let link_search = field("mapping.addLinkedApp", win, cx);
        cx.observe(&link_search, |_, _, cx| cx.notify()).detach();
        let name = field("mapping.editAppName", win, cx);
        for input in [&name, &category_name] {
            cx.subscribe(input, |_, _, event, cx| {
                if matches!(event, InputEvent::Focus | InputEvent::Blur) {
                    cx.notify();
                }
            })
            .detach();
        }
        name.update(cx, |input, cx| {
            input.set_validator(|value, _| value.trim().encode_utf16().count() <= 80, cx)
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&name, win, |this, input, event, win, cx| match event {
            InputEvent::PressEnter { .. } => {
                if let Some(exe) = this.finish_name(cx) {
                    this.focus_rename(&exe, win, cx);
                }
            }
            InputEvent::Blur if !input.read(cx).focus_handle(cx).is_focused(win) => {
                this.finish_name(cx);
            }
            _ => {}
        })
        .detach();
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&search, |_, _, event, cx| {
            if matches!(
                event,
                gpui_kit::base::input::InputEvent::Focus | gpui_kit::base::input::InputEvent::Blur
            ) {
                cx.notify();
            }
        })
        .detach();
        let virtual_scroll = UniformListScrollHandle::new();
        let list_scroll = virtual_scroll.0.borrow().base_handle.clone();
        let mut this = Self {
            focus: cx.focus_handle(),
            client,
            rules: None,
            app_sorting: Default::default(),
            web_sorting: Default::default(),
            read: None,
            cache,
            preparing: None,
            icons: Rc::default(),
            saved_reload: false,
            external_pending: false,
            pending: BTreeMap::new(),
            search,
            editing_name: None,
            rename_focus: BTreeMap::new(),
            category_name,
            category_manager: false,
            category_editing: false,
            category_confirmation: None,
            category_picker: None,
            category_focus: BTreeMap::new(),
            category_title_focus: cx.focus_handle(),
            category_editor_focus: cx.focus_handle(),
            category_trigger_focus: cx.focus_handle(),
            category_cancel_focus: cx.focus_handle(),
            category_id: None,
            category_edits: BTreeMap::new(),
            category_filter: None,
            color_picker: None,
            color_focus: BTreeMap::new(),
            color_format: 0,
            name,
            web: false,
            web_draft: None,
            web_group: None,
            web_group_focus: BTreeMap::new(),
            link_edits: BTreeMap::new(),
            adding_link: false,
            link_layout: layout::LinkLayout::default(),
            list_scroll,
            virtual_scroll,
            grid: layout::RuleGrid::for_window(win),
            link_search,
            requested_web: None,
            search_web: None,
            mode_focus: std::array::from_fn(|_| cx.focus_handle()),
            filter: 0,
            filter_focus: std::array::from_fn(|_| cx.focus_handle()),
            busy: false,
            load_failed: false,
            save_error: None,
            deleting: None,
            delete_failed: false,
            delete_impact: None,
            delete_cancel: cx.focus_handle(),
            delete_focus: BTreeMap::new(),
        };
        this.prepare_panel(cx);
        this.reload(cx);
        this
    }
    fn name_rule(&self, key: &str) -> Option<Card> {
        self.pending.get(key).cloned().or_else(|| {
            let rules = self.rules.as_ref()?;
            rules
                .apps
                .iter()
                .cloned()
                .map(Card::from)
                .chain(self.websites().into_iter().map(Card::from))
                .find(|card| card.key == key)
        })
    }
    fn accepts_category(&self, tracked: bool, category: &str) -> bool {
        self.category_filter
            .as_deref()
            .is_none_or(|filter| filter == category)
            && match self.filter {
                1 => tracked && category != "other",
                2 => tracked && category == "other",
                3 => !tracked,
                _ => tracked,
            }
    }
    fn finish_name(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let exe = self.editing_name.take()?;
        let name = self.name.read(cx).value().trim().to_owned();
        if let Some(mut rule) = self.name_rule(&exe)
            && rule.name != name
        {
            rule.name = name;
            self.pending.insert(exe.clone(), rule);
        }
        cx.notify();
        Some(exe)
    }
    fn focus_rename(&self, exe: &str, win: &mut Window, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_lowercase();
        if self.name_rule(exe).is_some_and(|a| a.matches_query(&query)) {
            if let Some(focus) = self.rename_focus.get(exe) {
                win.focus(focus, cx);
            }
        } else {
            self.search.update(cx, |input, cx| input.focus(win, cx));
        }
    }
    pub(crate) fn external_change(&mut self, cx: &mut Context<Self>) {
        self.external_pending = !self.can_background_install(cx);
        if !self.external_pending {
            self.reload(cx);
        }
    }
    pub(crate) fn dirty(&self, cx: &App) -> bool {
        self.has_unsaved_changes(cx) || (self.busy && !self.saved_reload)
    }
    pub(crate) fn can_background_install(&self, cx: &App) -> bool {
        !self.dirty(cx)
            && self.editing_name.is_none()
            && !self.category_manager
            && self.color_picker.is_none()
            && self.deleting.is_none()
            && !self.adding_link
    }
    pub(crate) fn saving(&self) -> bool {
        self.busy && !self.saved_reload
    }
    pub(crate) fn discard(&mut self, cx: &mut Context<Self>) {
        self.pending.clear();
        self.web_draft = None;
        self.refresh_web_sort(cx);
        self.web_group = None;
        self.link_edits.clear();
        self.category_edits.clear();
        self.editing_name = None;
        self.color_picker = None;
        if self.save_error.take().is_some() || self.external_pending {
            self.external_pending = false;
            self.reload(cx);
        }
        cx.notify();
    }
    pub(crate) fn has_unsaved_changes(&self, cx: &App) -> bool {
        if self.saved_reload {
            return false;
        }
        let mut websites = self.website_draft();
        if let Some(key) = &self.editing_name
            && let Some(mut rule) = self.name_rule(key).and_then(|card| card.web_rule())
            && let Some(draft) = &mut websites
        {
            rule.name = self.name.read(cx).value().trim().into();
            draft.assign(&rule);
        }
        websites.is_some_and(|d| d.dirty())
            || !self.link_edits.is_empty()
            || self.rules.as_ref().is_some_and(|rules| {
                rules.apps.iter().any(|saved| {
                    let key = format!("app:{}", saved.exe);
                    let mut draft = self
                        .pending
                        .get(&key)
                        .and_then(Card::app_rule)
                        .unwrap_or_else(|| saved.clone());
                    if self.editing_name.as_ref() == Some(&key) {
                        draft.name = self.name.read(cx).value().trim().into();
                    }
                    draft != *saved
                })
            })
            || self.category_edits.values().any(|e| {
                if e.replacement.is_some() {
                    return e.previous.is_some();
                }
                e.previous.as_ref() != Some(&e.label)
                    || e.color.as_ref().is_some_and(|color| {
                        let before = e
                            .previous_color
                            .clone()
                            .unwrap_or_else(|| self.default_category_color(&e.id));
                        let after = if color.is_empty() {
                            self.default_category_color(&e.id)
                        } else {
                            color.clone()
                        };
                        !before.eq_ignore_ascii_case(&after)
                    })
            })
    }
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        if self.saved_reload && self.load_failed && self.read.is_none() {
            self.reload(cx);
            return;
        }
        if self.busy {
            return;
        }
        self.finish_name(cx);
        self.color_picker = None;
        self.busy = true;
        let write = self.client.save_classification_rules(
            self.pending
                .values()
                .map(|a| self.effective_rule(a))
                .filter_map(|a| a.app_rule())
                .collect(),
            self.website_draft(),
            self.link_edits.values().cloned().collect(),
            self.category_edits.values().cloned().collect(),
        );
        cx.spawn(async move |view, cx| {
            let res = write.await;
            let _ = view.update(cx, |this, cx| {
                if let Err(error) = res {
                    this.busy = false;
                    this.save_error = Some(error);
                } else {
                    this.save_error = None;
                    this.preparing = None;
                    this.saved_reload = true;
                    this.external_pending = false;
                    this.reload(cx);
                    cx.emit(crate::windows::main::Saved { show_toast: true });
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn close_delete(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(rule) = self.deleting.take()
            && let Some(focus) = self.delete_focus.get(&rule.key)
        {
            win.focus(focus, cx);
        }
        self.delete_failed = false;
        self.delete_impact = None;
        cx.notify();
    }
    fn delete_application(&mut self, apply: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(rule) = self.deleting.as_ref() else {
            return;
        };
        if apply && self.delete_impact.is_none() {
            return;
        }
        let confirmed = if apply {
            self.delete_impact.take()
        } else {
            None
        };
        let (identity, web) = match &rule.source {
            card::Source::App(app) => (app.exe.clone(), false),
            card::Source::Web(site) => (site.identity.clone(), true),
        };
        let request = self.client.delete_source(identity, web, confirmed);
        self.busy = true;
        self.delete_failed = false;
        cx.spawn_in(win, async move |view, cx| {
            let result = request.await;
            let _ = view.update_in(cx, |this, win, cx| {
                this.busy = false;
                this.delete_failed = result.is_err();
                if let Ok(impact) = result {
                    if apply {
                        this.deleting = None;
                        this.search.update(cx, |input, cx| input.focus(win, cx));
                        this.reload(cx);
                        cx.emit(crate::windows::main::Saved { show_toast: false });
                        cx.emit(crate::windows::main::Feedback(text(
                            this.client.locale.get(),
                            "toast.cleanupSuccess",
                        )));
                    } else {
                        this.delete_impact = Some(impact);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
impl Render for Classification {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = layout::RuleGrid::for_window(win);
        self.grid.reflow(layout, &self.list_scroll);
        self.grid = layout;
        let scale = layout.scale;
        let c = self.client.palette(win);
        let locale = self.client.locale.get();
        let tr = |k| text(locale, k);
        let dirty = self.dirty(cx);
        let can_apply = dirty && !self.busy;
        let actions = page_actions()
            .gap(layout.scaled(8.))
            .when(self.load_failed || self.sorting(self.web).failed, |row| {
                row.child(
                    scaled_text_button("retry", tr("common.retry"), c, self.read.is_none(), scale)
                        .control_size(ControlSize::Large.scaled(scale))
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.sorting_mut(t.web).failed = false;
                            if t.load_failed {
                                t.reload(cx);
                            } else {
                                t.prepare_panel(cx);
                            }
                            cx.notify();
                        })),
                )
            })
            .when(self.rules.is_some() && self.saving(), |row| {
                row.child(save_status(tr("common.saving"), c).text_size(layout.scaled(12.)))
            })
            .child(
                scaled_text_button("cancel", tr("common.cancel"), c, can_apply, scale)
                    .control_size(ControlSize::Large.scaled(scale))
                    .on_click(cx.listener(|t, _, _, cx| t.discard(cx))),
            )
            .child(
                scaled_text_button("save", tr("common.save"), c, can_apply, scale)
                    .control_size(ControlSize::Large.scaled(scale))
                    .on_click(cx.listener(|t, _, _, cx| t.save(cx))),
            );
        let view = cx.weak_entity();
        let pointer_events = canvas(
            |_, _, _| (),
            move |_, _, win, _| {
                let down = view.clone();
                win.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = down.update(cx, |t, _| t.link_layout.pointer_down = true);
                    }
                });
                let up = view.clone();
                win.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let up = up.clone();
                        cx.defer(move |cx| {
                            let _ = up.update(cx, |t, cx| {
                                t.link_layout.pointer_down = false;
                                cx.notify();
                            });
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let title = scaled_page_title_row(tr("mapping.title"), Icon::Shapes, c, scale)
            .when_some(
                self.save_error.as_ref().filter(|_| can_apply),
                |row, error| {
                    let message = tr(match error {
                        RequestError::Conflict(_) => "settings.saveConflict",
                        _ => "mapping.quickSaveFailed",
                    });
                    let status = save_status(message.clone(), c)
                        .text_size(layout.scaled(12.))
                        .test_support()
                        .max_w(relative(0.5))
                        .min_w_0()
                        .truncate();
                    row.child(quietpro::with_text_tooltip(status, message, c))
                },
            )
            .child(actions);
        let mut body = scaled_page(c, scale).child(pointer_events).child(title);
        if self.search_web != Some(self.web) {
            self.search_web = Some(self.web);
            let hint = tr(if self.web {
                "mapping.webSearchPlaceholder"
            } else {
                "mapping.appSearchPlaceholder"
            });
            self.search.update(cx, |input, cx| {
                input.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput))
                        .with_label(Some(hint.clone().into())),
                );
                input.set_placeholder(hint, win, cx);
            });
        }
        let Some(rules) = &self.rules else {
            return body;
        };
        let app_links = self.app_links();
        let cards: Vec<_> = if self.web {
            let mut websites = self.websites();
            self.web_sorting.sort_websites(&mut websites, locale);
            websites.into_iter().map(Card::from).collect()
        } else {
            rules
                .apps
                .iter()
                .filter(|r| !app_links.contains_key(&r.exe))
                .cloned()
                .map(Card::from)
                .collect()
        };
        let categories = self.categories();
        let apps: Vec<_> = cards
            .into_iter()
            .map(|a| {
                self.effective_rule(if a.is_web() {
                    &a
                } else {
                    self.pending.get(&a.key).unwrap_or(&a)
                })
            })
            .collect();
        let total = apps.iter().filter(|a| a.track).count();
        let unclassified = apps
            .iter()
            .filter(|a| a.track && a.category == "other")
            .count();
        let counts = [total, total - unclassified, unclassified];
        let filter_options = [
            ("mapping.filters.all", None),
            ("mapping.filters.classified", None),
            ("mapping.filters.other", None),
            ("mapping.excludeStats", Some(Icon::ListX)),
        ];
        let view = cx.weak_entity();
        let filters = quietpro::segmented_with_medium_labels(
            ("classification-filters", tr("mapping.title")),
            std::array::from_fn::<_, 4, _>(|i| {
                let (key, icon) = filter_options[i];
                let label = counts
                    .get(i)
                    .map_or_else(|| tr(key), |count| format!("{} ({count})", tr(key)));
                (i, label, icon, self.filter_focus[i].clone())
            }),
            self.filter,
            true,
            c,
            ControlSize::Medium.scaled(scale),
            move |filter, _, cx| {
                let _ = view.update(cx, |t, cx| {
                    t.filter = filter;
                    cx.notify();
                });
            },
        );
        let category_ids: Rc<[_]> = categories.iter().map(|(id, _)| id.clone()).collect();
        let search_actions = self.search_actions(&categories, category_ids.clone(), c, cx);
        let mut tools = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(layout.scaled(8.))
            .child(filters);
        tools = tools.child(
            quietpro::scaled_search_input(
                "app-search",
                &self.search,
                tr("mapping.clearSearch"),
                c,
                scale,
                win,
                cx,
            )
            .w(layout.scaled(224.))
            .h(ControlSize::Medium.height() * scale)
            .pr(layout.scaled(4.))
            .child(search_actions),
        );
        tools = tools.child(div().flex_1());
        if rules.web_enabled {
            let view = cx.weak_entity();
            tools = tools.child(quietpro::segmented_with_medium_labels(
                ("classification-object-mode", tr("mapping.title")),
                [
                    (
                        false,
                        tr("mapping.objectModeApp"),
                        None,
                        self.mode_focus[0].clone(),
                    ),
                    (
                        true,
                        tr("mapping.objectModeWeb"),
                        None,
                        self.mode_focus[1].clone(),
                    ),
                ],
                quietpro::SegmentSelection {
                    displayed: self.web,
                    requested: self.cache.web,
                },
                !self.busy,
                c,
                ControlSize::Medium.scaled(scale),
                move |web, _, cx| {
                    let _ = view.update(cx, |t, cx| {
                        t.finish_name(cx);
                        t.color_picker = None;
                        t.requested_web = Some(web);
                        t.cache.web = web;
                        t.web_group = None;
                        let write = t.client.classification_mode(web);
                        cx.spawn(async move |_, _| {
                            let _ = write.await;
                        })
                        .detach();
                        t.prepare_panel(cx);
                        cx.notify();
                    });
                },
            ));
        }
        tools = tools.child(
            scaled_text_button(
                "manage-categories",
                tr("mapping.categoryControl"),
                c,
                !self.busy,
                scale,
            )
            .control_size(ControlSize::Medium.scaled(scale))
            .text_size(layout.scaled(12.))
            .font_weight(FontWeight::MEDIUM)
            .track_focus(&self.category_trigger_focus)
            .on_click(cx.listener(|t, _, win, cx| {
                t.category_manager = true;
                t.category_editing = false;
                t.category_confirmation = None;
                win.focus(&t.category_title_focus, cx);
                cx.notify();
            })),
        );
        let query = self.search.read(cx).value().to_lowercase();
        let mut grid = div()
            .id("rule-grid")
            .min_h_0()
            .min_w_0()
            .flex_1()
            .overflow_hidden()
            .flex()
            .flex_col();
        let mut visible: Vec<_> = apps
            .into_iter()
            .filter(|a| self.matches_card(a, &query) && self.accepts_category(a.track, &a.category))
            .collect();
        if !self.web {
            let compare = self.app_sorting.comparator(locale, &app_links);
            visible.sort_by(|a, b| compare((&a.name, &a.identity), (&b.name, &b.identity)));
        }
        if visible.is_empty() {
            grid = grid.child(
                label(tr(if self.web {
                    "mapping.webEmptyState"
                } else {
                    "mapping.emptyState"
                }))
                .text_size(layout.scaled(14.)),
            );
        }
        let (slots, focus) = self.link_layout.arrange(
            visible.iter().map(|a| a.key.clone()).collect(),
            self.web_group.as_deref(),
            format!(
                "{}:{}:{:?}:{:?}:{}:{:?}",
                self.web,
                self.filter,
                self.category_filter,
                self.client.navigation.get().classification_sort(self.web),
                query,
                win.viewport_size()
            ),
            &self.list_scroll,
            layout,
        );
        if let Some(key) = focus {
            let focus = self
                .rename_focus
                .entry(key)
                .or_insert_with(|| cx.focus_handle());
            win.focus(focus, cx);
        }
        let category_options: Rc<[_]> = categories
            .into_iter()
            .enumerate()
            .map(|(i, (_, name))| (i, SharedString::from(name)))
            .collect();
        let mut by_key: std::collections::HashMap<_, _> = visible
            .into_iter()
            .map(|card| (card.key.clone(), Rc::new(card)))
            .collect();
        let rows: Vec<_> = slots.into_iter().map(|key| by_key.remove(&key)).collect();
        let columns = layout.columns;
        let count = rows.len().div_ceil(columns);
        let grid = if count > 0 {
            let gap = layout.scaled(APP_CARD_GAP);
            let scroll = self.virtual_scroll.clone();
            let render = cx.processor(move |this, range: std::ops::Range<usize>, win, cx| {
                range
                    .map(|index| {
                        let mut row = crate::features::page_controls::keyboard_row(
                            this.virtual_scroll.clone(),
                            index,
                            count,
                            cx,
                        )
                        .w_full()
                        .grid()
                        .grid_cols(columns as u16)
                        .gap(gap)
                        .h(layout.row_height())
                        .pb(gap);
                        for card in rows[index * columns..].iter().take(columns) {
                            row = if let Some(card) = card {
                                row.child(
                                    this.rule_card(
                                        card,
                                        &category_ids,
                                        &category_options,
                                        dirty,
                                        win,
                                        cx,
                                    )
                                    .test_support(),
                                )
                            } else {
                                row.child(div().h(layout.card_height()))
                            };
                        }
                        row
                    })
                    .collect()
            });
            // Each virtual row includes a trailing gap. Extend the list below the clip by
            // one gap so the final card reaches the same inset as the panel's sides.
            let grid = grid.child(
                uniform_list("classification-rows", count, render)
                    .track_scroll(&scroll)
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .mb(-gap),
            );
            scrollable_rows(
                "classification-scrollbar",
                grid.test_support(),
                (&self.list_scroll, layout.row_height()),
                tr("mapping.title"),
                locale,
                c,
                scale,
            )
            .into_any_element()
        } else {
            grid.test_support().into_any_element()
        };
        body = body
            .child(
                scaled_content_card(c.border, c.panel, scale)
                    .flex_none()
                    .child(tools),
            )
            .child(
                scaled_content_card(c.border, c.panel, scale)
                    .flex_1()
                    .child(grid),
            );
        if let Some(target) = &self.deleting {
            let delete_label = if target.is_web() {
                "mapping.deleteWebRecords"
            } else {
                "mapping.deleteAppRecords"
            };
            let mut scope = div()
                .id("deletion-scope")
                .max_h(layout.scaled(220.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(layout.scaled(8.));
            if let Some(impact) = &self.delete_impact {
                for (key, items) in [
                    (
                        "mapping.deletionMembers",
                        impact.members.iter().cloned().collect::<Vec<_>>(),
                    ),
                    (
                        "mapping.deletionLinks",
                        impact
                            .links
                            .iter()
                            .map(|(a, b)| format!("{a} → {b}"))
                            .collect(),
                    ),
                    (
                        "mapping.deletionReminders",
                        impact
                            .reminders
                            .iter()
                            .filter(|r| !r.shared)
                            .map(|r| format!("{} ･ {} (#{})", r.label, r.target, r.id))
                            .collect(),
                    ),
                    (
                        "mapping.deletionSharedReminders",
                        impact
                            .reminders
                            .iter()
                            .filter(|r| r.shared)
                            .map(|r| format!("{} ･ {} (#{})", r.label, r.target, r.id))
                            .collect(),
                    ),
                ] {
                    if !items.is_empty() {
                        scope = scope
                            .child(heading(tr(key)).text_size(layout.scaled(16.)))
                            .children(items.into_iter().map(label));
                    }
                }
            }
            let dialog = quietpro::scaled_dialog_surface(c, win.viewport_size(), scale)
                .on_key_down(cx.listener(|t, e: &KeyDownEvent, win, cx| {
                    if e.keystroke.key == "escape" {
                        t.close_delete(win, cx);
                        cx.stop_propagation();
                    }
                }))
                .max_w(
                    layout::available_dialog_width(win.viewport_size(), scale)
                        .min(layout.scaled(520.)),
                )
                .child(heading(tr(delete_label)).text_size(layout.scaled(16.)))
                .child(label(format!("{} ･ {}", target.name, target.identity)).text_color(c.text))
                .child(
                    label(patina_i18n::format_text(
                        locale,
                        "mapping.deleteObjectDetail",
                        &[("label", target.name.clone())],
                    ))
                    .text_color(c.secondary),
                )
                .child(scope)
                .when(self.delete_failed, |d| {
                    d.child(label(tr("mapping.deleteFailed")).text_color(c.danger))
                })
                .child(
                    quietpro::scaled_dialog_actions(scale)
                        .child(
                            scaled_text_button(
                                "cancel-delete",
                                tr("common.cancel"),
                                c,
                                !self.busy,
                                scale,
                            )
                            .track_focus(&self.delete_cancel)
                            .on_click(cx.listener(|t, _, win, cx| t.close_delete(win, cx))),
                        )
                        .when(self.delete_failed, |d| {
                            d.child(
                                scaled_text_button(
                                    "retry-delete-preview",
                                    tr("common.retry"),
                                    c,
                                    !self.busy,
                                    scale,
                                )
                                .on_click(
                                    cx.listener(|t, _, win, cx| {
                                        t.delete_application(false, win, cx)
                                    }),
                                ),
                            )
                        })
                        .child(
                            scaled_text_button(
                                "confirm-delete",
                                tr(delete_label),
                                quietpro::Palette {
                                    secondary: c.danger,
                                    text: c.danger,
                                    ..c
                                },
                                !self.busy && self.delete_impact.is_some(),
                                scale,
                            )
                            .on_click(
                                cx.listener(|t, _, win, cx| t.delete_application(true, win, cx)),
                            ),
                        ),
                );
            let view = cx.weak_entity();
            return body.child(
                quietpro::modal_dialog(
                    tr(delete_label),
                    self.focus.clone(),
                    dialog,
                    move |win, cx| {
                        let _ = view.update(cx, |t, cx| t.close_delete(win, cx));
                    },
                    cx,
                )
                .close_on_escape(false)
                .close_on_backdrop_press(!self.busy),
            );
        }
        if self.category_manager {
            let dialog = self.render_category_manager(c, win, cx);
            body = body.child(dialog);
            if let Some((id, target)) = self.category_confirmation.clone() {
                body = body.child(self.render_category_confirmation(id, target, c, win, cx));
            } else if self.category_editing {
                body = body.child(self.render_category_name_dialog(c, win, cx));
            }
            return body;
        }
        body
    }
}

impl gpui_kit::EventEmitter<crate::windows::main::Saved> for Classification {}
impl gpui_kit::EventEmitter<crate::windows::main::Feedback> for Classification {}

impl Classification {
    fn rule_card(
        &mut self,
        a: &Rc<Card>,
        category_ids: &Rc<[String]>,
        category_options: &Rc<[(usize, SharedString)]>,
        dirty: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let c = self.client.palette(win);
        let layout = self.grid;
        let scale = layout.scale;
        if let card::Source::Web(site) = &a.source
            && let Some(src) = &site.favicon
            && !self.icons.contains_key(src)
        {
            Rc::make_mut(&mut self.icons).insert(src.clone(), self.cache.sites.get(src));
        }
        let locale = self.client.locale.get();
        let tr = |k| text(locale, k);
        let titles_enabled = self.rules.as_ref().is_some_and(|r| r.titles_enabled);
        self.web_group_focus
            .entry(a.key.clone())
            .or_insert_with(|| cx.focus_handle());
        self.delete_focus
            .entry(a.key.clone())
            .or_insert_with(|| cx.focus_handle());
        self.rename_focus
            .entry(a.key.clone())
            .or_insert_with(|| cx.focus_handle());
        self.color_focus
            .entry(a.key.clone())
            .or_insert_with(|| cx.focus_handle());
        let draft = a.clone();
        let selected_category = category_ids
            .iter()
            .position(|id| id == &a.category)
            .unwrap_or(0);
        let category_action = draft.clone();
        let category_ids = category_ids.clone();
        let view = cx.weak_entity();
        let category_select = quietpro::Dropdown::with_shared_options(
            "classify",
            format!("{} ･ {}", tr("native.export.field.category"), a.name),
            category_options.clone(),
            selected_category,
            c,
            move |index, _, cx| {
                let _ = view.update(cx, |t, cx| {
                    let mut rule = t
                        .pending
                        .get(&category_action.key)
                        .unwrap_or(&category_action)
                        .clone();
                    if rule.category != category_ids[index] {
                        rule.category = category_ids[index].clone();
                        t.pending.insert(rule.key.clone(), rule);
                        cx.notify();
                    }
                });
            },
        )
        .disabled(self.busy)
        .trigger_size(ControlSize::Medium.scaled(scale))
        .when_some(layout.category_width, |select, width| {
            select.width_limits(width, width * 2.)
        })
        .medium_labels(layout.scaled(12.))
        .selected_option_color(c.text);
        let name_action = draft.clone();
        let color_action = draft.clone();
        let default_color = if let Some(color) = self
            .card_icon(a)
            .and_then(|icon| icon.raster())
            .and_then(|r| r.color)
        {
            rgb(color)
        } else if a.category == "other" {
            rgb(patina_activity_model::default_app_color(&a.identity))
        } else {
            color_picker::parse_hex(&self.category_color(&a.category))
                .unwrap_or_else(|| rgb(patina_activity_model::default_app_color(&a.identity)))
        };
        let display_color = color_picker::parse_hex(&a.color).unwrap_or(default_color);
        let track = draft.clone();
        let titles = draft.clone();
        let fallback_icon = if a.is_web() {
            Icon::Globe
        } else {
            Icon::AppWindow
        };
        let icon = quietpro::app_icon_frame(display_color, c)
            .size(layout.scaled(layout::CARD_ICON_SIZE))
            .child(match self.card_icon(a).and_then(|i| i.raster()) {
                Some(image) => div()
                    .id("app-icon")
                    .role(Role::Image)
                    .aria_label(a.name.clone())
                    .size(layout.scaled(24.))
                    .child(
                        img(image.pixels.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element(),
                None => quietpro::glyph(fallback_icon, c.secondary)
                    .size(layout.scaled(24.))
                    .into_any_element(),
            });
        let details = div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap(layout.scaled(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(if self.editing_name.as_ref() == Some(&a.key) {
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .on_mouse_down_out(cx.listener(|t, _, win, cx| {
                                t.finish_name(cx);
                                if t.name.focus_handle(cx).is_focused(win) {
                                    win.blur(cx);
                                }
                            }))
                            .on_action(cx.listener(
                                |t, _: &gpui_kit::base::input::Escape, win, cx| {
                                    if let Some(exe) = t.editing_name.take() {
                                        t.focus_rename(&exe, win, cx);
                                    }
                                    cx.notify();
                                },
                            ))
                            .child(
                                quietpro::TextInput::new("app-name-input", &self.name, c)
                                    .scaled(scale)
                                    .disabled(self.busy),
                            )
                            .into_any_element()
                    } else {
                        heading(a.name.clone())
                            .id("app-name")
                            .text_size(layout.scaled(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .into_any_element()
                    })
                    .child(
                        quietpro::IconControl::new(
                            "rename",
                            tr(if a.is_web() {
                                "mapping.editWebDomainName"
                            } else {
                                "mapping.editAppName"
                            }),
                            Icon::PencilLine,
                        )
                        .scaled(scale)
                        .with_tooltip()
                        .disabled(self.busy)
                        .track_focus(&self.rename_focus[&a.key])
                        .action(
                            c,
                            cx.listener(move |t, _, win, cx| {
                                t.finish_name(cx);
                                let name = t
                                    .name_rule(&name_action.key)
                                    .unwrap_or_else(|| (*name_action).clone())
                                    .name
                                    .clone();
                                t.editing_name = Some(name_action.key.clone());
                                let label = text(
                                    t.client.locale.get(),
                                    if name_action.is_web() {
                                        "mapping.editWebDomainName"
                                    } else {
                                        "mapping.editAppName"
                                    },
                                );
                                t.name.update(cx, |input, cx| {
                                    input.set_accessibility(
                                        InputAccessibility::new(Some(Role::TextInput))
                                            .with_label(Some(label.into())),
                                    );
                                    input.set_value(name, win, cx);
                                    input.focus(win, cx);
                                    input.select_all(win, cx);
                                });
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(layout.scaled(8.))
                    .child(self.identity_control(a, titles_enabled, c, cx))
                    .when(!a.track && !a.tracking_mixed(), |d| {
                        d.child(
                            label(tr("mapping.noStats"))
                                .flex_none()
                                .text_size(layout.scaled(12.))
                                .text_color(c.secondary),
                        )
                    }),
            );
        let picker = self
            .color_picker
            .as_ref()
            .filter(|(exe, _)| exe == &a.key)
            .map(|(_, picker)| picker.clone());
        let color_open = picker.is_some();
        let client = self.client.clone();
        let color_focus = self.color_focus[&a.key].clone();
        let color_bounds = win.use_keyed_state(
            SharedString::from(format!("app-color-bounds-{}", a.key)),
            cx,
            |_, _| Bounds::<Pixels>::default(),
        );
        let bounds = *color_bounds.read(cx);
        let color_anchor = if bounds.top() > win.viewport_size().height - bounds.bottom() {
            Anchor::BottomLeft
        } else {
            Anchor::TopLeft
        };
        let color_button = gpui_kit::base::Popover::new("color-popup")
            .open(color_open)
            .anchor(color_anchor)
            .offset(layout.scaled(4.))
            .trigger(
                quietpro::scaled_color_swatch_button(
                    "color",
                    tr("mapping.color"),
                    display_color,
                    self.color_ready(),
                    c,
                    scale,
                )
                .track_focus(&color_focus)
                .child(
                    canvas(
                        move |bounds, _, cx| {
                            color_bounds.update(cx, |current, cx| {
                                if *current != bounds {
                                    *current = bounds;
                                    cx.notify();
                                }
                            });
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                ),
            )
            .on_open_change(cx.listener(move |t, open, win, cx| {
                if *open && t.color_ready() {
                    let picker = cx.new(|cx| {
                        color_picker::ColorPicker::new(
                            client.clone(),
                            display_color,
                            default_color,
                            t.color_format,
                            win,
                            cx,
                        )
                    });
                    cx.subscribe(&picker, |t, _, format: &color_picker::FormatChanged, _| {
                        t.color_format = format.0;
                    })
                    .detach();
                    let draft = color_action.clone();
                    cx.subscribe(&picker, move |t, _, color: &color_picker::Changed, cx| {
                        let mut rule = t.pending.get(&draft.key).unwrap_or(&draft).clone();
                        rule.color = color.0.clone().unwrap_or_default();
                        t.pending.insert(rule.key.clone(), rule);
                        cx.notify();
                    })
                    .detach();
                    t.color_picker = Some((color_action.key.clone(), picker));
                } else {
                    t.color_picker = None;
                    win.focus(&color_focus, cx);
                }
                cx.notify();
            }))
            .content(move |_, _, _| div().children(picker));
        let buttons = div()
            .flex()
            .gap(px(0.))
            .child(color_button)
            .child(
                quietpro::IconControl::new(
                    "title-policy",
                    tr(if titles_enabled {
                        "mapping.titleRecorded"
                    } else {
                        "mapping.globalTitleDisabled"
                    }),
                    if a.titles_mixed() {
                        Icon::Minus
                    } else if a.titles {
                        Icon::Captions
                    } else {
                        Icon::CaptionsOff
                    },
                )
                .scaled(scale)
                .with_tooltip()
                .disabled(self.busy || !titles_enabled)
                .mixed_toggle(c, a.titles, a.titles_mixed(), {
                    let view = cx.weak_entity();
                    move |_, _, _, cx| {
                        let _ = view.update(cx, |t, cx| {
                            let mut rule = t
                                .name_rule(&titles.key)
                                .unwrap_or_else(|| (*titles).clone());
                            rule.titles = !titles.titles;
                            t.pending.insert(rule.key.clone(), rule);
                            cx.notify();
                        });
                    }
                }),
            )
            .child(
                quietpro::IconControl::new(
                    "tracking-policy",
                    tr("mapping.excludeStats"),
                    if a.tracking_mixed() {
                        Icon::Minus
                    } else if a.track {
                        Icon::ListX
                    } else {
                        Icon::ListPlus
                    },
                )
                .scaled(scale)
                .with_tooltip()
                .disabled(self.busy)
                .mixed_toggle(c, !a.track, a.tracking_mixed(), {
                    let view = cx.weak_entity();
                    move |_, _, _, cx| {
                        let _ = view.update(cx, |t, cx| {
                            let mut rule =
                                t.name_rule(&track.key).unwrap_or_else(|| (*track).clone());
                            rule.track = !track.track;
                            t.pending.insert(rule.key.clone(), rule);
                            if track.is_web() {
                                t.refresh_web_sort(cx);
                            }
                            cx.notify();
                        });
                    }
                }),
            )
            .child(self.merge_control(a, c, cx))
            .child(
                quietpro::IconControl::new(
                    "delete-records",
                    tr(if a.is_web() {
                        "mapping.deleteWebRecords"
                    } else {
                        "mapping.deleteAppRecords"
                    }),
                    Icon::Trash,
                )
                .scaled(scale)
                .track_focus(&self.delete_focus[&a.key])
                .disabled(dirty)
                .action(
                    quietpro::Palette {
                        secondary: c.danger,
                        text: c.danger,
                        disabled_text: c.danger.opacity(0.5),
                        ..c
                    },
                    cx.listener({
                        let target = draft;
                        move |t, _, win, cx| {
                            if !t.dirty(cx) {
                                t.deleting = Some((*target).clone());
                                t.delete_failed = false;
                                t.delete_impact = None;
                                t.color_picker = None;
                                win.focus(&t.delete_cancel, cx);
                                t.delete_application(false, win, cx);
                            }
                        }
                    }),
                ),
            );
        scaled_content_card(c.border, c.canvas, scale)
            .id(SharedString::from(a.key.clone()))
            .h(layout.card_height())
            .py(layout.scaled(12.) + px(1.))
            .flex_row()
            .items_center()
            .gap(layout.scaled(layout::CARD_CONTENT_GAP))
            .child(icon)
            .child(details)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(layout.scaled(4.))
                    .child(category_select)
                    .child(buttons),
            )
    }
}

use crate::features::{
    activity_day::{PageCommit, PressedDay},
    page_controls::{anonymous, label, scrollable_rows},
    source_icon::cache::{SourceIcon, read_apps},
};
use quietpro::{CARD_TITLE_GAP, CONTENT_INSET, content_card};
mod apps;
mod charts;
mod layout;
#[cfg(all(test, feature = "test-support"))]
mod tests;
use apps::Popup;
use layout::TodayLayout;

use crate::features::format::duration;

use gpui_kit::{
    base::{Button, TestSupportExt},
    prelude::*,
    *,
};
use patina_activity_model::{AppUsage, DaySummary, Locale, format_text, text};
use quietpro::{Icon, IconControl, Palette, glyph, heading};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

const OVERVIEW_MIN_WIDTH: f32 = 260.;
const SUMMARY_MIN_HEIGHT: f32 = 250.;
const RANKING_ROW_HEIGHT: f32 = 64.;

fn regular_caption(text: String, colors: Palette) -> Div {
    quietpro::caption(text, colors).text_color(colors.text)
}

pub(crate) struct TodaySnapshot {
    summary: DaySummary,
    icons: HashMap<String, Entity<SourceIcon>>,
    locale: Locale,
    revision: u64,
}

struct CategoryChange {
    key: String,
    from: String,
    to: String,
    day_end_ms: i64,
}

impl TodaySnapshot {
    fn reusable(&self, client: &crate::client::Client) -> bool {
        let now = chrono::Local::now();
        self.locale == client.locale.get()
            && self.revision == client.activity_revision.get()
            && now.timestamp_millis() < self.summary.day_end_ms
            && chrono::DateTime::from_timestamp_millis(self.summary.day_end_ms - 1).is_some_and(
                |last| last.with_timezone(&chrono::Local).date_naive() == now.date_naive(),
            )
    }
}

pub(crate) struct Today {
    client: Rc<crate::client::Client>,
    pub(crate) snapshot: Option<TodaySnapshot>,
    read: Option<Task<()>>,
    writing: bool,
    ranking_scroll: ScrollHandle,
    error: Option<&'static str>,
    failed_category: Option<CategoryChange>,
    category_conflict: bool,
    popup: Option<Popup>,
    detail_load: crate::features::history::DetailLoad,
}

pub(crate) type PressedToday = PressedDay<Today>;

impl PressedToday {
    pub(crate) fn into_today(
        self,
        client: &crate::client::Client,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<Today>> {
        let view = self.commit(
            client,
            chrono::Local::now().date_naive(),
            |v| v.error.is_some(),
            cx,
        )?;
        view.update(cx, |_, cx| Today::observe_window(window, cx));
        Some(view)
    }
}

impl Today {
    pub(crate) fn can_background_install(&self) -> bool {
        !self.writing && self.popup.is_none() && !self.detail_load.opening()
    }

    pub(crate) fn prepare_on_press(
        client: Rc<crate::client::Client>,
        snapshot: Option<&TodaySnapshot>,
        cx: &mut App,
    ) -> Option<PressedToday> {
        if snapshot.is_some_and(|s| s.reusable(&client)) {
            return None;
        }
        Some(PressedDay::new(
            &client,
            chrono::Local::now().date_naive(),
            |commit| cx.new(|cx| Self::start(client.clone(), None, true, commit, cx)),
        ))
    }

    pub(crate) fn new(
        window: &mut Window,
        client: Rc<crate::client::Client>,
        snapshot: Option<TodaySnapshot>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::observe_window(window, cx);
        Self::start(
            client,
            snapshot,
            window.is_window_active(),
            PageCommit::default(),
            cx,
        )
    }

    fn start(
        client: Rc<crate::client::Client>,
        snapshot: Option<TodaySnapshot>,
        repeat: bool,
        commit: PageCommit,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            snapshot: snapshot.filter(|snapshot| snapshot.reusable(&client)),
            client,
            read: None,
            writing: false,
            ranking_scroll: ScrollHandle::new(),
            error: None,
            failed_category: None,
            category_conflict: false,
            popup: None,
            detail_load: Default::default(),
        };
        view.refresh_after_press(repeat, commit, cx);
        view
    }

    fn observe_window(window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if window.is_window_active() {
                this.refresh(true, cx);
            } else {
                this.read = None;
                this.detail_load.cancel();
            }
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
    }

    fn label(&self, key: &str) -> String {
        text(self.client.locale.get(), key)
    }

    fn summary(&self) -> Option<&DaySummary> {
        self.snapshot.as_ref().map(|s| &s.summary)
    }

    pub(crate) fn ready_to_present(&self) -> bool {
        self.snapshot.is_some() || self.error.is_some()
    }

    pub(crate) fn refresh(&mut self, repeat: bool, cx: &mut Context<Self>) {
        self.refresh_after_press(repeat, PageCommit::default(), cx);
    }

    fn refresh_after_press(
        &mut self,
        repeat: bool,
        mut commit: PageCommit,
        cx: &mut Context<Self>,
    ) {
        let client = self.client.clone();
        let read_summary = {
            let client = client.clone();
            move || {
                (
                    client.activity_revision.get(),
                    client.locale.get(),
                    client.load_today_summary(),
                )
            }
        };
        let mut first = commit.awaiting_click().then(&read_summary);
        let renderer = cx.svg_renderer();
        self.read = Some(cx.spawn(async move |view, cx| {
            let mut checked = HashSet::new();
            let mut checked_at = Instant::now();
            loop {
                if view
                    .update(cx, |this, cx| {
                        if this.summary().is_some_and(|d| {
                            d.day_end_ms <= chrono::Local::now().timestamp_millis()
                        }) {
                            this.snapshot = None;
                            this.popup = None;
                            this.detail_load.cancel();
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
                let (revision, locale, read) = first.take().unwrap_or_else(&read_summary);
                let result = read.await;
                if commit.committed().is_err() {
                    break;
                }
                let mut images = Vec::new();
                if let Ok(data) = &result {
                    if checked_at.elapsed() >= Duration::from_secs(60) {
                        checked.clear();
                        checked_at = Instant::now();
                    }
                    let missing: Vec<_> = data
                        .apps
                        .iter()
                        .filter(|app| !app.anonymous && checked.insert(app.key.clone()))
                        .map(|app| app.key.clone())
                        .collect();
                    if !missing.is_empty() {
                        let Ok(known) = view.update(cx, |this, cx| {
                            this.snapshot
                                .iter()
                                .flat_map(|s| s.icons.values())
                                .map(|icon| icon.read(cx).clone())
                                .collect()
                        }) else {
                            break;
                        };
                        let visible = missing.iter().map(|k| k.to_lowercase()).collect();
                        match read_apps(
                            client.clone(),
                            missing,
                            visible,
                            known,
                            cx.background_executor().clone(),
                            renderer.clone(),
                        )
                        .await
                        {
                            Ok(icons) => images = icons,
                            Err(error) => eprintln!("read Today icons: {error}"),
                        }
                    }
                }
                if revision != client.activity_revision.get() || locale != client.locale.get() {
                    if !commit.wait().await {
                        break;
                    }
                    checked.clear();
                    continue;
                }
                let delay = view.update(cx, |this, cx| match result {
                    Ok(data) => {
                        let until_midnight =
                            data.day_end_ms - chrono::Local::now().timestamp_millis();
                        if until_midnight <= 0 {
                            checked.clear();
                            return Some(Duration::ZERO);
                        }
                        let current: HashSet<_> =
                            data.apps.iter().map(|a| a.key.as_str()).collect();
                        let mut icons = this.snapshot.take().map(|s| s.icons).unwrap_or_default();
                        icons.retain(|key, _| current.contains(key.as_str()));
                        for (key, icon) in images {
                            let Some(icon) = icon else { continue };
                            if icons.get(&key).is_some_and(|old| {
                                std::sync::Arc::ptr_eq(&old.read(cx).image, &icon.image)
                            }) {
                                continue;
                            }
                            icons.insert(
                                key,
                                cx.new(|cx| {
                                    cx.on_release(|icon: &mut SourceIcon, cx| {
                                        if let Some(raster) = icon.prepared() {
                                            cx.drop_image(raster.pixels.clone(), None);
                                        }
                                    })
                                    .detach();
                                    icon
                                }),
                            );
                        }
                        this.error = None;
                        let until_midnight = Duration::from_millis(until_midnight as u64);
                        let delay = if client.paused() {
                            until_midnight
                        } else {
                            until_midnight.min(Duration::from_secs(data.refresh_seconds))
                        };
                        this.snapshot = Some(TodaySnapshot {
                            summary: data,
                            icons,
                            locale,
                            revision,
                        });
                        cx.notify();
                        Some(delay)
                    }
                    Err(e) => {
                        eprintln!("read Today: {e}");
                        if this.summary().is_some_and(|d| {
                            d.day_end_ms <= chrono::Local::now().timestamp_millis()
                        }) {
                            this.snapshot = None;
                        }
                        this.error = Some(if this.snapshot.is_some() {
                            "common.refreshFailed"
                        } else {
                            "common.readFailed"
                        });
                        cx.notify();
                        None
                    }
                });
                let Ok(Some(delay)) = delay else {
                    break;
                };
                if !repeat && !delay.is_zero() {
                    break;
                }
                let ready_at = Instant::now();
                if !commit.wait().await {
                    break;
                }
                cx.background_executor()
                    .timer(delay.saturating_sub(ready_at.elapsed()))
                    .await;
            }
        }));
    }

    fn save_category(
        &mut self,
        change: CategoryChange,
        retry: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use patina_desktop_protocol::RequestError;
        if self.writing {
            return;
        }
        self.writing = true;
        self.read = None;
        self.failed_category = None;
        self.category_conflict = false;
        let client = self.client.clone();
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let result = async {
                if retry {
                    let current = client.load_today_summary().await?;
                    let app = current
                        .apps
                        .iter()
                        .find(|app| app.key == change.key && !app.anonymous);
                    if app.is_some_and(|app| app.category == change.to) {
                        return Ok(());
                    }
                    if current.day_end_ms != change.day_end_ms
                        || !app.is_some_and(|app| app.category == change.from)
                        || !current
                            .category_choices
                            .iter()
                            .any(|(id, _)| id == &change.to)
                    {
                        return Err(RequestError::Conflict("category selection changed".into()));
                    }
                }
                client
                    .edit_app(
                        change.key.clone(),
                        patina_activity_model::AppEdit::Category(change.to.clone()),
                    )
                    .await
            }
            .await;
            let _ = view.update_in(cx, |this, win, cx| {
                this.writing = false;
                if let Err(e) = result {
                    this.category_conflict = matches!(e, RequestError::Conflict(_));
                    this.failed_category = Some(change);
                }
                this.refresh(win.is_window_active(), cx);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Today {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.client.palette(window);
        let dark = self.client.dark(window);
        let locale = self.client.locale.get();
        let layout = TodayLayout::for_window(window);
        let gap = layout.scaled(quietpro::CARD_GAP);
        let mut page = quietpro::page(colors)
            .p(layout.scaled(CONTENT_INSET))
            .gap(gap)
            .child(quietpro::scaled_page_title_row(
                self.label("dashboard.title"),
                Icon::Monitor,
                colors,
                layout.scale,
            ));
        if self.failed_category.is_some() {
            let message = self.label(if self.category_conflict {
                "settings.saveConflict"
            } else {
                "mapping.quickSaveFailed"
            });
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap(layout.scaled(12.))
                    .child(
                        label(message.clone())
                            .role(Role::Status)
                            .aria_label(message)
                            .text_size(layout.scaled(14.))
                            .flex_1()
                            .min_w_0(),
                    )
                    .when(!self.category_conflict, |row| {
                        row.child(
                            quietpro::scaled_text_button(
                                "retry",
                                self.label("common.retry"),
                                colors,
                                !self.writing,
                                layout.scale,
                            )
                            .on_click(cx.listener(
                                |this, _, win, cx| {
                                    if let Some(change) = this.failed_category.take() {
                                        this.save_category(change, true, win, cx);
                                    }
                                },
                            )),
                        )
                    })
                    .child(
                        quietpro::scaled_text_button(
                            "cancel-category-retry",
                            self.label("common.cancel"),
                            colors,
                            !self.writing,
                            layout.scale,
                        )
                        .on_click(cx.listener(|this, _, win, cx| {
                            this.failed_category = None;
                            this.category_conflict = false;
                            this.refresh(win.is_window_active(), cx);
                        })),
                    ),
            );
        } else if let Some(error) = self.error {
            let retry = quietpro::scaled_text_button(
                "retry",
                self.label("common.retry"),
                colors,
                true,
                layout.scale,
            )
            .on_click(cx.listener(|this, _, win, cx| this.refresh(win.is_window_active(), cx)));
            page = page.child(
                div()
                    .flex()
                    .gap(layout.scaled(12.))
                    .text_size(layout.scaled(14.))
                    .child(self.label(error))
                    .child(retry),
            );
        }
        let data = self.summary();
        let width = layout.chart_width();
        let toggle = data.map(|_| {
            let mode = self.client.navigation.get().hourly_by_category;
            IconControl::new(
                "chart-mode",
                self.label(if mode {
                    "dashboard.showTotalHourlyActivity"
                } else {
                    "dashboard.showHourlyActivityByCategory"
                }),
                Icon::Layers,
            )
            .scaled(layout.scale)
            .with_tooltip()
            .toggle(colors, mode, {
                let view = cx.weak_entity();
                move |next, _, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.client.set_hourly_by_category(next);
                        cx.notify();
                    });
                }
            })
        });
        let activity = content_card(colors.border, colors.panel)
            .id("today-activity-panel")
            .role(Role::Group)
            .accessibility_id("today-activity-panel")
            .p(layout.inset())
            .gap(layout.scaled(CARD_TITLE_GAP))
            .child(
                div()
                    .flex()
                    .min_h(layout.scaled(quietpro::ICON_CONTROL_SIZE))
                    .items_center()
                    .justify_between()
                    .child(
                        heading(self.label("dashboard.hourlyActivity"))
                            .text_size(layout.scaled(16.)),
                    )
                    .children(toggle),
            )
            .when_some(data, |panel, data| {
                let chart = self.hourly(data, width >= 400., colors, dark);
                if layout.maximized {
                    panel.child(chart.with_layout(
                        (width / 48.).clamp(quietpro::HOURLY_BAR_WIDTH, 24. * layout.scale),
                        quietpro::HOURLY_AXIS_FONT_SIZE * layout.scale,
                        width >= 448. * layout.scale,
                    ))
                } else {
                    panel.child(chart)
                }
            });
        // Resolve both rows before painting the donut, including on a cached page's first frame.
        let today = cx.entity();
        let overview_cards = container_query(move |size, win, cx| {
            let scale = win.scale_factor();
            let height = (f32::from(size.height) * scale).round() as i32;
            let base_gap = (f32::from(gap) * scale).round() as i32;
            // Round both cards up together when an odd device pixel remains.
            let gap = px((base_gap - (height - base_gap).rem_euclid(2)) as f32 / scale);
            let card_height = f32::from(size.height - gap) / 2.;
            let data = today.read(cx).summary();
            div()
                .size_full()
                .grid()
                .grid_rows(2)
                .gap_y(gap)
                .child(
                    charts::focus(data, locale, layout, card_height, colors, dark).test_support(),
                )
                .child(activity.test_support())
        })
        .min_h(px(2. * SUMMARY_MIN_HEIGHT) + gap);
        let left = div()
            .id("overview")
            .flex_none()
            .w(px(layout.overview_width))
            .min_h_0()
            .overflow_y_scroll()
            .child(overview_cards);
        let count = data.map(|data| {
            let count = format_text(
                locale,
                "dashboard.topAppsBadge",
                &[("count", data.apps.len().to_string())],
            );
            quietpro::caption(count.clone(), colors)
                .text_size(layout.scaled(12.))
                .font_weight(FontWeight::MEDIUM)
                .id("ranking-count")
                .role(Role::Label)
                .accessibility_id("today-ranking-count")
                .aria_value(count)
        });
        let rows = data.map(|data| {
            let list =
                div()
                    .id("apps")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.ranking_scroll)
                    .flex()
                    .flex_col()
                    .gap(layout.scaled(quietpro::APP_CARD_GAP))
                    .children(data.apps.iter().map(|app| {
                        self.row(app, data.total_duration_ms, colors, layout, window, cx)
                    }))
                    .when(data.apps.is_empty(), |s| {
                        s.items_center().justify_center().child(
                            regular_caption(self.label("dashboard.emptyState"), colors)
                                .text_size(layout.scaled(12.)),
                        )
                    });
            scrollable_rows(
                "today-ranking-scrollbar",
                list.test_support(),
                (&self.ranking_scroll, layout.row_step()),
                self.label("dashboard.topApps"),
                locale,
                colors,
                layout.scale,
            )
        });
        let ranking = content_card(colors.border, colors.panel)
            .id("today-ranking-panel")
            .role(Role::Group)
            .accessibility_id("today-ranking-panel")
            .flex_1()
            .min_w_0()
            .p(layout.inset())
            .gap(layout.scaled(CARD_TITLE_GAP))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(heading(self.label("dashboard.topApps")).text_size(layout.scaled(16.)))
                    .children(count),
            )
            .children(rows);
        page = page.child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(gap)
                .child(left)
                .child(ranking.test_support()),
        );
        if let (Some(popup), Some(data)) = (&self.popup, data)
            && let Some(app) = data.apps.iter().find(|a| a.key == popup.key)
        {
            page = page.child(self.dialog(popup, app, data, colors, window, cx));
        }
        page
    }
}

use super::*;
use crate::features::page_controls::title_details;
use gpui_kit::base::{Popover, TestSupportExt};
use patina_activity_model::{
    DataRange, DayPeriod, Locale,
    window_titles::{TitleInterval, TitleReport, TitleUsage},
};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct TitleQuery {
    selection: range_picker::RangeSelection,
    dates: Option<(NaiveDate, NaiveDate)>,
    pub(super) period: DayPeriod,
    includes_today: bool,
    locale: Locale,
    revision: u64,
}
impl TitleQuery {
    fn range(self) -> DataRange {
        DataRange {
            dates: self.dates.and_then(|(a, b)| noon(a).zip(noon(b))),
            period: self.period,
        }
    }
}

pub(super) struct OpenTitle {
    app: String,
    title: String,
    intervals: Intervals,
    scroll: UniformListScrollHandle,
    loaded_hash: Option<u64>,
    read: Option<Task<()>>,
}

enum Intervals {
    Opening { _delay: Task<()> },
    Loading,
    Ready(Vec<TitleInterval>),
    Failed,
}

impl OpenTitle {
    fn matches(&self, row: &TitleUsage) -> bool {
        self.app == row.app && self.title == row.title
    }

    fn replace_intervals(&mut self, spans: Vec<TitleInterval>, scale: f32) {
        let scroll = self.scroll.0.borrow();
        let offset = scroll.base_handle.offset();
        if offset.y < px(0.)
            && let Intervals::Ready(old) = &self.intervals
            && !spans.is_empty()
        {
            let height = px((title_details::ROW_HEIGHT + title_details::ROW_GAP) * scale);
            let index = (-offset.y / height).floor() as usize;
            if let Some(anchor) = old.get(index) {
                let next = spans
                    .iter()
                    .position(|s| s.start == anchor.start && s.source == anchor.source)
                    .unwrap_or_else(|| {
                        spans
                            .partition_point(|s| s.start > anchor.start)
                            .min(spans.len() - 1)
                    });
                scroll.base_handle.set_offset(point(
                    offset.x,
                    offset.y + height * (index as f32 - next as f32),
                ));
            }
        }
        self.intervals = Intervals::Ready(spans);
    }
}
pub(super) struct TitleFrame {
    pub(super) query: TitleQuery,
    report: TitleReport,
    search_keys: Vec<(String, String)>,
}
pub(super) struct Titles {
    pub(super) rules: super::title_rules::RuleControls,
    pub(super) frame: Option<TitleFrame>,
    pub(super) displayed_revision: Rc<Cell<u64>>,
    search: Entity<InputState>,
    pub(super) pending: Option<(TitleQuery, Task<()>)>,
    pub(super) saving_policy: bool,
    policy_error: bool,
    scroll: UniformListScrollHandle,
    filtered: Option<(String, Rc<Vec<usize>>)>,
    pub(super) detail: Option<OpenTitle>,
}

pub(super) const ROW_HEIGHT: f32 = 40.;
const COLUMN_PADDING: f32 = 8.;

#[cfg(all(test, feature = "test-support"))]
pub(super) fn single_line_label(value: SharedString, colors: quietpro::Palette) -> Stateful<Div> {
    row_label(value, colors, px(ROW_HEIGHT))
}

fn row_label(value: SharedString, colors: quietpro::Palette, row_height: Pixels) -> Stateful<Div> {
    let text = StyledText::new(value.clone());
    let layout = text.layout().clone();
    div()
        .id(value.clone())
        .role(Role::Label)
        .aria_value(value.clone())
        .whitespace_nowrap()
        .text_ellipsis()
        .child(
            InteractiveText::new("cell-text", text).tooltip(move |_, _, cx| {
                (layout.text() != value.as_ref()).then(|| {
                    let bounds = layout.bounds();
                    let row =
                        Bounds::centered_at(bounds.center(), size(bounds.size.width, row_height));
                    cx.new(|_| quietpro::TextTooltip(value.clone(), colors, row))
                        .into()
                })
            }),
        )
}

fn title_columns(
    padding: Pixels,
    app: impl IntoElement + Styled,
    title: impl IntoElement,
    time: impl IntoElement,
) -> Div {
    let column = |share| div().w(relative(share)).min_w_0().px(padding);
    div()
        .flex()
        .items_center()
        .w_full()
        .child(column(0.10).flex().justify_center().child(app.min_w_0()))
        .child(column(0.75).child(title))
        .child(column(0.15).flex().justify_center().child(time))
}

impl Titles {
    pub(super) fn new(
        frame: Option<TitleFrame>,
        win: &mut Window,
        cx: &mut Context<DataPage>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(win, cx));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        Self {
            rules: super::title_rules::RuleControls::new(cx),
            displayed_revision: Rc::new(Cell::new(frame.as_ref().map_or(0, |f| f.query.revision))),
            frame,
            search,
            pending: None,
            saving_policy: false,
            policy_error: false,
            scroll: UniformListScrollHandle::new(),
            filtered: None,
            detail: None,
        }
    }
    pub(super) fn report(&self) -> Option<&TitleReport> {
        self.frame.as_ref().map(|f| &f.report)
    }
    pub(super) fn update_app_capture(&mut self, app: &str, enabled: bool) {
        if let Some(state) = self
            .frame
            .as_mut()
            .and_then(|f| f.report.capture.get_mut(app))
        {
            *state = enabled;
        }
    }
    pub(super) fn selection(&self) -> Option<range_picker::RangeSelection> {
        self.frame.as_ref().map(|f| f.query.selection)
    }
    pub(super) fn can_display(&self, locale: Locale, revision: u64) -> bool {
        self.displayed_revision.get() == revision
            && self
                .frame
                .as_ref()
                .is_some_and(|f| f.query.locale == locale)
    }
    pub(super) fn remove_blocked_title(&mut self, app: &str, title: &str) {
        if let Some(frame) = &mut self.frame
            && let Some(index) = frame
                .report
                .rows
                .iter()
                .position(|r| r.app == app && r.title == title)
        {
            frame.report.rows.remove(index);
            frame.search_keys.remove(index);
            self.filtered = None;
        }
    }
    fn set_report(&mut self, query: TitleQuery, report: TitleReport) {
        let search_keys = report
            .rows
            .iter()
            .map(|r| (r.title.to_lowercase(), r.name.to_lowercase()))
            .collect();
        self.displayed_revision.set(query.revision);
        self.frame = Some(TitleFrame {
            query,
            report,
            search_keys,
        });
        self.filtered = None;
    }
    fn lines(&mut self, query: &str) -> Rc<Vec<usize>> {
        if let Some((previous, lines)) = &self.filtered
            && previous == query
        {
            return Rc::clone(lines);
        }
        let lines = Rc::new(
            self.frame
                .as_ref()
                .expect("displayed title frame")
                .search_keys
                .iter()
                .enumerate()
                .filter(|(_, (title, name))| title.contains(query) || name.contains(query))
                .map(|(idx, _)| idx)
                .collect(),
        );
        self.filtered = Some((query.to_owned(), Rc::clone(&lines)));
        lines
    }
}

impl DataPage {
    fn read_title_intervals(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(frame) = &self.titles.frame else {
            return;
        };
        let query = frame.query;
        if query != self.title_query() {
            return;
        }
        let Some(row) = frame.report.rows.get(idx) else {
            return;
        };
        let requested = row.clone();
        let request = self.client.title_intervals(
            query.range(),
            row.app.clone(),
            row.title.clone(),
            frame.report.last_sample,
        );
        let read = cx.spawn(async move |view, cx| {
            let result = request.await;
            let _ = view.update(cx, |this, cx| {
                if this.title_query() != query {
                    return;
                }
                let Some(detail) = this
                    .titles
                    .detail
                    .as_mut()
                    .filter(|d| d.matches(&requested))
                else {
                    return;
                };
                detail.read = None;
                let current = this
                    .titles
                    .frame
                    .as_ref()
                    .and_then(|frame| frame.report.rows.iter().find(|row| detail.matches(row)));
                match (current, result) {
                    (Some(row), Ok(spans)) if row.matches_intervals(&spans) => {
                        detail.loaded_hash = row.intervals_hash;
                        detail.replace_intervals(spans, this.layout_scale);
                    }
                    (Some(row), result) if row.intervals_hash != requested.intervals_hash => {
                        if let Ok(spans) = result
                            && requested.matches_intervals(&spans)
                        {
                            detail.loaded_hash = requested.intervals_hash;
                            detail.replace_intervals(spans, this.layout_scale);
                        }
                        this.refresh_open_title(cx);
                    }
                    (Some(_), _) if matches!(detail.intervals, Intervals::Ready(_)) => {
                        // Keep the visible intervals and retry against the next report.
                    }
                    (_, Err(_)) => {
                        detail.intervals = Intervals::Failed;
                    }
                    _ => {
                        this.titles.detail = None;
                        this.titles.frame = None;
                        this.titles.filtered = None;
                        this.presented = None;
                        this.load_titles(true, cx);
                    }
                }
                cx.notify();
            });
        });
        if let Some(detail) = self.titles.detail.as_mut().filter(|d| d.matches(row)) {
            if matches!(detail.intervals, Intervals::Failed) {
                detail.intervals = Intervals::Loading;
            }
            detail.read = Some(read);
        } else {
            let delay = cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                let _ = view.update(cx, |this, cx| {
                    if let Some(detail) = &mut this.titles.detail
                        && matches!(detail.intervals, Intervals::Opening { .. })
                    {
                        detail.intervals = Intervals::Loading;
                        cx.notify();
                    }
                });
            });
            self.titles.detail = Some(OpenTitle {
                app: row.app.clone(),
                title: row.title.clone(),
                intervals: Intervals::Opening { _delay: delay },
                scroll: UniformListScrollHandle::new(),
                loaded_hash: None,
                read: Some(read),
            });
        }
        cx.notify();
    }

    fn refresh_open_title(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &self.titles.detail else {
            return;
        };
        let current = self.titles.report().and_then(|report| {
            report
                .rows
                .iter()
                .enumerate()
                .find(|(_, row)| detail.matches(row))
        });
        match current {
            None => self.titles.detail = None,
            Some((idx, row))
                if detail.read.is_none()
                    && (detail.loaded_hash.is_none()
                        || detail.loaded_hash != row.intervals_hash) =>
            {
                self.read_title_intervals(idx, cx);
            }
            _ => {}
        }
    }

    fn title_intervals(
        &self,
        idx: usize,
        row: &TitleUsage,
        c: quietpro::Palette,
        scale: f32,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Popover {
        let locale = self.client.locale.get();
        let detail = self.titles.detail.as_ref().filter(|d| d.matches(row));
        let open = detail.is_some();
        let loading = detail.is_some_and(|d| matches!(d.intervals, Intervals::Loading));
        let ready = detail.and_then(|d| match &d.intervals {
            Intervals::Ready(spans) => Some((spans.len(), d.scroll.clone())),
            _ => None,
        });
        let count = ready
            .as_ref()
            .map_or(row.interval_count, |(count, _)| *count);
        let failed = detail.is_some_and(|d| matches!(d.intervals, Intervals::Failed));
        let name = SharedString::from(format!(
            "{} ･ {} ･ {}",
            text(locale, "history.titleDetails"),
            row.title,
            row.name
        ));
        let bounds = win.use_keyed_state(("title-toggle-bounds", idx), cx, |_, _| {
            Bounds::<Pixels>::default()
        });
        let anchor =
            if title_details::opens_above(*bounds.read(cx), win.viewport_size(), count, scale) {
                Anchor::BottomRight
            } else {
                Anchor::TopRight
            };
        let render_intervals = cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
            let Some(Intervals::Ready(spans)) = this.titles.detail.as_ref().map(|d| &d.intervals)
            else {
                return Vec::new();
            };
            range
                .filter_map(|index| {
                    let span = spans.get(index)?;
                    let mut date = stamp(span.start, "%Y-%m-%d");
                    let end_date = stamp(span.end, "%Y-%m-%d");
                    if date != end_date {
                        date = format!("{date} – {end_date}");
                    }
                    let source = this.title_app_icon(
                        ("usage-source-icon", index).into(),
                        &patina_activity_model::classification::canonical_exe(&span.source),
                        &span.source,
                        c,
                        cx,
                    );
                    Some(
                        div().pb(px(title_details::ROW_GAP * scale)).child(
                            title_details::card(c, scale)
                                .id(("usage-interval", index))
                                .child(source)
                                .child(
                                    row_label(
                                        date.into(),
                                        c,
                                        px(title_details::ROW_HEIGHT * scale),
                                    )
                                    .test_support()
                                    .flex_1()
                                    .min_w_0(),
                                )
                                .child(title_details::timing(
                                    duration(span.duration),
                                    title_details::time_range(span.start, span.end),
                                    c,
                                    scale,
                                ))
                                .text_size(px(12. * scale)),
                        ),
                    )
                })
                .collect()
        });
        let view = cx.weak_entity();
        let retry = view.clone();
        Popover::new(name.clone())
            .open(open)
            .on_open_change(move |opening, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    if *opening {
                        this.read_title_intervals(idx, cx);
                    } else if this
                        .titles
                        .report()
                        .and_then(|r| r.rows.get(idx))
                        .is_some_and(|row| {
                            this.titles.detail.as_ref().is_some_and(|d| d.matches(row))
                        })
                    {
                        this.titles.detail = None;
                        cx.notify();
                    }
                });
            })
            .anchor(anchor)
            .offset(px(8. * scale))
            .trigger_with(move |open, _, _| {
                let (icon, label) = if loading {
                    (
                        quietpro::Icon::Clock,
                        SharedString::from(format!(
                            "{} ･ {}",
                            name,
                            text(locale, "common.loading")
                        )),
                    )
                } else {
                    (title_details::disclosure_icon(open, anchor), name)
                };
                quietpro::IconControl::new(("usage-title-toggle", idx), label, icon)
                    .scaled(scale)
                    .button(c)
                    .aria_expanded(open)
                    .child(
                        canvas(
                            move |rect, _, cx| bounds.update(cx, |current, _| *current = rect),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .into_any_element()
            })
            .content(move |_, win, _| {
                let list = if let Some((_, scroll)) = &ready {
                    uniform_list("usage-title-intervals", count, render_intervals)
                        .track_scroll(scroll)
                        .h(px(title_details::list_height(count) * scale))
                        .min_h_0()
                        .into_any_element()
                } else if failed {
                    let retry = retry.clone();
                    div()
                        .child(label(text(locale, "data.titleError")))
                        .child(
                            quietpro::scaled_text_button(
                                "retry-title-intervals",
                                text(locale, "common.retry"),
                                c,
                                true,
                                scale,
                            )
                            .on_click(move |_, _, cx| {
                                let _ =
                                    retry.update(cx, |this, cx| this.read_title_intervals(idx, cx));
                            }),
                        )
                        .into_any_element()
                } else {
                    return div().into_any_element();
                };
                title_details::surface(c, win.viewport_size(), locale, list, scale)
                    .id("usage-title-details")
                    .test_support()
                    .into_any_element()
            })
    }

    fn title_app_icon(
        &self,
        id: ElementId,
        key: &str,
        name: &str,
        c: quietpro::Palette,
        cx: &Context<Self>,
    ) -> gpui_kit::base::HoverCard {
        let scale = self.layout_scale;
        let name = SharedString::from(name.to_owned());
        let icon = quietpro::unframed_app_icon(
            "icon",
            name.clone(),
            self.cache
                .icons
                .app(key)
                .and_then(|icon| Some(icon.raster()?.pixels.clone())),
            quietpro::Icon::AppWindow,
            c,
        );
        let trigger = div()
            .id(id)
            .test_support()
            .w(px(28. * scale))
            .h(px(ROW_HEIGHT * scale))
            .flex()
            .items_center()
            .justify_center()
            .child(
                icon.size(px(quietpro::UNFRAMED_APP_ICON_SIZE * scale))
                    .test_support(),
            );
        let toggle = self.title_capture_button(key, &name, None, c, cx);
        let popup_id = SharedString::from(format!("usage-source-{key}"));
        gpui_kit::base::HoverCard::new(popup_id)
            .anchor(Anchor::BottomCenter)
            .trigger(trigger)
            .content(move |_, _, _| {
                div()
                    .id("usage-app-card")
                    .role(Role::Group)
                    .aria_label(name.clone())
                    .pb(px(6. * scale))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        quietpro::tooltip_surface(c, scale)
                            .flex_row()
                            .items_center()
                            .gap(px(6. * scale))
                            .py(px(3. * scale))
                            .child(label(name.to_string()).test_support())
                            .child(toggle),
                    )
            })
    }

    pub(super) fn title_capture_button(
        &self,
        key: &str,
        name: &str,
        focus: Option<&FocusHandle>,
        c: quietpro::Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let report = self.titles.report().expect("displayed title report");
        let enabled = report.capture.get(key).copied().unwrap_or(true);
        let global = report.titles_enabled;
        let disabled = !global || self.titles.saving_policy;
        let hint = text(
            self.client.locale.get(),
            if !global {
                "mapping.globalTitleDisabled"
            } else if enabled {
                "native.tray.disableTitle"
            } else {
                "native.tray.enableTitle"
            },
        );
        let app = key.to_owned();
        let view = cx.weak_entity();
        let control = quietpro::IconControl::new(
            "usage-title-policy",
            format!("{name} · {hint}"),
            if enabled {
                quietpro::Icon::Captions
            } else {
                quietpro::Icon::CaptionsOff
            },
        )
        .scaled(self.layout_scale)
        .with_tooltip_text(hint.clone())
        .disabled(disabled);
        let control = if let Some(focus) = focus {
            control.track_focus(focus)
        } else {
            control
        };
        control.toggle(c, enabled, move |next, _, _, cx| {
            let _ = view.update(cx, |this, cx| this.set_title_capture(app.clone(), next, cx));
        })
    }

    fn set_title_capture(&mut self, app: String, enabled: bool, cx: &mut Context<Self>) {
        if self.titles.saving_policy
            || !self
                .titles
                .report()
                .is_some_and(|r| r.titles_enabled && r.capture.contains_key(&app))
        {
            return;
        }
        self.titles.saving_policy = true;
        self.titles.policy_error = false;
        let save = self.client.set_title_capture(
            app.clone(),
            enabled,
            self.titles.displayed_revision.clone(),
        );
        self.titles.pending = None;
        cx.spawn(async move |view, cx| {
            let result = save.await;
            let _ = view.update(cx, |this, cx| {
                this.titles.saving_policy = false;
                this.titles.policy_error = result.is_err();
                if result.is_ok() {
                    this.titles.update_app_capture(&app, enabled);
                }
                if this.client.navigation.get().data_view == DataView::Titles {
                    this.titles.pending = None;
                    this.load_panel(true, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn title_query(&self) -> TitleQuery {
        let day = Local::now().date_naive();
        let selection = self.selected_range(DataView::Titles);
        let dates = selection.bounds(day);
        TitleQuery {
            selection,
            dates,
            period: self.client.navigation.get().data_period,
            includes_today: dates.is_none_or(|(_, end)| end >= day),
            locale: self.client.locale.get(),
            revision: self.client.activity_revision.get(),
        }
    }

    pub(super) fn load_titles(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let stamp = self.title_query();
        if self.titles.frame.as_ref().is_some_and(|f| f.query != stamp) {
            self.titles.detail = None;
        }
        if self.titles.frame.is_some() && !self.titles.can_display(stamp.locale, stamp.revision) {
            self.titles.frame = None;
            self.titles.filtered = None;
            self.titles.detail = None;
            if self.presented == Some(DataView::Titles) {
                self.presented = None;
            }
        }
        if self
            .titles
            .pending
            .as_ref()
            .is_some_and(|(query, _)| *query == stamp)
        {
            return;
        }
        self.titles.pending = None;
        self.error = false;
        let cached = self.titles.frame.as_ref().filter(|f| f.query == stamp);
        let needs_read = refresh && stamp.includes_today || cached.is_none();
        let icons = cached.and_then(|f| self.prepare_title_icons(&f.report, cx));
        if cached.is_some() && icons.is_none() {
            self.presented = Some(DataView::Titles);
            cx.notify();
            if !needs_read {
                return;
            }
        }
        let read = needs_read.then(|| self.client.title_usage(stamp.range()));
        self.titles.pending = Some((
            stamp,
            cx.spawn(async move |view, cx| {
                if let Some(icons) = icons {
                    icons.await;
                    let _ = view.update(cx, |this, cx| {
                        if this.title_query() == stamp {
                            this.presented = Some(DataView::Titles);
                            cx.notify();
                        }
                    });
                }
                let result = match read {
                    Some(read) => Some(read.await),
                    None => None,
                };
                if let Some(Ok(report)) = &result
                    && let Ok(Some(icons)) = view.update(cx, |this, cx| {
                        if this.title_query() == stamp {
                            this.prepare_title_icons(report, cx)
                        } else {
                            None
                        }
                    })
                {
                    icons.await;
                }
                let _ = view.update(cx, |this, cx| {
                    this.titles.pending = None;
                    if this.title_query() != stamp {
                        this.load_panel(true, cx);
                        return;
                    }
                    match result {
                        Some(Ok(report)) => {
                            this.titles.set_report(stamp, report);
                            this.refresh_open_title(cx);
                            this.retain_data_icons();
                            this.presented = Some(DataView::Titles);
                        }
                        None => {}
                        Some(Err(_)) => this.error = true,
                    }
                    cx.notify();
                });
            }),
        ));
        cx.notify();
    }

    fn prepare_title_icons(
        &self,
        report: &TitleReport,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let row_height = ROW_HEIGHT * self.layout_scale;
        let visible = report
            .rows
            .iter()
            .take((f32::from(self.viewport_height) / row_height).ceil() as usize + 2)
            .map(|row| row.app.clone())
            .collect();
        self.prepare_app_icons(report.capture.keys().map(String::as_str), visible, cx)
    }

    pub(super) fn title_panel(
        &mut self,
        c: quietpro::Palette,
        scale: f32,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let scaled = move |value: f32| px(value * scale);
        let row_height = scaled(ROW_HEIGHT);
        let padding = scaled(COLUMN_PADDING);
        let locale = self.client.locale.get();
        let tr = move |k| text(locale, k);
        let search = &self.titles.search;
        let placeholder = tr("data.titleSearch");
        search.update(cx, |s, cx| {
            s.set_placeholder(placeholder.clone(), win, cx);
            s.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput)).with_label(Some(placeholder.into())),
            );
        });
        let query = search.read(cx).value().trim().to_lowercase();
        let panel = content_card(c.border, c.panel)
            .id("title-usage")
            .accessibility_id("title-usage")
            .flex_1()
            .p(scaled(quietpro::CONTENT_INSET) + px(1.))
            .min_h(scaled(280.))
            .gap(scaled(CARD_TITLE_GAP))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(scaled(12.))
                    .child(
                        heading(tr("data.titleUsage"))
                            .flex_none()
                            .text_size(scaled(16.))
                            .test_support(),
                    )
                    .child(
                        quietpro::scaled_search_input(
                            "title-search",
                            search,
                            tr("mapping.clearSearch"),
                            c,
                            scale,
                            win,
                            cx,
                        )
                        .w(scaled(200.))
                        .min_w_0()
                        .h(quietpro::ControlSize::Medium.height() * scale)
                        .pr(scaled(4.))
                        .mr_auto()
                        .child(self.title_manager_button(c, scale, cx))
                        .test_support(),
                    )
                    .child(self.range_control(DataView::Titles, c, scale, cx)),
            );
        let panel = panel.when(self.titles.policy_error, |s| {
            s.child(
                label(tr("mapping.quickSaveFailed"))
                    .text_size(scaled(14.))
                    .test_support(),
            )
        });
        let panel = panel.when(self.titles.rules.block_failed(), |s| {
            s.child(
                label(tr("data.titleRuleSaveFailed"))
                    .id("title-block-error")
                    .text_size(scaled(14.))
                    .test_support()
                    .text_color(c.danger),
            )
        });
        if self.presented != Some(DataView::Titles)
            || !self
                .titles
                .can_display(locale, self.client.activity_revision.get())
        {
            return panel;
        }
        let lines = self.titles.lines(&query);
        if lines.is_empty() {
            return panel.child(
                label(tr(if query.is_empty() {
                    "data.titleEmpty"
                } else {
                    "data.titleNoMatch"
                }))
                .test_support()
                .text_size(scaled(14.))
                .text_color(c.secondary),
            );
        }
        let column_heading = |key| {
            div()
                .relative()
                .w_full()
                .flex()
                .justify_center()
                .text_center()
                .child(label(tr(key)).test_support())
        };
        let divider = |id| {
            div()
                .id(id)
                .test_support()
                .absolute()
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .child(div().w(px(1.)).h(scaled(16.)).bg(c.border))
        };
        let header = title_columns(
            padding,
            column_heading("data.destinationApp"),
            column_heading("data.titles").child(divider("usage-title-divider").left(-padding)),
            column_heading("data.foregroundTime")
                .child(divider("usage-time-divider").left(-padding)),
        )
        .id("usage-title-headings")
        .test_support()
        .flex_none()
        .min_h(scaled(32.))
        .text_size(scaled(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(c.secondary)
        .border_b_1()
        .border_color(c.border);
        let count = lines.len();
        let list = uniform_list(
            "title-rows",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, win, cx| {
                range
                    .map(|i| {
                        let idx = lines[i];
                        let wrap = crate::features::page_controls::keyboard_row(
                            this.titles.scroll.clone(),
                            i,
                            count,
                            cx,
                        )
                        .h(row_height)
                        .border_b_1()
                        .border_color(c.border.opacity(0.55));
                        let Some(row) = this.titles.report().and_then(|r| r.rows.get(idx)) else {
                            return wrap;
                        };
                        wrap.child(
                            title_columns(
                                padding,
                                this.title_app_actions(idx, row, c, scale, win, cx),
                                row_label(row.title.clone().into(), c, row_height)
                                    .id(("usage-title-caption", idx))
                                    .test_support()
                                    .text_size(scaled(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c.text),
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(scaled(4.))
                                    .child(
                                        label(duration(row.duration))
                                            .test_support()
                                            .whitespace_nowrap()
                                            .text_size(scaled(12.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(c.secondary),
                                    )
                                    .child(this.title_intervals(idx, row, c, scale, win, cx)),
                            )
                            .id(("usage-title", idx))
                            .test_support()
                            .h_full(),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.titles.scroll)
        .flex_1()
        .min_w_0()
        .min_h_0();
        panel.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(header)
                .child(crate::features::page_controls::scrollable_rows(
                    "title-rows-scrollbar",
                    list,
                    (&self.titles.scroll.0.borrow().base_handle, row_height),
                    tr("data.titleUsage"),
                    locale,
                    c,
                    scale,
                )),
        )
    }
}

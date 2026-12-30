use super::*;
use gpui_kit::base::slider::{SliderEvent, SliderState, SliderValue};
use patina_activity_model::views::history::merge_lane_fragments;
use quietpro::heading;
use quietpro::{Icon, IconControl, activity_display_color, scaled_value_slider};
use std::collections::BTreeMap;

pub(super) struct DisplayDay {
    pub day: HistoryDay,
    pub(super) website_indices: std::cell::OnceCell<HashMap<String, usize>>,
    pub(super) app_usage: std::cell::OnceCell<usage::DailyUsage>,
    category_records: std::cell::OnceCell<Vec<HistoryRecord>>,
    overview: [std::cell::OnceCell<Vec<HistoryRecord>>; 2],
}

impl From<HistoryDay> for DisplayDay {
    fn from(day: HistoryDay) -> Self {
        Self {
            day,
            website_indices: Default::default(),
            app_usage: Default::default(),
            category_records: Default::default(),
            overview: Default::default(),
        }
    }
}

impl std::ops::Deref for DisplayDay {
    type Target = HistoryDay;
    fn deref(&self) -> &HistoryDay {
        &self.day
    }
}

impl DisplayDay {
    fn track_records(&self, categories: bool) -> &[HistoryRecord] {
        if categories && !self.category_segments.is_empty() {
            self.category_records
                .get_or_init(|| self.timeline_records(true).into_owned())
        } else {
            &self.records
        }
    }

    pub(super) fn overview(&self, categories: bool) -> &[HistoryRecord] {
        self.overview[usize::from(categories)].get_or_init(|| {
            patina_activity_model::views::history::dominant_records(
                self.track_records(categories),
                self.start..self.end,
                categories,
                self.timeline_merge_gap_ms,
            )
        })
    }
}

pub(super) struct ZoomState {
    slider: Entity<SliderState>,
    slider_focus: FocusHandle,
    focus: FocusHandle,
    pub(super) trigger_focus: FocusHandle,
}

impl ZoomState {
    pub(super) fn new(hours: f32, cx: &mut Context<History>) -> Self {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(1.)
                .max(24.)
                .step(0.2)
                .default_value(hours)
        });
        cx.subscribe(&slider, |this: &mut History, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(SliderValue::Single(hours)) = event {
                this.zoom(*hours - this.hours, 0.5, cx);
            }
        })
        .detach();
        Self {
            slider,
            slider_focus: cx.focus_handle(),
            focus: cx.focus_handle(),
            trigger_focus: cx.focus_handle(),
        }
    }
}

struct Lane {
    key: String,
    name: String,
    duration: i64,
    records: Vec<HistoryRecord>,
}

fn collect_lanes(
    records: &[HistoryRecord],
    merge_gap: i64,
    left: i64,
    right: i64,
    categories: bool,
) -> Vec<Lane> {
    let mut by_key = BTreeMap::<&str, Vec<&HistoryRecord>>::new();
    for r in records {
        if r.end.min(right) <= r.start.max(left) {
            continue;
        }
        let key = if categories { &r.category } else { &r.key };
        by_key.entry(key).or_default().push(r);
    }
    let mut lanes: Vec<_> = by_key
        .into_iter()
        .map(|(key, fragments)| {
            let name = if categories { key } else { &fragments[0].name }.to_owned();
            let records = merged_lane_records(fragments, (left, right), merge_gap);
            Lane {
                key: key.to_owned(),
                name,
                duration: records.iter().map(|r| r.group_duration).sum(),
                records,
            }
        })
        .collect();
    lanes.sort_by(|a, b| b.duration.cmp(&a.duration).then_with(|| a.key.cmp(&b.key)));
    lanes
}

pub(super) fn merged_lane_records(
    fragments: Vec<&HistoryRecord>,
    (left, right): (i64, i64),
    merge_gap_ms: i64,
) -> Vec<HistoryRecord> {
    merge_lane_fragments(
        fragments,
        |r| (r.start.max(left), r.end.min(right)),
        merge_gap_ms,
    )
    .into_iter()
    .map(|(record, span)| record.timeline_segment(span.start, span.end, span.duration))
    .collect()
}

fn clock_label(time: i64, day_end: i64) -> String {
    if time == day_end {
        "24:00".into()
    } else {
        stamp(time, "%H:%M")
    }
}

pub(super) fn initial_offset(start: i64, end: i64, hours: f32, focus: i64) -> i64 {
    let half_hour = HOUR / 2;
    let snapped = start + ((focus - start + half_hour / 2) / half_hour) * half_hour;
    let width = ((hours * HOUR as f32).round() as i64).clamp(HOUR, end - start);
    (snapped - width / 2).clamp(start, end - width)
}

pub(super) fn time_range_label(day: &HistoryDay, left: i64, right: i64) -> String {
    format!(
        "{} – {}",
        clock_label(left, day.end),
        clock_label(right, day.end)
    )
}

pub(super) const TICK_HEIGHT: f32 = 20.;

pub(super) fn ticks(day: &HistoryDay, left: i64, right: i64, colors: Palette, scale: f32) -> Div {
    let span = right - left;
    let step = if span <= 2 * HOUR {
        HOUR / 2
    } else if span <= 6 * HOUR {
        HOUR
    } else if span <= 12 * HOUR {
        2 * HOUR
    } else {
        4 * HOUR
    };
    let mut axis = div()
        .relative()
        .h(px(TICK_HEIGHT * scale))
        .w_full()
        .flex_none()
        .text_size(px(12. * scale))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.secondary)
        .child(div().absolute().left_0().child(clock_label(left, day.end)))
        .child(
            div()
                .absolute()
                .right_0()
                .child(clock_label(right, day.end)),
        );
    let mut time = day.start + ((left - day.start) / step + 1) * step;
    while time < right {
        let ratio = (time - left) as f32 / span as f32;
        if (0.07..0.93).contains(&ratio) {
            axis = axis.child(
                div()
                    .absolute()
                    .left(relative(ratio))
                    .ml(px(-24. * scale))
                    .w(px(48. * scale))
                    .text_center()
                    .child(clock_label(time, day.end)),
            );
        }
        time += step;
    }
    axis
}

fn track<'a>(
    records: impl Iterator<Item = &'a HistoryRecord>,
    source_color: impl Fn(&str) -> u32,
    range: (i64, i64),
    categories: bool,
    colors: Palette,
    dark: bool,
    segment_inset: f32,
) -> Div {
    let (left, right) = range;
    let mut track = div()
        .relative()
        .min_w_0()
        .overflow_hidden()
        .rounded(px(12.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.canvas)
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(relative(0.5))
                .h(px(1.))
                .bg(colors.border.opacity(0.5)),
        );
    for (index, r) in records.enumerate() {
        let a = r.start.max(left);
        let b = r.end.min(right);
        if b <= a {
            continue;
        }
        let key = if categories { &r.category } else { &r.key };
        let color = activity_display_color(source_color(key), colors.canvas, dark);
        let description = format!(
            "{} ･ {}–{} ･ {}",
            if categories { &r.category } else { &r.name },
            stamp(a, "%H:%M:%S"),
            stamp(b, "%H:%M:%S"),
            duration(r.group_duration.min(b - a))
        );
        track = track.child(quietpro::with_text_tooltip(
            div()
                .id(("zoom-segment", index))
                .absolute()
                .top(px(segment_inset))
                .bottom(px(segment_inset))
                .left(relative((a - left) as f32 / (right - left) as f32))
                .w(relative((b - a) as f32 / (right - left) as f32))
                .min_w(px(1.))
                .rounded(px(2.))
                .bg(color)
                .when(r.key == "activity:anonymous", |s| {
                    s.child(quietpro::dot_pattern(colors.secondary))
                }),
            description,
            colors,
        ));
    }
    track
}

impl History {
    pub(super) fn reset_zoom_position(&mut self) {
        use chrono::TimeZone;
        if let Some(day) = self.timeline_data() {
            let now = Local::now();
            let date = Local
                .timestamp_millis_opt(day.start)
                .single()
                .unwrap()
                .date_naive();
            let focus = date
                .and_time(now.time())
                .and_local_timezone(Local)
                .earliest()
                .map_or(day.start, |value| value.timestamp_millis());
            self.offset = Some(initial_offset(day.start, day.end, self.hours, focus));
        }
    }

    pub(super) fn prepare_zoom(&mut self, cx: &mut Context<Self>) {
        let Some(day) = self.timeline_data() else {
            return;
        };
        let max = (day.end - day.start) as f32 / HOUR as f32;
        self.hours = self.hours.min(max);
        let hours = self.hours;
        self.zoom_view.slider.update(cx, |s, cx| {
            *s = SliderState::new()
                .min(1.)
                .max(max)
                .step(0.2)
                .default_value(hours);
            cx.notify();
        });
    }

    pub(super) fn zoom_controls(
        &self,
        day: &HistoryDay,
        colors: Palette,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let locale = self.client.locale.get();
        let tr = |key| text(locale, key);
        let scale = self.layout_scale;
        let (left, right) = self.viewport(day);
        if (self.zoom_view.slider.read(cx).value().end() - self.hours).abs() > 0.001 {
            self.zoom_view
                .slider
                .update(cx, |s, cx| s.set_value(self.hours, win, cx));
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8. * scale))
            .child(
                IconControl::new(
                    "zoom-less",
                    tr("history.timelineDecreaseHours"),
                    Icon::Minus,
                )
                .scaled(scale)
                .disabled(self.hours <= 1.)
                .action(
                    colors,
                    cx.listener(|this, _, _, cx| this.zoom(-1., 0.5, cx)),
                ),
            )
            .child(
                div()
                    .id("zoom-slider-keys")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, win, cx| win.focus(&this.zoom_view.slider_focus, cx)),
                    )
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        let delta = match event.keystroke.key.as_str() {
                            "left" | "down" => -0.2,
                            "right" | "up" => 0.2,
                            "home" => 1. - this.hours,
                            "end" => {
                                this.data
                                    .as_ref()
                                    .map_or(24., |d| (d.end - d.start) as f32 / HOUR as f32)
                                    - this.hours
                            }
                            _ => return,
                        };
                        this.zoom(delta, 0.5, cx);
                        cx.stop_propagation();
                    }))
                    .child(
                        scaled_value_slider(
                            &self.zoom_view.slider,
                            tr("history.timelineWindowHours"),
                            true,
                            colors,
                            scale,
                            cx,
                        )
                        .track_focus(&self.zoom_view.slider_focus.clone().tab_stop(true)),
                    ),
            )
            .child(
                label(format_text(
                    locale,
                    "history.timelineHoursValue",
                    &[("hours", format!("{:.1}", self.hours))],
                ))
                .w(px(48. * scale))
                .whitespace_nowrap()
                .text_right()
                .text_size(px(14. * scale))
                .font_weight(quietpro::REGULAR_TEXT_WEIGHT),
            )
            .child(
                IconControl::new("zoom-more", tr("history.timelineIncreaseHours"), Icon::Plus)
                    .scaled(scale)
                    .disabled(right - left >= day.end - day.start)
                    .action(colors, cx.listener(|this, _, _, cx| this.zoom(1., 0.5, cx))),
            )
    }

    fn zoom_header(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let scale = self.layout_scale;
        let tr = |key| text(self.client.locale.get(), key);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(32. * scale))
            .gap(px(12. * scale))
            .child(
                heading(tr("history.timelineZoom"))
                    .text_size(px(16. * scale))
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .child(
                IconControl::new("close-zoom", tr("common.close"), Icon::X)
                    .scaled(scale)
                    .action(
                        colors,
                        cx.listener(|this, _, win, cx| this.close_overlay(win, cx)),
                    ),
            )
    }

    fn zoom_lanes(
        &self,
        day: Option<&DisplayDay>,
        title: String,
        colors: Palette,
        dark: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let scale = self.layout_scale;
        let rows = div()
            .id("zoom-lanes")
            .flex_initial()
            .min_h_0()
            .max_h(px(40. * 5. * scale))
            .flex()
            .flex_col();
        let Some(day) = day else {
            return rows.h(px(40. * 5. * scale)).when(
                self.error || (self.timeline_web && self.web_error),
                |rows| {
                    rows.child(label(text(
                        self.client.locale.get(),
                        "destinationDetail.dayError",
                    )))
                },
            );
        };
        let (left, right) = self.viewport(day);
        let lanes = collect_lanes(
            day.track_records(self.timeline_categories),
            day.timeline_merge_gap_ms,
            left,
            right,
            self.timeline_categories,
        );
        if lanes.is_empty() {
            return rows.items_center().justify_center().child(
                label(text(
                    self.client.locale.get(),
                    "history.emptyTimelineWindow",
                ))
                .text_color(colors.secondary)
                .text_size(px(12. * scale)),
            );
        }
        let count = lanes.len();
        let render = cx.processor(move |this, range: std::ops::Range<usize>, _, _| {
            let Some(day) = this.timeline_data() else {
                return Vec::new();
            };
            range
                .map(|index| {
                    this.zoom_lane(index, &lanes[index], day, colors, dark)
                        .test_support()
                })
                .collect()
        });
        let scroll = win.use_keyed_state("zoom-lane-scroll", cx, |_, _| {
            UniformListScrollHandle::new()
        });
        let scroll = scroll.read(cx);
        let list = uniform_list("zoom-lane-list", count, render)
            .track_scroll(scroll)
            .flex_1()
            .min_w_0()
            .h_full();
        rows.h(px(40. * count.min(5) as f32 * scale)).child(
            crate::features::page_controls::scrollable_rows(
                "history-lanes-scrollbar",
                list,
                (&scroll.0.borrow().base_handle, px(40. * scale)),
                title,
                self.client.locale.get(),
                colors,
                scale,
            ),
        )
    }

    fn zoom_lane(
        &self,
        index: usize,
        lane: &Lane,
        day: &HistoryDay,
        colors: Palette,
        dark: bool,
    ) -> Stateful<Div> {
        let scale = self.layout_scale;
        let (left, right) = self.viewport(day);
        let color = activity_display_color(
            self.source_color(day, &lane.key, self.timeline_categories),
            colors.canvas,
            dark,
        );
        let mark = if !self.timeline_categories && lane.key == "activity:anonymous" {
            crate::features::page_controls::anonymous::icon(color, lane.name.clone(), 16. * scale)
                .into_any_element()
        } else if !self.timeline_categories
            && let Some(icon) = self.icons.get(&lane.key)
        {
            img(icon.image.clone())
                .size(px(16. * scale))
                .into_any_element()
        } else {
            div()
                .size(px(8. * scale))
                .rounded_full()
                .bg(color)
                .into_any_element()
        };
        let elapsed = duration(lane.duration);
        div()
            .id(("zoom-lane", index))
            .role(Role::Group)
            .aria_label(format!("{} ･ {elapsed}", lane.name))
            .flex()
            .flex_none()
            .w_full()
            .items_center()
            .h(px(40. * scale))
            .gap(px(12. * scale))
            .text_size(px(12. * scale))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.text)
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .w(relative(0.16))
                    .min_w(px(100. * scale))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8. * scale))
                    .child(div().flex_none().child(mark))
                    .child(
                        div()
                            .when_else(
                                !self.timeline_categories && lane.key == "activity:anonymous",
                                |s| {
                                    s.child(crate::features::page_controls::anonymous::scaled_name(
                                        colors.text,
                                        scale,
                                    ))
                                },
                                |s| s.child(lane.name.to_owned()),
                            )
                            .min_w_0()
                            .truncate(),
                    ),
            )
            .child(
                track(
                    lane.records.iter(),
                    |key| self.source_color(day, key, self.timeline_categories),
                    (left, right),
                    self.timeline_categories,
                    colors,
                    dark,
                    6. * scale,
                )
                .flex_1()
                .h(px(32. * scale)),
            )
            .child(
                label(elapsed)
                    .w(px(56. * scale))
                    .flex_none()
                    .text_right()
                    .text_color(colors.secondary),
            )
    }

    pub(super) fn zoom_popup(
        &self,
        colors: Palette,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let locale = self.client.locale.get();
        let scale = self.layout_scale;
        let maximized = crate::windows::main::MainLayout::for_window(win).maximized;
        let popup = quietpro::scaled_dialog_surface(colors, win.viewport_size(), scale)
            .w(
                (win.viewport_size().width - px(2. * quietpro::DIALOG_WINDOW_MARGIN * scale))
                    .min(px(1000. * scale)),
            )
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(self.zoom_header(colors, cx));
        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .when(maximized, |row| row.flex_wrap().gap_y(px(8. * scale)))
            .children(
                self.timeline_data()
                    .map(|day| self.zoom_controls(day, colors, win, cx)),
            )
            .child(div().flex_1())
            .child(
                self.scaled_date_controls(&self.overlay_date_trigger, colors, scale, win, cx)
                    .mr(px(quietpro::SECTION_GROUP_GAP * scale)),
            )
            .child(
                IconControl::new("zoom-mode", self.timeline_mode_label(), Icon::Tags)
                    .scaled(scale)
                    .with_tooltip()
                    .action(
                        colors,
                        cx.listener(|this, _, _, cx| this.cycle_timeline(cx)),
                    ),
            );
        let calendar = self
            .calendar
            .is_some()
            .then(|| self.calendar_popup(colors, win, cx));
        let dark = self.client.dark(win);
        let day = self.timeline_data();
        let (overview, axis) = day
            .map(|day| {
                let (left, right) = self.viewport(day);
                let overview_records = day.overview(self.timeline_categories);
                let overview = track(
                    overview_records.iter(),
                    |key| self.source_color(day, key, self.timeline_categories),
                    (left, right),
                    self.timeline_categories,
                    colors,
                    dark,
                    8. * scale,
                )
                .id("zoom-overview")
                .role(Role::Group)
                .accessibility_id("zoom-overview")
                .aria_label(text(locale, "history.horizontalTimeline.ariaLabel"))
                .track_focus(&self.zoom_view.focus.clone().tab_stop(true))
                .focus_visible(|s| s.border_color(colors.secondary))
                .h(px(48. * scale))
                .w_full()
                .flex_none()
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                    match e.keystroke.key.as_str() {
                        "left" => this.pan(-1, cx),
                        "right" => this.pan(1, cx),
                        "home" | "end" => {
                            if let Some(day) = &this.data {
                                let (left, right) = this.viewport(day);
                                this.offset = Some(if e.keystroke.key == "home" {
                                    day.start
                                } else {
                                    day.end - (right - left)
                                });
                                cx.notify();
                            }
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                }));
                let overview = self.interactive_timeline(overview, left, right, cx);
                let axis = ticks(day, left, right, colors, scale)
                    .id("zoom-timeline-axis")
                    .role(Role::Group)
                    .aria_label(time_range_label(day, left, right));
                (overview, axis)
            })
            .unzip();
        let lane_title = text(
            locale,
            if self.timeline_categories {
                "history.timelineCategoryLanes"
            } else if self.web || self.timeline_web {
                "history.timelineWebLanes"
            } else {
                "history.timelineAppLanes"
            },
        );
        let lanes = self
            .zoom_lanes(day, lane_title.clone(), colors, dark, win, cx)
            .test_support();
        let body = |surface: Div| {
            surface
                .child(controls)
                .children(calendar)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap(px(8. * scale))
                        .py(px(16. * scale))
                        .border_y_1()
                        .border_color(colors.border)
                        .child(div().h(px(48. * scale)).flex_none().children(overview))
                        .child(div().h(px(TICK_HEIGHT * scale)).flex_none().children(axis)),
                )
                .child(heading(lane_title).text_size(px(14. * scale)))
                .child(lanes)
        };
        if maximized && win.viewport_size().height < px(420. * scale) {
            popup.child(
                div()
                    .id("zoom-popup-scroll")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body(
                        div().flex().flex_col().gap(px(CARD_TITLE_GAP * scale)),
                    )),
            )
        } else {
            body(popup)
        }
    }
}

impl History {
    pub(super) fn interactive_timeline(
        &self,
        strip: Stateful<Div>,
        left: i64,
        right: i64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let bounds = self.plot_bounds.clone();
        strip
            .when(self.target.is_some(), |strip| {
                strip
                    .track_focus(&self.zoom_view.focus.clone().tab_stop(true))
                    .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                        let Some(day) = &this.data else { return };
                        let (left, right) = this.viewport(day);
                        let offset = match e.keystroke.key.as_str() {
                            "left" => left - (right - left) / 10,
                            "right" => left + (right - left) / 10,
                            "home" => day.start,
                            "end" => day.end - (right - left),
                            _ => return,
                        };
                        this.offset = Some(offset.clamp(day.start, day.end - (right - left)));
                        this.records_view.close_details();
                        cx.stop_propagation();
                        cx.notify();
                    }))
            })
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| ())
                    .absolute()
                    .inset_0()
                    .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, win, cx| {
                    if this.target.is_some()
                        || this.overlay.as_ref().is_some_and(|o| o.0 == Overlay::Zoom)
                    {
                        win.focus(&this.zoom_view.focus, cx);
                    }
                    this.drag = Some((e.position.x, left));
                    this.records_view.close_details();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if let Some((x, start)) = this.drag
                    && e.pressed_button == Some(MouseButton::Left)
                {
                    let width = f32::from(this.plot_bounds.get().size.width).max(1.);
                    this.offset = Some(
                        start
                            - (f32::from(e.position.x - x) / width * (right - left) as f32) as i64,
                    );
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, win, cx| {
                let d = e.delta.pixel_delta(px(16.));
                if e.modifiers.shift || d.x.abs() > d.y.abs() {
                    if let Some(day) = this.timeline_data() {
                        let (left, right) = this.viewport(day);
                        let distance = if e.modifiers.shift && d.y != px(0.) {
                            d.y
                        } else {
                            d.x
                        };
                        let width = f32::from(this.plot_bounds.get().size.width).max(1.);
                        this.offset = Some(
                            (left - (f32::from(distance) / width * (right - left) as f32) as i64)
                                .clamp(day.start, day.end - (right - left)),
                        );
                        this.records_view.close_details();
                        cx.notify();
                    }
                } else if d.y != px(0.) {
                    // A wheel notch performs one zoom step and consumes the scroll animation.
                    if matches!(e.delta, ScrollDelta::Lines(_)) {
                        win.prevent_default();
                    }
                    let b = this.plot_bounds.get();
                    let ratio = (f32::from(e.position.x - b.origin.x)
                        / f32::from(b.size.width).max(1.))
                    .clamp(0., 1.);
                    this.zoom(if d.y > px(0.) { -0.2 } else { 0.2 }, ratio, cx);
                }
                cx.stop_propagation();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{HOUR, initial_offset};
    use patina_activity_model::{HistoryDay, HistoryRecord};
    use std::collections::BTreeMap;

    fn lanes(day: &HistoryDay, left: i64, right: i64, categories: bool) -> Vec<super::Lane> {
        super::collect_lanes(
            &day.timeline_records(categories),
            day.timeline_merge_gap_ms,
            left,
            right,
            categories,
        )
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn web_segments_change_only_category_tracks_and_survive_zoom() {
        let mut day = crate::test_support::fixtures::history_day(0);
        day.records.push(HistoryRecord {
            key: "msedge.exe".into(),
            name: "Edge".into(),
            category: "Tools".into(),
            start: 0,
            end: HOUR,
            group_duration: HOUR,
            group_id: 0,
            titles: vec![],
            current: false,
        });
        day.category_segments.insert(
            0,
            vec![
                (0, HOUR / 2, "Tools".into()),
                (HOUR / 2, 5 * HOUR / 6, "Video".into()),
                (5 * HOUR / 6, HOUR, "Tools".into()),
            ],
        );
        let view = super::DisplayDay::from(day);
        assert_eq!(view.overview(false).len(), 1);
        assert_eq!(
            view.overview(true)
                .iter()
                .map(|r| r.category.as_str())
                .collect::<Vec<_>>(),
            ["Tools", "Video", "Tools"]
        );
        let zoom = super::collect_lanes(view.track_records(true), 0, HOUR / 4, HOUR, true);
        assert_eq!(
            (
                zoom[0].key.as_str(),
                zoom[0].duration,
                zoom[0].records.len()
            ),
            ("Tools", 25 * 60_000, 2)
        );
        assert_eq!(zoom[1].duration, 20 * 60_000);
        assert_eq!(view.track_records(false).len(), 1);
    }

    #[test]
    fn lanes_clip_visible_time_and_group_categories() {
        use chrono::{Local, TimeZone};
        let time = |hour, minute| {
            Local
                .with_ymd_and_hms(2025, 1, 15, hour, minute, 0)
                .earliest()
                .unwrap()
                .timestamp_millis()
        };
        let day_end = Local
            .with_ymd_and_hms(2025, 1, 16, 0, 0, 0)
            .earliest()
            .unwrap()
            .timestamp_millis();
        assert_eq!(super::clock_label(time(15, 42), day_end), "15:42");
        assert_eq!(super::clock_label(time(23, 59), day_end), "23:59");
        assert_eq!(super::clock_label(day_end, day_end), "24:00");
        let record = |key: &str, start, end| HistoryRecord {
            key: key.into(),
            name: key.into(),
            category: "Work".into(),
            start,
            end,
            group_duration: end - start,
            group_id: 0,
            titles: Vec::new(),
            current: false,
        };
        let mut day = HistoryDay {
            start: 0,
            end: 24 * HOUR,
            apps: Vec::new(),
            records: vec![
                record("a", 0, 2 * HOUR),
                record("b", 2 * HOUR, 4 * HOUR),
                record("c", 5 * HOUR, 6 * HOUR),
            ],
            minimum_seconds: 60,
            timeline_merge_gap_ms: 180_000,
            colors: BTreeMap::new(),
            custom_colors: BTreeMap::new(),
            category_colors: BTreeMap::new(),
            browser_sites: Default::default(),
            category_segments: Default::default(),
            favicons: BTreeMap::new(),
            hours: [0; 24],
            categories: Vec::new(),
            category_hours: BTreeMap::new(),
        };
        let apps = lanes(&day, HOUR, 3 * HOUR, false);
        assert_eq!(
            apps.iter()
                .map(|l| (l.key.as_str(), l.duration))
                .collect::<Vec<_>>(),
            vec![("a", HOUR), ("b", HOUR)]
        );
        let categories = lanes(&day, HOUR, 3 * HOUR, true);
        assert_eq!(categories.len(), 1);
        assert_eq!(categories[0].duration, 2 * HOUR);
        assert_eq!(categories[0].records.len(), 1);
        assert!(lanes(&day, 4 * HOUR, 5 * HOUR, false).is_empty());
        day.records = vec![
            record("a", 0, 60_000),
            record("b", 60_000, 120_000),
            record("a", 120_000, 180_000),
            record("a", 400_000, 460_000),
        ];
        let merged = lanes(&day, 30_000, 430_000, false);
        assert_eq!(merged[0].key, "a");
        assert_eq!(merged[0].duration, 120_000);
        assert_eq!(merged[0].records.len(), 2);
        let first = &merged[0].records[0];
        assert_eq!(
            (first.start, first.end, first.group_duration),
            (30_000, 180_000, 90_000)
        );
        assert_eq!(merged[0].records[1].end, 430_000);
        assert!(
            lanes(&day, 70_000, 110_000, false)
                .iter()
                .all(|lane| lane.key != "a")
        );
        day.records = vec![record("short", 0, 12_000)];
        assert_eq!(lanes(&day, 0, HOUR, false)[0].duration, 12_000);

        for limit in [0, 30_000, 180_000] {
            day.timeline_merge_gap_ms = limit;
            for gap in [0, 1, 29_999, 30_000, 30_001, 179_999, 180_000, 180_001] {
                for categories in [false, true] {
                    let key = if categories { "second app" } else { "a" };
                    day.records = vec![
                        record(key, 60_000 + gap, 120_000 + gap),
                        record("a", 0, 60_000),
                    ];
                    let result = lanes(&day, 0, HOUR, categories);
                    assert_eq!(result.len(), 1);
                    let lane = &result[0];
                    assert_eq!(lane.duration, 120_000);
                    assert_eq!(lane.records.len(), if gap <= limit { 1 } else { 2 });
                    assert_eq!(lane.records.first().unwrap().start, 0);
                    assert_eq!(lane.records.last().unwrap().end, 120_000 + gap);
                    assert_eq!(
                        lane.records.iter().map(|r| r.group_duration).sum::<i64>(),
                        120_000
                    );
                }
            }
        }
    }

    #[test]
    fn overview_uses_dominant_minutes_without_extending_partial_activity() {
        let record = |key: &str, start, end| HistoryRecord {
            key: key.into(),
            name: key.into(),
            category: "Work".into(),
            start,
            end,
            group_duration: end - start,
            group_id: 0,
            titles: Vec::new(),
            current: false,
        };
        let mut day = HistoryDay {
            start: 0,
            end: 24 * HOUR,
            apps: Vec::new(),
            minimum_seconds: 0,
            timeline_merge_gap_ms: 0,
            colors: BTreeMap::new(),
            custom_colors: BTreeMap::new(),
            category_colors: BTreeMap::new(),
            browser_sites: Default::default(),
            category_segments: Default::default(),
            favicons: BTreeMap::new(),
            hours: [0; 24],
            categories: Vec::new(),
            category_hours: BTreeMap::new(),
            records: vec![
                record("a", 10_000, 40_000),
                record("b", 40_000, 60_000),
                record("a", 60_000, 80_000),
            ],
        };
        let result = day.dominant_records(false);
        assert_eq!(result.len(), 1);
        assert_eq!(
            (&*result[0].key, result[0].start, result[0].end),
            ("a", 10_000, 80_000)
        );
        day.records = vec![
            record("b", 30_000, 60_000),
            record("a", 0, 30_000),
            record("c", 120_000, 150_000),
        ];
        let result = day.dominant_records(false);
        assert_eq!(
            result
                .iter()
                .map(|r| (&*r.key, r.start, r.end))
                .collect::<Vec<_>>(),
            vec![("a", 0, 60_000), ("c", 120_000, 150_000)]
        );
        day.timeline_merge_gap_ms = 180_000;
        assert_eq!(day.dominant_records(true).len(), 1);
        day.records = vec![
            record("activity:anonymous", 0, 60_000),
            record("activity:anonymous", 60_000, 120_000),
        ];
        day.records[1].group_id = 1;
        assert_eq!(day.dominant_records(false).len(), 2);
    }

    #[test]
    fn zoom_opens_at_reference_time_snapped_to_half_hour() {
        assert_eq!(
            initial_offset(0, 24 * HOUR, 8., 17 * HOUR + 12 * 60_000),
            13 * HOUR
        );
        assert_eq!(
            initial_offset(0, 24 * HOUR, 4., 17 * HOUR + 20 * 60_000),
            15 * HOUR + HOUR / 2
        );
        assert_eq!(initial_offset(0, 24 * HOUR, 8., HOUR), 0);
        assert_eq!(initial_offset(0, 24 * HOUR, 8., 23 * HOUR), 16 * HOUR);
    }

    #[test]
    #[ignore = "dense-day repeated viewport measurement"]
    fn dense_day_overview_during_drag() {
        let records = (0..4320)
            .map(|i| HistoryRecord {
                key: format!("app-{}", i % 48),
                name: format!("App {}", i % 48),
                category: format!("category-{}", i % 5),
                start: i * 10000,
                end: i * 10000 + 9000,
                group_duration: 9000,
                group_id: i as usize,
                current: false,
                titles: vec![(i * 10000, i * 10000 + 9000, format!("Title {i}"), None)],
            })
            .collect();
        let mut day = HistoryDay {
            start: 0,
            end: 24 * HOUR,
            apps: Vec::new(),
            records,
            minimum_seconds: 0,
            timeline_merge_gap_ms: 0,
            colors: Default::default(),
            custom_colors: Default::default(),
            category_colors: Default::default(),
            browser_sites: Default::default(),
            category_segments: Default::default(),
            favicons: Default::default(),
            hours: [0; 24],
            categories: Vec::new(),
            category_hours: Default::default(),
        };
        for cached in [false, true, true, false] {
            let view = super::DisplayDay::from(day);
            let mut samples = Vec::new();
            for step in 0..60 {
                let started = std::time::Instant::now();
                if cached {
                    std::hint::black_box(view.overview(step >= 30));
                } else {
                    std::hint::black_box(view.dominant_records(step >= 30));
                }
                samples.push(started.elapsed().as_nanos());
            }
            samples.sort();
            eprintln!(
                "dense overview cached={cached} calls=60 p50={} p95={} max={} ns",
                samples[29], samples[56], samples[59]
            );
            day = view.day;
        }
        let mut changed = day;
        changed.records.clear();
        assert!(super::DisplayDay::from(changed).overview(false).is_empty());
    }
}

use super::*;
use gpui_kit::base::TestSupportExt;
use patina_activity_model::{Series, format_text};
use quietpro::{Icon, Palette};

use super::heatmap::HeatmapView;

impl DetailHost for DataPage {
    fn detail_load(&mut self) -> &mut DetailLoad {
        &mut self.detail_load
    }

    fn detail_source(&self, key: &str, _: &App) -> Option<DetailSource> {
        if self.displayed_view() != DataView::Detail
            || self.data_kind == SeriesKind::Category
            || self.quick_edit.is_some()
            || self.range_picker.is_some()
            || self.detail.is_some()
        {
            return None;
        }
        let frame = self.frame.as_ref()?;
        let series = frame.trend.series.iter().find(|series| series.key == key)?;
        let date = frame
            .request
            .selection
            .bounds(Local::now().date_naive())
            .and_then(|(_, end)| noon(end))
            .unwrap_or_else(|| Local::now().timestamp_millis());
        Some(DetailSource {
            client: self.client.clone(),
            date,
            web: self.data_kind == SeriesKind::Web,
            name: series.name.clone(),
            icon: self
                .icon(key)
                .and_then(|icon| Some((icon.image.clone(), icon.raster()?.color))),
        })
    }

    fn show_detail(
        &mut self,
        _: &str,
        view: Entity<History>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.detail_trigger = win.focused(cx);
        win.focus(&self.detail_focus, cx);
        self.detail = Some(view);
        cx.notify();
    }

    fn select_detail_row(&mut self, key: &str, multi: bool, cx: &mut Context<Self>) {
        self.choose_series(key, multi, cx);
    }
}

pub(super) const TREND_ROW_HEIGHT: f32 = 44.;
const TREND_ROW_GAP: f32 = 4.;

impl DataPage {
    fn trend_chart(
        &self,
        days: &[i64],
        lines: Vec<(String, Rgba, Vec<i64>)>,
        c: Palette,
        cx: &mut Context<Self>,
    ) -> quietpro::TrendChart {
        let monthly = self
            .frame
            .as_ref()
            .unwrap()
            .request
            .selection
            .monthly(Local::now().date_naive());
        let mut dates = Vec::<String>::new();
        let mut buckets = Vec::new();
        for day in days {
            let date = stamp(*day, if monthly { "%Y-%m" } else { "%Y-%m-%d" });
            if dates.last() != Some(&date) {
                dates.push(date);
            }
            buckets.push(dates.len() - 1);
        }
        let lines: Vec<_> = lines
            .into_iter()
            .map(|(name, color, values)| {
                let mut totals = vec![0i64; dates.len()];
                for (i, value) in values.iter().enumerate() {
                    totals[buckets[i]] += value;
                }
                (name, color, totals)
            })
            .collect();
        let tooltips = dates
            .iter()
            .enumerate()
            .map(|(i, date)| quietpro::TrendTooltip {
                heading: date.clone(),
                rows: lines
                    .iter()
                    .map(|(name, color, values)| quietpro::TrendTooltipRow {
                        label: name.clone(),
                        value: duration(values[i]),
                        color: *color,
                    })
                    .collect(),
            })
            .collect();
        let days = days.to_vec();
        let view = cx.weak_entity();
        let activate = (!monthly).then(|| {
            Rc::new(move |i: usize, _win: &mut Window, cx: &mut App| {
                if let Some(&day) = days.get(i) {
                    let _ = view.update(cx, |_, cx| cx.emit(super::OpenHistoryDay(day)));
                }
            }) as Rc<dyn Fn(usize, &mut Window, &mut App)>
        });
        quietpro::TrendChart {
            id: "selection-trend".into(),
            label: text(self.client.locale.get(), "data.activityTrend").into(),
            labels: dates,
            tooltips,
            series: lines
                .into_iter()
                .map(|(_, color, values)| quietpro::TrendSeries {
                    color,
                    values: values
                        .into_iter()
                        .map(|ms| ms as f32 / 3_600_000.)
                        .collect(),
                })
                .collect(),
            colors: c,
            unit: "h".into(),
            activate,
        }
    }

    fn trend_heat_header(&self, c: Palette, layout: DataLayout, cx: &mut Context<Self>) -> Div {
        let locale = self.client.locale.get();
        let title = text(locale, "data.detailHeatmap");
        let current_year = Local::now().year();
        let frame = self.frame.as_ref().unwrap();
        let earliest_year = frame
            .heat
            .earliest
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|date| date.with_timezone(&Local).year())
            .unwrap_or(current_year)
            .min(current_year);
        let previous = self.trend_heat_year.is_none_or(|year| year > earliest_year);
        let caption = frame
            .request
            .year
            .map_or_else(|| text(locale, "data.recentYear"), |year| year.to_string());
        let arrow = |next| {
            quietpro::scaled_calendar_arrow_frame(
                quietpro::IconControl::new(
                    if next {
                        "trend-heat-newer"
                    } else {
                        "trend-heat-older"
                    },
                    text(
                        locale,
                        if next {
                            "accessibility.data.newerRange"
                        } else {
                            "accessibility.data.earlierRange"
                        },
                    ),
                    if next {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronLeft
                    },
                )
                .scaled(layout.scale)
                .disabled(if next {
                    self.trend_heat_year.is_none()
                } else {
                    !previous
                })
                .action(
                    c,
                    cx.listener(move |this, _, _, cx| {
                        this.trend_heat_year = if next {
                            this.trend_heat_year
                                .filter(|year| *year < Local::now().year())
                                .map(|year| year + 1)
                        } else {
                            Some(
                                this.trend_heat_year
                                    .map_or(Local::now().year(), |year| year - 1),
                            )
                        };
                        this.select_view(true, cx);
                        cx.notify();
                    }),
                ),
                quietpro::ControlSize::Medium,
                c,
                layout.scale,
            )
        };
        div()
            .flex()
            .items_center()
            .gap(layout.scaled(8.))
            .child(
                heading(title.clone())
                    .id("destination-heat-heading")
                    .text_size(layout.scaled(16.))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .child({
                let view = cx.weak_entity();
                quietpro::segmented_with_medium_labels(
                    ("destination-heat-granularity", title),
                    std::array::from_fn::<_, 2, _>(|i| {
                        let (weekly, key) =
                            [(false, "data.heatmapDaily"), (true, "data.heatmapWeekly")][i];
                        (
                            weekly,
                            text(locale, key),
                            None,
                            self.trend_heat_mode_focus[i].clone(),
                        )
                    }),
                    self.trend_heat_weekly,
                    true,
                    c,
                    quietpro::ControlSize::Medium.scaled(layout.scale),
                    move |weekly, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.trend_heat_weekly = weekly;
                            cx.notify();
                        });
                    },
                )
            })
            .child(
                quietpro::calendar_controls()
                    .gap(layout.scaled(4.))
                    .id("destination-heat-range")
                    .role(Role::Group)
                    .aria_label(text(locale, "accessibility.data.heatmapRange"))
                    .accessibility_id("destination-heat-range")
                    .child(arrow(false))
                    .child(
                        quietpro::scaled_calendar_caption(caption.clone(), c, layout.scale)
                            .id("destination-heat-year")
                            .role(Role::Label)
                            .aria_value(caption),
                    )
                    .child(arrow(true)),
            )
    }
    fn trend_heatmap(
        &self,
        day_indices: &HashMap<NaiveDate, usize>,
        totals: &[i64],
        c: Palette,
        layout: DataLayout,
        cx: &mut Context<Self>,
    ) -> Div {
        self.render_heatmap(
            HeatmapView {
                id: "trend-heatmap",
                day_indices,
                totals,
                year: self.frame.as_ref().unwrap().request.year,
                weekly: self.trend_heat_weekly,
            },
            c,
            layout,
            cx,
        )
    }

    fn choose_series(&mut self, key: &str, multi: bool, cx: &mut Context<Self>) {
        self.selection_notice = false;
        if !multi {
            self.selected.clear();
            self.selected.insert(key.to_owned());
        } else if self.selected.contains(key) {
            if self.selected.len() > 1 {
                self.selected.remove(key);
            }
        } else if self.selected.len() < 7 {
            self.selected.insert(key.to_owned());
        } else {
            self.selection_notice = true;
        }
        cx.notify();
    }

    fn series_color(&self, s: &Series, c: Palette, win: &Window) -> Rgba {
        let icon = if self.data_kind == SeriesKind::Category {
            None
        } else {
            self.icon(&s.key)
                .and_then(|i| i.raster())
                .and_then(|r| r.color)
        };
        quietpro::activity_display_color(s.source_color(icon), c.panel, self.client.dark(win))
    }

    fn series_icon(&self, s: &Series, c: Palette, layout: DataLayout, win: &Window) -> AnyElement {
        let size = quietpro::UNFRAMED_APP_ICON_SIZE * layout.scale;
        if self.data_kind != SeriesKind::Category && s.key == "activity:anonymous" {
            crate::features::page_controls::anonymous::icon(
                self.series_color(s, c, win),
                s.name.clone(),
                size,
            )
            .into_any_element()
        } else if self.data_kind == SeriesKind::Category {
            div()
                .size(px(size))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(layout.scaled(quietpro::LEGEND_DOT_SIZE))
                        .rounded_full()
                        .bg(self.series_color(s, c, win)),
                )
                .into_any_element()
        } else {
            quietpro::unframed_app_icon(
                SharedString::from(format!("trend-icon-{}", s.key)),
                s.name.clone(),
                self.icon(&s.key)
                    .and_then(|icon| Some(icon.raster()?.pixels.clone())),
                if self.data_kind == SeriesKind::Web {
                    Icon::Globe
                } else {
                    Icon::AppWindow
                },
                c,
            )
            .size(px(size))
            .into_any_element()
        }
    }

    fn trend_row(
        &self,
        index: usize,
        c: Palette,
        layout: DataLayout,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let frame = self.frame.as_ref().expect("displayed detail frame");
        let s = &frame.trend.series[index];
        let locale = self.client.locale.get();
        let category = self.data_kind == SeriesKind::Category;
        let web = self.data_kind == SeriesKind::Web;
        let all = frame.total;
        let key = s.key.clone();
        let chosen = self.selected.contains(&s.key);
        let ms = frame.series_totals[index];
        let accessible = format_text(
            locale,
            "destinationDetail.open",
            &[("name", s.name.clone())],
        );
        let openable = !category && s.key != "activity:anonymous";
        let icon = self.series_icon(s, c, layout, win);
        let mark = if openable {
            let button = quietpro::unframed_app_icon_button(
                SharedString::from(format!("trend-open-{}", s.key)),
                accessible,
                c,
            )
            .size(layout.scaled(quietpro::UNFRAMED_APP_ICON_SIZE))
            .child(icon);
            detail_button(button, &key, cx).into_any_element()
        } else {
            icon.into_any_element()
        };
        let key_for_keyboard = key.clone();
        let quick_key = key.clone();
        let quick_name = s.name.clone();
        quietpro::object_list_item(
            SharedString::from(format!("series-{key}")),
            s.name.clone(),
            chosen,
            c,
        )
        .h(layout.scaled(TREND_ROW_HEIGHT - TREND_ROW_GAP))
        .px(layout.scaled(8.))
        .gap(layout.scaled(8.))
        .when(openable, |row| {
            let anchor =
                crate::features::page_controls::quick_edit::Trigger::for_row(&quick_key, win, cx);
            let focus = anchor.focus.clone();
            let keyboard_key = quick_key.clone();
            let keyboard_name = quick_name.clone();
            row.track_focus(&focus)
                .child(anchor.anchor())
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, win, cx| {
                    if let Some(position) = anchor.position(event) {
                        cx.stop_propagation();
                        this.open_quick_edit(
                            keyboard_key.clone(),
                            keyboard_name.clone(),
                            web,
                            position,
                            win,
                            cx,
                        );
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, win, cx| {
                        cx.stop_propagation();
                        win.focus(&focus, cx);
                        this.open_quick_edit(
                            quick_key.clone(),
                            quick_name.clone(),
                            web,
                            e.position,
                            win,
                            cx,
                        );
                    }),
                )
        })
        .child(mark)
        .child(div().flex_1().min_w_0().text_color(c.text).child(
            if !category && s.key == "activity:anonymous" {
                crate::features::page_controls::anonymous::scaled_name(c.text, layout.scale)
                    .into_any_element()
            } else {
                label(s.name.clone())
                    .truncate()
                    .text_size(layout.scaled(12.))
                    .line_height(layout.scaled(20.))
                    .into_any_element()
            },
        ))
        .child(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .items_end()
                .child(
                    label(duration(ms))
                        .text_size(layout.scaled(12.))
                        .line_height(layout.scaled(16.))
                        .text_color(c.text),
                )
                .child(
                    label(format!("{:.0}%", ms as f64 / all.max(1) as f64 * 100.))
                        .text_size(layout.scaled(12.))
                        .line_height(layout.scaled(16.))
                        .text_color(c.secondary),
                ),
        )
        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
            this.choose_series(&key, event.modifiers().control, cx)
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "space" && event.keystroke.modifiers.control {
                this.choose_series(&key_for_keyboard, true, cx);
                cx.stop_propagation();
            }
        }))
    }

    pub(super) fn trend_panel(
        &mut self,
        modes: impl IntoElement,
        c: Palette,
        layout: DataLayout,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let locale = self.client.locale.get();
        let tr = |k| text(locale, k);
        let frame = self.frame.as_ref().unwrap();
        let data = &frame.trend;
        let category = self.data_kind == SeriesKind::Category;
        let web = self.data_kind == SeriesKind::Web;
        let search_name = tr(if category {
            "data.categorySearchPlaceholder"
        } else if web {
            "data.webSearchPlaceholder"
        } else {
            "data.appSearchPlaceholder"
        });
        let search = &self.searches[self.data_kind as usize];
        search.update(cx, |f, cx| {
            f.set_placeholder(search_name.clone(), win, cx);
            f.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput)).with_label(Some(search_name.into())),
            );
        });
        let query = search.read(cx).value().trim().to_lowercase();
        let selected: Vec<_> = data
            .series
            .iter()
            .filter(|s| self.selected.contains(&s.key))
            .collect();
        let mut totals = vec![0; data.days.len()];
        for s in &selected {
            for (&i, value) in &s.daily {
                totals[i] += value;
            }
        }
        let mut status = div().flex().gap(layout.scaled(4.)).items_center();
        for s in &selected {
            status = status.child(self.series_icon(s, c, layout, win));
        }
        let mut list = div()
            .id("trend-objects")
            .test_support()
            .accessibility_id("trend-objects")
            .role(Role::Group)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(layout.scaled(4.));
        if self.selection_notice {
            list = list.child(
                div()
                    .id("selection-limit-notice")
                    .role(Role::Status)
                    .when(layout.maximized, |s| s.text_size(layout.scaled(12.)))
                    .child(tr("data.selectionLimitReached")),
            );
        }
        let matches: Vec<_> = data
            .series
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                query.is_empty()
                    || s.name.to_lowercase().contains(&query)
                    || s.key.to_lowercase().contains(&query)
            })
            .map(|(index, _)| index)
            .collect();
        if !matches.is_empty() {
            let count = matches.len();
            let row_height = layout.scaled(TREND_ROW_HEIGHT);
            let row_gap = layout.scaled(TREND_ROW_GAP);
            let rows = uniform_list(
                "trend-visible-rows",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, win, cx| {
                    range
                        .map(|row| {
                            crate::features::page_controls::keyboard_row(
                                this.rank_scroll.clone(),
                                row,
                                count,
                                cx,
                            )
                            .h(row_height)
                            .pb(row_gap)
                            .child(this.trend_row(
                                matches[row],
                                c,
                                layout,
                                win,
                                cx,
                            ))
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.rank_scroll)
            .flex_1()
            .min_h_0()
            .mb(-row_gap);
            let scroll = self.rank_scroll.0.borrow().base_handle.clone();
            let wheel_scroll = scroll.clone();
            let viewport = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .on_scroll(move |_, _, cx| {
                    if wheel_scroll.max_offset().y > px(0.) {
                        cx.stop_propagation();
                    }
                })
                .child(rows);
            list = list.child(crate::features::page_controls::scrollable_rows(
                "trend-rows-scrollbar",
                viewport,
                (&scroll, row_height),
                tr(match self.data_kind {
                    SeriesKind::App => "data.appTrend",
                    SeriesKind::Category => "data.categoryTrend",
                    SeriesKind::Web => "data.webTrend",
                }),
                locale,
                c,
                layout.scale,
            ));
        } else {
            let key = match (category, web, query.is_empty()) {
                (true, _, true) => "data.categoryTrendEmpty",
                (true, _, false) => "data.categoryTrendNoMatch",
                (_, true, true) => "data.webTrendEmpty",
                (_, true, false) => "data.webTrendNoMatch",
                (_, _, true) => "data.appTrendEmpty",
                _ => "data.appTrendNoMatch",
            };
            list = list.child(
                label(tr(key))
                    .text_color(c.secondary)
                    .text_size(layout.scaled(12.))
                    .py(layout.scaled(24.)),
            );
        }
        let sidebar = div()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(layout.scaled(12.))
            .child(
                quietpro::scaled_search_input(
                    "trend-search",
                    search,
                    tr("mapping.clearSearch"),
                    c,
                    layout.scale,
                    win,
                    cx,
                )
                .test_support(),
            )
            .child(list)
            .child(
                label(tr(if category {
                    "data.categoryInteractionHint"
                } else {
                    "data.interactionHint"
                }))
                .w_full()
                .text_right()
                .text_size(layout.scaled(12.))
                .text_color(c.secondary)
                .truncate(),
            );
        let monthly = frame.request.selection.monthly(Local::now().date_naive());
        let metrics = trend_metrics(&data.days, &totals, monthly);
        let metrics = quietpro::MetricGroup {
            id: "trend-metrics".into(),
            items: metrics.map(|(key, value)| (tr(key), value)),
            colors: c,
        }
        .with_layout(
            layout.scale,
            layout.maximized.then(|| px(layout.detail_chart_width())),
            win,
        );
        let lines: Vec<_> = selected
            .iter()
            .map(|s| {
                (
                    s.name.clone(),
                    self.series_color(s, c, win),
                    data.days
                        .iter()
                        .enumerate()
                        .map(|(i, _)| *s.daily.get(&i).unwrap_or(&0))
                        .collect(),
                )
            })
            .collect();
        let chart = layout.trend(self.trend_chart(&data.days, lines, c, cx));
        let heat = {
            let heat = &frame.heat;
            let mut values = vec![0; heat.days.len()];
            for s in &heat.series {
                if self.selected.contains(&s.key) {
                    for (&i, value) in &s.daily {
                        values[i] += value;
                    }
                }
            }
            self.trend_heatmap(&frame.heat_day_indices, &values, c, layout, cx)
        };
        let heat = div()
            .id("destination-heatmap")
            .role(Role::Group)
            .accessibility_id("destination-heatmap")
            .flex()
            .flex_col()
            .gap(layout.scaled(8.))
            .child(self.trend_heat_header(c, layout, cx))
            .child(heat);
        let trend = div()
            .flex()
            .flex_col()
            .gap(layout.scaled(quietpro::CARD_TITLE_GAP))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .flex_none()
                    .items_center()
                    .gap(layout.scaled(8.))
                    .child(
                        heading(tr("data.detailTrend"))
                            .id("destination-heading")
                            .text_size(layout.scaled(16.))
                            .test_support(),
                    )
                    .child(modes)
                    .child(status)
                    .child(div().ml_auto().flex().flex_none().child(self.range_control(
                        DataView::Detail,
                        c,
                        layout.scale,
                        cx,
                    ))),
            )
            .child(metrics)
            .child(chart);
        let main_column = layout.charts(trend, heat, c);
        layout.columns(main_column, sidebar, c)
    }
}

fn trend_metrics(days: &[i64], totals: &[i64], monthly: bool) -> [(&'static str, String); 4] {
    let total: i64 = totals.iter().sum();
    let (average_key, periods) = if monthly {
        let months = days
            .iter()
            .map(|d| stamp(*d, "%Y-%m"))
            .collect::<BTreeSet<_>>();
        ("data.monthlyAverage", months.len())
    } else {
        ("data.appTrendAverage", days.len())
    };
    [
        ("data.appTrendTotal", duration(total)),
        (average_key, duration(total / periods.max(1) as i64)),
        (
            "data.appTrendActiveDays",
            totals.iter().filter(|v| **v > 0).count().to_string(),
        ),
        (
            "data.appTrendPeakDay",
            duration(totals.iter().copied().max().unwrap_or(0)),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use crate::features::data::heatmap::heatmap_dates;
    use chrono::{Datelike, NaiveDate, Weekday};
    #[test]
    fn active_days_and_peak_day_keep_daily_granularity_in_monthly_trends() {
        use super::{duration, noon, trend_metrics};
        let days = [(1, 30), (1, 31), (2, 1), (2, 2)]
            .map(|(month, day)| noon(NaiveDate::from_ymd_opt(2024, month, day).unwrap()).unwrap());
        for mask in 0u8..16 {
            let weights = [1i64, 2, 4, 8];
            let totals = std::array::from_fn::<_, 4, _>(|i| {
                if mask & (1 << i) == 0 {
                    0
                } else {
                    weights[i] * 60_000
                }
            });
            let sum = i64::from(mask) * 60_000;
            let max = if mask == 0 {
                0
            } else {
                (1i64 << mask.ilog2()) * 60_000
            };
            for (monthly, periods, label) in [
                (false, 4, "data.appTrendAverage"),
                (true, 2, "data.monthlyAverage"),
            ] {
                assert_eq!(
                    trend_metrics(&days, &totals, monthly),
                    [
                        ("data.appTrendTotal", duration(sum)),
                        (label, duration(sum / periods)),
                        ("data.appTrendActiveDays", mask.count_ones().to_string()),
                        ("data.appTrendPeakDay", duration(max)),
                    ]
                );
            }
        }
    }
    #[test]
    fn heatmap_years_keep_calendar_alignment() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 16).unwrap();
        for year in [2024, 2025, 2026, 2012] {
            let dates = heatmap_dates(Some(year), today);
            assert_eq!(dates[0].weekday(), Weekday::Mon);
            assert_eq!(dates.last().unwrap().weekday(), Weekday::Sun);
            assert_eq!(dates.len() % 7, 0);
            let count = dates.iter().filter(|day| day.year() == year).count();
            assert_eq!(
                count,
                if year == 2024 || year == 2012 {
                    366
                } else {
                    365
                }
            );
        }
        assert_eq!(heatmap_dates(None, today).len(), 53 * 7);
    }
}

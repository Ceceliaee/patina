use super::*;
use chrono::Months;
use gpui_kit::base::{Align, POPUP_PRIORITY, Placement, Positioner};
use patina_activity_model::{Locale, format_text};
use quietpro::{CalendarDayState, Icon, IconControl, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PickerMode {
    Custom,
    Day,
    Week,
    Month,
    Year,
}

impl PickerMode {
    fn key(self) -> &'static str {
        match self {
            Self::Custom => "data.pickerModes.custom",
            Self::Day => "data.pickerModes.day",
            Self::Week => "data.pickerModes.week",
            Self::Month => "data.pickerModes.month",
            Self::Year => "data.pickerModes.year",
        }
    }
    fn adjacent(self, next: bool, view: DataView) -> Option<Self> {
        let modes: &[Self] = if view == DataView::Titles {
            &[Self::Custom, Self::Day, Self::Week, Self::Month, Self::Year]
        } else {
            &[Self::Custom, Self::Week, Self::Month, Self::Year]
        };
        neighbor(modes, self, next)
    }
}

fn neighbor<T: Copy + PartialEq>(options: &[T], current: T, next: bool) -> Option<T> {
    let index = options.iter().position(|item| *item == current)?;
    let index = if next {
        index + 1
    } else {
        index.checked_sub(1)?
    };
    options.get(index).copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RangeSelection {
    All,
    Yesterday,
    Today,
    Rolling(u64),
    Custom(NaiveDate, NaiveDate),
    Period(PickerMode, NaiveDate),
}

impl RangeSelection {
    pub(super) const INITIAL: Self = Self::Rolling(7);

    pub(super) fn monthly(self, today: NaiveDate) -> bool {
        match self {
            Self::All | Self::Rolling(365) | Self::Period(PickerMode::Year, _) => true,
            Self::Custom(_, _) => self
                .bounds(today)
                .is_some_and(|(a, b)| (b - a).num_days() + 1 > 62),
            _ => false,
        }
    }
    pub(super) fn bounds(self, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
        let (a, b) = match self {
            Self::All => return None,
            Self::Today => (today, today),
            Self::Yesterday => {
                let day = today.pred_opt()?;
                (day, day)
            }
            Self::Rolling(365) => (today.with_day(1).unwrap() - Months::new(11), today),
            Self::Rolling(n) => (today - Days::new(n - 1), today),
            Self::Custom(a, b) => (a.min(b), a.max(b)),
            Self::Period(mode, anchor) => {
                let anchor = anchor.min(today);
                match mode {
                    PickerMode::Week => {
                        let a = anchor - Days::new(anchor.weekday().num_days_from_monday().into());
                        (a, a + Days::new(6))
                    }
                    PickerMode::Month => {
                        let a = anchor.with_day(1).unwrap();
                        (a, a + Months::new(1) - Days::new(1))
                    }
                    PickerMode::Year => (
                        NaiveDate::from_ymd_opt(anchor.year(), 1, 1).unwrap(),
                        NaiveDate::from_ymd_opt(anchor.year(), 12, 31).unwrap(),
                    ),
                    PickerMode::Day | PickerMode::Custom => (anchor, anchor),
                }
            }
        };
        Some((a, b.min(today)))
    }
    fn special(self) -> bool {
        matches!(self, Self::Custom(..) | Self::Period(..))
    }
    fn for_controls(self, view: DataView, today: NaiveDate) -> Self {
        // Tabs share the selected interval, even when their shortcuts differ.
        let as_dates = match self {
            Self::Today | Self::Yesterday | Self::Period(PickerMode::Day, _) => {
                view != DataView::Titles
            }
            Self::Rolling(365) => view == DataView::Titles,
            _ => false,
        };
        if as_dates && let Some((a, b)) = self.bounds(today) {
            Self::Custom(a, b)
        } else {
            self
        }
    }
    fn label(self, locale: Locale, today: NaiveDate) -> String {
        match self {
            Self::All => text(locale, "data.allTime"),
            Self::Today => text(locale, "date.today"),
            Self::Yesterday => text(locale, "date.yesterday"),
            Self::Rolling(n) => text(
                locale,
                match n {
                    7 => "data.pastSevenDays",
                    30 => "data.pastThirtyDays",
                    _ => "data.recentYear",
                },
            ),
            Self::Custom(..) => {
                let (a, b) = self.bounds(today).unwrap();
                format_text(
                    locale,
                    "data.customDayCount",
                    &[("days", ((b - a).num_days() + 1).to_string())],
                )
            }
            Self::Period(PickerMode::Day, anchor) => anchor.to_string(),
            Self::Period(PickerMode::Week, anchor) => format_text(
                locale,
                "data.weekLabel",
                &[("week", anchor.iso_week().week().to_string())],
            ),
            Self::Period(PickerMode::Month, anchor) => format_text(
                locale,
                "date.monthLabel",
                &[("month", anchor.month().to_string())],
            ),
            Self::Period(_, anchor) => format_text(
                locale,
                "data.yearLabel",
                &[("year", anchor.year().to_string())],
            ),
        }
    }
    fn adjacent(self, next: bool, today: NaiveDate, view: DataView) -> Option<Self> {
        let current = self.for_controls(view, today);
        match current {
            Self::All | Self::Today | Self::Yesterday | Self::Rolling(_) => {
                let presets: &[Self] = if view == DataView::Titles {
                    &[
                        Self::All,
                        Self::Yesterday,
                        Self::Today,
                        Self::Rolling(7),
                        Self::Rolling(30),
                    ]
                } else {
                    &[
                        Self::All,
                        Self::Rolling(7),
                        Self::Rolling(30),
                        Self::Rolling(365),
                    ]
                };
                neighbor(presets, current, next)
            }
            Self::Custom(..) => {
                let (a, b) = current.bounds(today)?;
                let span = Days::new(((b - a).num_days() + 1) as u64);
                let (a, b) = if next {
                    (a + span, b + span)
                } else {
                    (a - span, b - span)
                };
                (b <= today).then_some(Self::Custom(a, b))
            }
            Self::Period(mode, _) => {
                let (start, _) = self.bounds(today)?;
                let anchor = match (mode, next) {
                    (PickerMode::Day, true) => start.succ_opt()?,
                    (PickerMode::Day, false) => start.pred_opt()?,
                    (PickerMode::Week, true) => start + Days::new(7),
                    (PickerMode::Week, false) => start - Days::new(7),
                    (PickerMode::Month, true) => start + Months::new(1),
                    (PickerMode::Month, false) => start - Months::new(1),
                    (_, true) => start + Months::new(12),
                    (_, false) => start - Months::new(12),
                };
                (anchor <= today).then_some(Self::Period(mode, anchor))
            }
        }
    }
}

pub(super) struct RangeControl {
    pub(super) chosen: Option<RangeSelection>,
    focus: FocusHandle,
    bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
    controls_bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
}
impl RangeControl {
    pub(super) fn new(cx: &mut Context<DataPage>) -> Self {
        Self {
            chosen: None,
            focus: cx.focus_handle(),
            bounds: Rc::new(std::cell::Cell::new(Bounds::default())),
            controls_bounds: Rc::new(std::cell::Cell::new(Bounds::default())),
        }
    }
}

pub(super) struct RangePicker {
    target: DataView,
    month: NaiveDate,
    active: NaiveDate,
    mode: PickerMode,
    first: Option<NaiveDate>,
    draft: Option<RangeSelection>,
    focus: FocusHandle,
}
impl RangePicker {
    fn choose(&mut self, date: NaiveDate) {
        self.active = date;
        if self.mode != PickerMode::Custom {
            self.draft = Some(RangeSelection::Period(self.mode, date));
        } else if let Some(start) = self.first.filter(|_| self.draft.is_none()) {
            self.draft = Some(RangeSelection::Custom(start.min(date), start.max(date)));
            self.first = None;
        } else {
            self.first = Some(date);
            self.draft = None;
        }
    }
    fn preview(&self) -> Option<(NaiveDate, NaiveDate)> {
        self.draft
            .and_then(|s| s.bounds(Local::now().date_naive()))
            .or_else(|| self.first.map(|d| (d, d)))
    }
    fn summary(&self, locale: Locale) -> String {
        if let Some((a, b)) = self.draft.and_then(|s| s.bounds(Local::now().date_naive())) {
            format!("{a} – {b}")
        } else {
            text(
                locale,
                if self.mode != PickerMode::Custom {
                    "data.pickDate"
                } else if self.first.is_some() {
                    "data.pickEndDate"
                } else {
                    "data.pickStartDate"
                },
            )
        }
    }
}

impl DataPage {
    pub(super) fn selected_range(&self, view: DataView) -> RangeSelection {
        self.ranges[view as usize].chosen.unwrap_or(match view {
            DataView::Titles => RangeSelection::Today,
            DataView::Overview | DataView::Detail => RangeSelection::INITIAL,
        })
    }

    pub(super) fn close_range(&mut self, restore: bool, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(picker) = self.range_picker.take()
            && restore
        {
            win.focus(&self.ranges[picker.target as usize].focus, cx);
        }
        cx.notify();
    }
    fn commit_range(
        &mut self,
        target: DataView,
        selection: Option<RangeSelection>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ranges[target as usize].chosen = selection;
        self.close_range(false, win, cx);
        win.focus(&self.ranges[target as usize].focus, cx);
        if target == DataView::Titles {
            self.select_titles(cx);
        } else {
            self.select_view(target == DataView::Detail, cx);
        }
        cx.notify();
    }

    fn choose_range_date(&mut self, date: NaiveDate, win: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.range_picker.as_mut() else {
            return;
        };
        if picker.mode == PickerMode::Day {
            let target = picker.target;
            self.commit_range(
                target,
                Some(RangeSelection::Period(PickerMode::Day, date)),
                win,
                cx,
            );
        } else {
            picker.choose(date);
            win.focus(&picker.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn range_control(
        &self,
        view: DataView,
        c: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let control = &self.ranges[view as usize];
        let selection = self.selected_range(view);
        let picker = self.range_picker.as_ref().filter(|p| p.target == view);
        let locale = self.client.locale.get();
        let today = Local::now().date_naive();
        let shown = match self.presented {
            Some(DataView::Titles) => self.titles.selection().unwrap_or(selection),
            Some(_) => self.frame.as_ref().unwrap().request.selection,
            None => selection,
        }
        .for_controls(view, today);
        let caption = picker.map_or_else(
            || shown.label(locale, today),
            |p| {
                p.draft
                    .map_or_else(|| text(locale, p.mode.key()), |s| s.label(locale, today))
            },
        );
        let bounds = control.bounds.clone();
        let control_bounds = control.controls_bounds.clone();
        let mut controls = quietpro::calendar_controls()
            .id(("trend-range-control", view as usize))
            .role(Role::Group)
            .aria_label(text(
                locale,
                match view {
                    DataView::Titles => "data.rangePickerTitle",
                    DataView::Overview => "accessibility.data.trendRange",
                    DataView::Detail => match self.data_kind {
                        SeriesKind::App => "accessibility.data.appTrendRange",
                        SeriesKind::Category => "accessibility.data.categoryTrendRange",
                        SeriesKind::Web => "accessibility.data.webTrendRange",
                    },
                },
            ))
            .relative()
            .child(
                canvas(move |b, _, _| control_bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            );
        if shown.special() {
            controls = controls.child(
                IconControl::new(
                    "reset-range",
                    text(
                        locale,
                        if view == DataView::Titles {
                            "accessibility.data.resetTitleRange"
                        } else {
                            "accessibility.data.resetTrendRange"
                        },
                    ),
                    Icon::RotateCcw,
                )
                .action(
                    c,
                    cx.listener(move |this, _, win, cx| this.commit_range(view, None, win, cx)),
                ),
            );
        }
        for next in [false, true] {
            if next {
                let trigger_colors = if picker.is_some() {
                    Palette {
                        secondary: c.text,
                        ..c
                    }
                } else {
                    c
                };
                controls = controls.child(
                    quietpro::calendar_trigger("open-range", caption.clone(), trigger_colors)
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .h(px(28.))
                        .min_h(px(28.))
                        .flex_none()
                        .min_w(px(80.))
                        .accessibility_label(text(locale, "data.rangePickerTitle"))
                        .aria_value(caption.clone())
                        .aria_expanded(picker.is_some())
                        .track_focus(&control.focus)
                        .child(
                            canvas(
                                {
                                    let bounds = bounds.clone();
                                    move |b, _, _| bounds.set(b)
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .on_click(cx.listener(move |this, _, win, cx| {
                            if this.range_picker.as_ref().is_some_and(|p| p.target == view) {
                                this.close_range(true, win, cx);
                                return;
                            }
                            let today = Local::now().date_naive();
                            let focus = cx.focus_handle();
                            win.focus(&focus, cx);
                            this.range_picker = Some(RangePicker {
                                target: view,
                                month: today.with_day(1).unwrap(),
                                active: today,
                                mode: PickerMode::Custom,
                                first: None,
                                draft: None,
                                focus,
                            });
                            cx.notify();
                        })),
                );
            }
            let enabled = picker.map_or_else(
                || selection.adjacent(next, today, view).is_some(),
                |p| p.mode.adjacent(next, view).is_some(),
            );
            let key = if picker.is_some() {
                if next {
                    "accessibility.data.nextPickerMode"
                } else {
                    "accessibility.data.previousPickerMode"
                }
            } else if selection.for_controls(view, today).special() {
                if next {
                    "accessibility.data.newerRange"
                } else {
                    "accessibility.data.earlierRange"
                }
            } else if view == DataView::Titles {
                if next {
                    "export.nextRange"
                } else {
                    "export.previousRange"
                }
            } else if next {
                "accessibility.data.longerTrendRange"
            } else {
                "accessibility.data.shorterTrendRange"
            };
            controls = controls.child(quietpro::calendar_arrow_frame(
                IconControl::new(
                    if next { "range-next" } else { "range-prev" },
                    text(locale, key),
                    if next {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronLeft
                    },
                )
                .disabled(!enabled)
                .action(
                    c,
                    cx.listener(move |this, _, win, cx| {
                        if let Some(p) = this.range_picker.as_mut().filter(|p| p.target == view) {
                            if let Some(mode) = p.mode.adjacent(next, view) {
                                p.mode = mode;
                                p.first = None;
                                p.draft = None;
                                win.focus(&p.focus, cx);
                                cx.notify();
                            }
                        } else if let Some(selection) = this.selected_range(view).adjacent(
                            next,
                            Local::now().date_naive(),
                            view,
                        ) {
                            this.commit_range(view, Some(selection), win, cx);
                        }
                    }),
                ),
                quietpro::ControlSize::Medium,
                c,
            ));
        }
        controls
    }
    pub(super) fn range_popup(
        &self,
        c: Palette,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let picker = self.range_picker.as_ref().unwrap();
        let target = picker.target;
        let locale = self.client.locale.get();
        let today = Local::now().date_naive();
        let month = picker.month;
        let preview = picker.preview();
        let keyboard = picker.focus.is_focused(win) && win.last_input_was_keyboard();
        let popup = quietpro::calendar_surface(c)
            .id("data-range-picker")
            .role(Role::Group)
            .aria_label(text(locale, "data.rangePickerTitle"))
            .max_h(win.viewport_size().height - px(16.))
            .on_mouse_down_out(cx.listener(move |this, e: &MouseDownEvent, win, cx| {
                if !this.ranges[target as usize]
                    .controls_bounds
                    .get()
                    .contains(&e.position)
                {
                    this.close_range(false, win, cx);
                }
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, win, cx| {
                if e.keystroke.key == "escape" {
                    this.close_range(true, win, cx);
                    cx.stop_propagation();
                }
            }));
        let mut body = quietpro::popover_scroll_body("data-range-scroll").child(
            label(picker.summary(locale))
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM),
        );
        let arrow = |next| {
            IconControl::new(
                if next {
                    "range-next-month"
                } else {
                    "range-prev-month"
                },
                text(
                    locale,
                    if next {
                        "accessibility.history.nextMonth"
                    } else {
                        "accessibility.history.previousMonth"
                    },
                ),
                if next {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronLeft
                },
            )
            .disabled(next && month + Months::new(1) > today)
            .action(
                c,
                cx.listener(move |this, _, _, cx| {
                    if let Some(p) = &mut this.range_picker {
                        p.month = if next {
                            p.month + Months::new(1)
                        } else {
                            p.month - Months::new(1)
                        };
                        p.active = p.month.min(Local::now().date_naive());

                        cx.notify();
                    }
                }),
            )
        };
        let header = quietpro::calendar_month_header(
            arrow(false),
            format_text(
                locale,
                "date.calendarMonth",
                &[
                    ("year", month.year().to_string()),
                    ("month", month.month().to_string()),
                ],
            ),
            arrow(true),
        );
        let weekdays =
            quietpro::calendar_weekdays(crate::features::page_controls::weekday_labels(locale), c);
        let mut grid = div()
            .id("range-grid")
            .role(Role::Grid)
            .aria_label(text(
                locale,
                if picker.mode == PickerMode::Day {
                    "data.pickDate"
                } else if picker.first.is_some() && picker.draft.is_none() {
                    "data.pickEndDate"
                } else {
                    "data.pickStartDate"
                },
            ))
            .track_focus(&picker.focus)
            .tab_stop(true)
            .flex()
            .flex_col()
            .flex_none()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, win, cx| {
                let Some(p) = &mut this.range_picker else {
                    return;
                };
                if !p.focus.is_focused(win) || e.keystroke.modifiers.modified() {
                    return;
                }
                let date = match e.keystroke.key.as_str() {
                    "left" => p.active - Days::new(1),
                    "right" => p.active + Days::new(1),
                    "up" => p.active - Days::new(7),
                    "down" => p.active + Days::new(7),
                    "home" => {
                        p.active - Days::new(p.active.weekday().num_days_from_monday().into())
                    }
                    "end" => {
                        p.active + Days::new((6 - p.active.weekday().num_days_from_monday()).into())
                    }
                    "pageup" => p.active - Months::new(1),
                    "pagedown" => p.active + Months::new(1),
                    "enter" | "space" => {
                        let date = p.active;
                        this.choose_range_date(date, win, cx);
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                }
                .min(Local::now().date_naive());
                p.active = date;
                p.month = date.with_day(1).unwrap();

                cx.notify();
                cx.stop_propagation();
            }));
        let start = month - Days::new(month.weekday().num_days_from_monday().into());
        for week in 0_usize..6 {
            let mut row = quietpro::calendar_week(("range-week", week));
            for day in 0..7 {
                let date = start + Days::new((week * 7 + day) as u64);
                let enabled = date <= today && noon(date).is_some();
                let inside = preview.is_some_and(|(a, b)| date >= a && date <= b);
                let endpoint = preview.is_some_and(|(a, b)| date == a || date == b);
                let item = quietpro::calendar_day(
                    SharedString::from(format!("range-{date}")),
                    date.to_string(),
                    date.day(),
                    CalendarDayState {
                        enabled,
                        selected: endpoint,
                        in_range: inside,
                        active: date == picker.active,
                        keyboard,
                        outside_month: date.month() != month.month(),
                        today: date == today,
                    },
                    c,
                )
                .when(enabled, |d| {
                    d.on_mouse_down(MouseButton::Left, |_, win, _| win.prevent_default())
                        .on_click(cx.listener(move |this, _, win, cx| {
                            this.choose_range_date(date, win, cx);
                            cx.stop_propagation();
                        }))
                });
                row = row.child(quietpro::calendar_range_cell(
                    item,
                    inside,
                    preview.is_some_and(|(a, _)| date > a),
                    preview.is_some_and(|(_, b)| date < b),
                    c,
                ));
            }
            grid = grid.child(row);
        }

        body = body.child(header).child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .child(weekdays)
                .child(grid),
        );
        body = body.child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .flex_none()
                .child(
                    quietpro::text_button("cancel-range", text(locale, "common.cancel"), c, true)
                        .on_click(cx.listener(|this, _, win, cx| this.close_range(true, win, cx))),
                )
                .when(picker.mode != PickerMode::Day, |footer| {
                    footer.child(
                        quietpro::text_button(
                            "apply-dates",
                            text(locale, "data.applyRange"),
                            c,
                            picker.draft.is_some(),
                        )
                        .on_click(cx.listener(|this, _, win, cx| {
                            if let Some((target, s)) = this
                                .range_picker
                                .as_ref()
                                .and_then(|p| p.draft.map(|s| (p.target, s)))
                            {
                                this.commit_range(target, Some(s), win, cx);
                            }
                        })),
                    )
                }),
        );
        deferred(
            Positioner::side(self.ranges[target as usize].bounds.get())
                .placement(Placement::Bottom)
                .align(Align::Center)
                .offset(px(4.))
                .margin(px(8.))
                .occlude()
                .child(popup.child(body.test_support()).test_support()),
        )
        .with_priority(POPUP_PRIORITY)
    }
}

#[cfg(test)]
mod tests {
    use super::{DataView, PickerMode, RangeSelection};
    use chrono::{Datelike, Days, NaiveDate};
    #[test]
    fn year_granularity_does_not_change_with_available_days() {
        let today = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        assert!(RangeSelection::Period(PickerMode::Year, today).monthly(today));
        assert!(RangeSelection::All.monthly(today));
        assert!(RangeSelection::Rolling(365).monthly(today));
        assert!(!RangeSelection::Period(PickerMode::Month, today).monthly(today));
        assert!(!RangeSelection::Custom(today - Days::new(61), today).monthly(today));
        assert!(RangeSelection::Custom(today - Days::new(62), today).monthly(today));
    }
    #[test]
    fn range_navigation_matches_legacy_control() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 16).unwrap();
        let view = DataView::Overview;
        assert_eq!(
            RangeSelection::Rolling(7).adjacent(false, today, view),
            Some(RangeSelection::All)
        );
        assert_eq!(
            RangeSelection::All.adjacent(true, today, view),
            Some(RangeSelection::Rolling(7))
        );
        assert_eq!(
            RangeSelection::Rolling(365).adjacent(true, today, view),
            None
        );
        assert_eq!(
            RangeSelection::Rolling(365).bounds(today),
            Some((NaiveDate::from_ymd_opt(2025, 12, 1).unwrap(), today))
        );
        let custom = RangeSelection::Custom(today, today - Days::new(2));
        assert_eq!(custom.bounds(today), Some((today - Days::new(2), today)));
        assert_eq!(
            custom.adjacent(false, today, view),
            Some(RangeSelection::Custom(
                today - Days::new(5),
                today - Days::new(3)
            ))
        );
        assert_eq!(custom.adjacent(true, today, view), None);
        let current = RangeSelection::Period(PickerMode::Month, today);
        assert_eq!(
            current.bounds(today),
            Some((today.with_day(1).unwrap(), today))
        );
        assert_eq!(current.adjacent(true, today, view), None);
        assert_eq!(PickerMode::Custom.adjacent(false, view), None);
        assert_eq!(
            PickerMode::Custom.adjacent(true, view),
            Some(PickerMode::Week)
        );
        assert_eq!(PickerMode::Year.adjacent(true, view), None);
    }

    #[test]
    fn shared_dates_keep_their_bounds_across_view_specific_controls() {
        let first = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let last = first.pred_opt().unwrap();
        let yesterday = RangeSelection::Yesterday;
        assert_eq!(yesterday.bounds(first), Some((last, last)));
        assert_eq!(
            yesterday.bounds(first.succ_opt().unwrap()),
            Some((first, first))
        );
        let fixed = RangeSelection::Period(PickerMode::Day, last);
        assert_eq!(fixed.bounds(first), fixed.bounds(first.succ_opt().unwrap()));
        for view in [DataView::Overview, DataView::Detail] {
            for range in [yesterday, fixed] {
                assert_eq!(
                    range.for_controls(view, first),
                    RangeSelection::Custom(last, last)
                );
            }
        }
        let year = RangeSelection::Rolling(365);
        let inherited = year.for_controls(DataView::Titles, first);
        assert!(inherited.special());
        assert_eq!(inherited.bounds(first), year.bounds(first));
    }

    #[test]
    fn range_labels_use_existing_translations() {
        use patina_activity_model::{Locale, format_text};
        for (locale, expected) in [
            (
                Locale::EnUs,
                ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
            ),
            (Locale::ZhCn, ["一", "二", "三", "四", "五", "六", "日"]),
            (Locale::RuRu, ["пн", "вт", "ср", "чт", "пт", "сб", "вс"]),
            (
                Locale::Es,
                ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
            ),
        ] {
            assert_eq!(
                crate::features::page_controls::weekday_labels(locale),
                expected
            );
        }
        assert_eq!(
            format_text(Locale::EnUs, "date.monthLabel", &[("month", "11".into())]),
            "Nov"
        );
        assert_eq!(
            format_text(Locale::Es, "data.customDayCount", &[("days", "1".into())]),
            "1 día"
        );
        assert_eq!(
            format_text(Locale::Es, "data.customDayCount", &[("days", "2".into())]),
            "2 días"
        );
    }
}

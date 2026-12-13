use super::paged;
use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveTime, TimeZone};
use patina_activity::{ActivityQueries, Locale, SeriesKind};
use patina_activity_model::views::analysis::{DataRange, DayPeriod};
use patina_cli_protocol::{Dimension, Error, Range, Reply, Request};
use serde_json::{Value, json};

pub(super) struct Dates {
    pub start: DateTime<Local>,
    pub end: DateTime<Local>,
    range: DataRange,
}

fn at(day: NaiveDate, time: NaiveTime) -> Option<DateTime<Local>> {
    Local.from_local_datetime(&day.and_time(time)).earliest()
}
fn day(s: &str) -> Option<NaiveDate> {
    (s.len() == 10).then(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())?
}

impl Dates {
    pub fn parse(input: &Range) -> Option<Self> {
        let today = Local::now().date_naive();
        let monday =
            today.checked_sub_days(Days::new(today.weekday().num_days_from_monday().into()))?;
        let first = today.with_day(1)?;
        let (start, last) = match input.dates.as_str() {
            "today" => (today, today),
            "yesterday" => (today.pred_opt()?, today.pred_opt()?),
            "this-week" => (monday, today),
            "last-week" => (monday.checked_sub_days(Days::new(7))?, monday.pred_opt()?),
            "this-month" => (first, today),
            "last-month" => (first.checked_sub_months(Months::new(1))?, first.pred_opt()?),
            raw => match raw.split_once("..") {
                Some((a, b)) => (day(a)?, day(b)?),
                None => (day(raw)?, day(raw)?),
            },
        };
        if start > today || !(0..366).contains(&(last - start).num_days()) {
            return None;
        }
        let period = match input.period.as_str() {
            "all" => DayPeriod::All,
            "overnight" => DayPeriod::Overnight,
            "morning" => DayPeriod::Morning,
            "afternoon" => DayPeriod::Afternoon,
            "evening" => DayPeriod::Evening,
            _ => return None,
        };
        let start = at(start, NaiveTime::MIN)?;
        let end = at(last.succ_opt()?, NaiveTime::MIN)?;
        if start.timestamp_millis() < 0 {
            return None;
        }
        Some(Self {
            start,
            end,
            range: DataRange {
                dates: Some((start.timestamp_millis(), end.timestamp_millis() - 1)),
                period,
            },
        })
    }
    fn metadata(&self) -> Value {
        json!({"start":self.start.to_rfc3339(),"end_exclusive":self.end.to_rfc3339(),"time_zone":"local",
            "period_hours":self.range.period.hours(),"as_of_ms":Local::now().timestamp_millis(),"unit":"ms"})
    }
    fn clip(&self, from: Option<&str>, to: Option<&str>) -> Option<(i64, i64)> {
        let date = self.start.date_naive();
        if date.succ_opt()? != self.end.date_naive() {
            return None;
        }
        let boundary = |h| {
            if h == 24 {
                Some(self.end)
            } else {
                at(date, NaiveTime::from_hms_opt(h, 0, 0)?)
            }
        };
        let clock = |s: &str| at(date, NaiveTime::parse_from_str(s, "%H:%M").ok()?);
        let (lo, hi) = self.range.period.hours();
        let a = boundary(lo)?.max(match from {
            Some(v) => clock(v)?,
            None => self.start,
        });
        let b = boundary(hi)?.min(match to {
            Some("24:00") | None => self.end,
            Some(v) => clock(v)?,
        });
        (a < b).then_some((a.timestamp_millis(), b.timestamp_millis()))
    }
}

pub(super) async fn query(
    q: &ActivityQueries,
    locale: Locale,
    last: Option<i64>,
    request: Request,
) -> Result<Reply, Error> {
    let range = match &request {
        Request::Summary { range, .. }
        | Request::Timeline { range, .. }
        | Request::Search { range, .. }
        | Request::Titles { range, .. } => range,
        _ => return Err(Error::InvalidInput),
    };
    let dates = Dates::parse(range).ok_or(Error::InvalidInput)?;
    let mut meta = dates.metadata();
    let range = dates.range;
    let mut term = None;
    let mut daily = false;
    match &request {
        Request::Search { query, .. } if query.trim().is_empty() => {
            return Err(Error::InvalidInput);
        }
        Request::Search { query, .. } => term = Some(query.to_lowercase()),
        Request::Summary { daily: flag, .. } => daily = *flag,
        _ => {}
    }
    let failed = |_: String| Error::Failed;
    Ok(match request {
        Request::Summary { by, page, .. } | Request::Search { by, page, .. } => {
            let kind = match by {
                Dimension::App => SeriesKind::App,
                Dimension::Website => SeriesKind::Web,
                Dimension::Category => SeriesKind::Category,
            };
            let trends = q.trends(range, kind, locale).await.map_err(failed)?;
            let mut rows = trends
                .series
                .into_iter()
                .filter(|s| {
                    term.as_ref().is_none_or(|query| {
                        s.key != "activity:anonymous" && s.name.to_lowercase().contains(query)
                    })
                })
                .map(|s| (s.daily.values().sum::<i64>(), s))
                .collect::<Vec<_>>();
            rows.sort_by(|(av, a), (bv, b)| bv.cmp(av).then_with(|| a.key.cmp(&b.key)));
            meta["total_ms"] = json!(rows.iter().map(|(ms, _)| *ms).sum::<i64>());
            meta["by"] = json!(by);
            if daily {
                meta["days_ms"] = json!(trends.days)
            }
            paged(
                meta,
                rows.into_iter().map(|(ms, s)| {
                    let mut row = json!({"id":s.key,"name":s.name,"duration_ms":ms});
                    if daily {
                        row["daily_ms"] = json!(
                            (0..trends.days.len())
                                .map(|i| s.daily.get(&i).copied().unwrap_or_default())
                                .collect::<Vec<_>>()
                        )
                    }
                    row
                }),
                page,
            )
        }
        Request::Timeline {
            app,
            web,
            from,
            to,
            page,
            ..
        } => {
            let (lo, hi) = dates
                .clip(from.as_deref(), to.as_deref())
                .ok_or(Error::InvalidInput)?;
            let history = q
                .history_source(
                    dates.start.timestamp_millis(),
                    app.clone(),
                    false,
                    web,
                    locale,
                    last,
                )
                .await
                .map_err(failed)?;
            meta["start_ms"] = json!(lo);
            meta["end_exclusive_ms"] = json!(hi);
            let mut spans = history
                .timeline_records(true)
                .iter()
                .filter_map(|r| {
                    let a = r.start.max(lo);
                    let b = r.end.min(hi);
                    (a < b && app.as_ref().is_none_or(|id| id == &r.key)).then_some((a, b, r))
                })
                .map(|(a, b, r)| (a, b, r.clone()))
                .collect::<Vec<_>>();
            spans.sort_by(|a, b| (a.0, a.1, &a.2.key).cmp(&(b.0, b.1, &b.2.key)));
            paged(
                meta,
                spans.into_iter().map(|(a, b, r)| {
                    json!({"id":r.key,"name":r.name,"category":r.category,
                "start_ms":a,"end_ms":b,"duration_ms":b-a,"current":r.current})
                }),
                page,
            )
        }
        Request::Titles {
            app,
            query,
            title,
            page,
            ..
        } => {
            if let Some(title) = title {
                let app = app
                    .filter(|_| query.is_none() && !title.trim().is_empty())
                    .ok_or(Error::InvalidInput)?;
                let spans = q
                    .title_intervals(range, &app, &title, locale, last)
                    .await
                    .map_err(failed)?;
                paged(
                    meta,
                    spans.into_iter().map(
                        |s| json!({"start_ms":s.start,"end_ms":s.end,"duration_ms":s.duration}),
                    ),
                    page,
                )
            } else {
                let report = q.title_usage(range, locale, last).await.map_err(failed)?;
                let term = query.map(|s| s.to_lowercase());
                paged(meta,report.rows.into_iter().filter(|r|app.as_ref().is_none_or(|a|a==&r.app)
                     && term.as_ref().is_none_or(|t|r.title.to_lowercase().contains(t))).map(|r|
                    json!({"id":r.app,"name":r.name,"title":r.title,"duration_ms":r.duration,"interval_count":r.interval_count})),page)
            }
        }
        _ => return Err(Error::InvalidInput),
    })
}

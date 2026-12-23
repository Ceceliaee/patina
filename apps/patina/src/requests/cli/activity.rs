use super::paged;
use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveTime, TimeZone};
use patina_activity::{ActivityQueries, Locale, SeriesKind};
use patina_activity_model::views::analysis::{DataRange, DayPeriod, Trends};
use patina_cli_protocol::{Dimension, Error, Page, Range, Reply, Request};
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

fn summary(
    mut meta: Value,
    trends: Trends,
    by: Dimension,
    term: Option<&str>,
    daily: bool,
    page: Page,
) -> Reply {
    let mut rows = trends
        .series
        .into_iter()
        .filter(|s| {
            term.is_none_or(|query| {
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
    paged(meta, rows.into_iter(), page, |(ms, s)| {
        let mut row = json!({"id":s.key,"name":s.name,"duration_ms":ms});
        if daily {
            row["daily_ms"] = json!(
                (0..trends.days.len())
                    .map(|i| s.daily.get(&i).copied().unwrap_or_default())
                    .collect::<Vec<_>>()
            )
        }
        row
    })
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
            summary(meta, trends, by, term.as_deref(), daily, page)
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
            let records = history.timeline_records(true);
            let mut spans = records
                .iter()
                .filter_map(|r| {
                    let a = r.start.max(lo);
                    let b = r.end.min(hi);
                    (a < b && app.as_ref().is_none_or(|id| id == &r.key)).then_some((a, b, r))
                })
                .collect::<Vec<_>>();
            spans.sort_by(|a, b| (a.0, a.1, &a.2.key).cmp(&(b.0, b.1, &b.2.key)));
            paged(meta, spans.into_iter(), page, |(a, b, r)| {
                json!({"id":r.key,"name":r.name,"category":r.category,
                "start_ms":a,"end_ms":b,"duration_ms":b-a,"current":r.current})
            })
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
                    spans.into_iter(),
                    page,
                    |s| json!({"start_ms":s.start,"end_ms":s.end,"duration_ms":s.duration}),
                )
            } else {
                let report = q.title_usage(range, locale, last).await.map_err(failed)?;
                let term = query.map(|s| s.to_lowercase());
                let matches = report.rows.into_iter().filter(|r| {
                    app.as_ref().is_none_or(|a| a == &r.app)
                        && term
                            .as_ref()
                            .is_none_or(|t| r.title.to_lowercase().contains(t))
                });
                paged(
                    meta,
                    matches,
                    page,
                    |r| json!({"id":r.app,"name":r.name,"title":r.title,"duration_ms":r.duration,"interval_count":r.interval_count}),
                )
            }
        }
        _ => return Err(Error::InvalidInput),
    })
}

#[cfg(test)]
mod summary_tests {
    use super::*;
    use patina_activity_model::views::analysis::Series;

    #[test]
    fn summary_pages_preserve_matches_ties_daily_values_and_totals() {
        let read = |offset, limit| {
            let rows = [
                ("z", "App Z", 7),
                ("a", "APP A", 7),
                ("activity:anonymous", "App", 50),
                ("w", "Other", 100),
                ("top", "App T", 8),
                ("last", "app L", 1),
            ];
            let series = rows
                .into_iter()
                .map(|(key, name, ms)| Series {
                    key: key.into(),
                    name: name.into(),
                    daily: [(365, ms)].into(),
                    color: 0,
                    custom_color: None,
                    favicon: None,
                })
                .collect();
            summary(
                json!({}),
                Trends {
                    earliest: None,
                    days: (0..366).collect(),
                    series,
                },
                Dimension::App,
                Some("app"),
                true,
                Page { offset, limit },
            )
            .data
        };
        let full = read(0, 1000);
        let pages = [read(0, 3), read(3, 3), read(7, 3)];
        for page in &pages {
            assert_eq!(page["count"], 4);
            assert_eq!(page["total_ms"], 23);
            assert_eq!(page["days_ms"], full["days_ms"]);
        }
        assert_eq!(pages[0]["next_offset"], 3);
        assert!(pages[1]["next_offset"].is_null());
        assert_eq!(pages[2]["items"], json!([]));
        let rows: Vec<_> = pages
            .iter()
            .flat_map(|p| p["items"].as_array().unwrap())
            .collect();
        assert_eq!(json!(rows), full["items"]);
        for (row, (id, ms)) in rows
            .iter()
            .zip([("top", 8), ("a", 7), ("z", 7), ("last", 1)])
        {
            assert_eq!(row["id"], id);
            assert_eq!(row["duration_ms"], ms);
            assert_eq!(row["daily_ms"][364], 0);
            assert_eq!(row["daily_ms"][365], ms);
        }
    }
}

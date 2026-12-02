use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

pub(super) struct ScheduleCalendar {
    time: NaiveTime,
    weekday: Option<Weekday>,
}

impl ScheduleCalendar {
    pub(super) fn new(local_minutes: u16, iso_weekday: Option<u8>) -> Option<Self> {
        let time = NaiveTime::from_num_seconds_from_midnight_opt(u32::from(local_minutes) * 60, 0)?;
        let weekday = match iso_weekday {
            Some(day) => Some(Weekday::try_from(day.checked_sub(1)?).ok()?),
            None => None,
        };
        Some(Self { time, weekday })
    }

    pub(super) fn latest_due_date(
        self,
        now: NaiveDateTime,
        anchor: NaiveDateTime,
    ) -> Option<NaiveDate> {
        let mut date = now.date();
        if now.time() < self.time {
            date = date.pred_opt()?;
        }
        if let Some(weekday) = self.weekday {
            let days =
                (date.weekday().num_days_from_monday() + 7 - weekday.num_days_from_monday()) % 7;
            date = date.checked_sub_signed(Duration::days(i64::from(days)))?;
        }
        (date.and_time(self.time) >= anchor).then_some(date)
    }

    pub(super) fn next_date(self, now: NaiveDateTime) -> Option<NaiveDate> {
        let date = now.date();
        let Some(weekday) = self.weekday else {
            return if now.time() < self.time {
                Some(date)
            } else {
                date.succ_opt()
            };
        };
        let mut days =
            (weekday.num_days_from_monday() + 7 - date.weekday().num_days_from_monday()) % 7;
        if days == 0 && now.time() >= self.time {
            days = 7;
        }
        date.checked_add_signed(Duration::days(i64::from(days)))
    }
}

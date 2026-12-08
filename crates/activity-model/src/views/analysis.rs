use crate::activity_read_model::ANONYMOUS_ACTIVITY_KEY;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum DayPeriod {
    #[default]
    All,
    Overnight,
    Morning,
    Afternoon,
    Evening,
}

impl DayPeriod {
    pub fn hours(self) -> (u32, u32) {
        match self {
            Self::All => (0, 24),
            Self::Overnight => (0, 6),
            Self::Morning => (6, 12),
            Self::Afternoon => (12, 18),
            Self::Evening => (18, 24),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DataRange {
    pub dates: Option<(i64, i64)>,
    pub period: DayPeriod,
}

impl From<Option<(i64, i64)>> for DataRange {
    fn from(dates: Option<(i64, i64)>) -> Self {
        Self {
            dates,
            period: DayPeriod::All,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum SeriesKind {
    #[default]
    App,
    Category,
    Web,
}
#[derive(Serialize, Deserialize)]
pub struct Series {
    pub key: String,
    pub name: String,
    pub daily: BTreeMap<usize, i64>,
    pub color: u32,
    pub custom_color: Option<u32>,
    pub favicon: Option<String>,
}
impl Series {
    pub fn source_color(&self, icon: Option<u32>) -> u32 {
        crate::color::source_color(
            self.key == ANONYMOUS_ACTIVITY_KEY,
            self.custom_color,
            icon,
            self.color,
        )
    }
}
#[derive(Serialize, Deserialize)]
pub struct Trends {
    pub earliest: Option<i64>,
    pub days: Vec<i64>,
    pub series: Vec<Series>,
}

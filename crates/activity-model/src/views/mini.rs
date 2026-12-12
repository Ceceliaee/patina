use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorAffinity {
    pub name: Option<String>,
    pub work_area: Rect,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    #[default]
    Top,
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    pub monitor: Option<MonitorAffinity>,
    pub edge: Option<Edge>,
    pub last_edge: Edge,
    pub anchor: f64,
    pub floating: Option<Rect>,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            monitor: None,
            edge: Some(Edge::Top),
            last_edge: Edge::Top,
            anchor: 0.5,
            floating: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MiniPreferences {
    pub placement: Placement,
    pub held: bool,
    pub appearance: MiniAppearance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MiniAppearance {
    pub size_percent: u16,
    pub transparency_percent: u16,
}

impl Default for MiniAppearance {
    fn default() -> Self {
        Self {
            size_percent: 100,
            transparency_percent: 0,
        }
    }
}

impl MiniAppearance {
    pub const MIN_SIZE: u16 = 50;
    pub const MAX_SIZE: u16 = 150;
    pub const MAX_TRANSPARENCY: u16 = 60;
    pub const STEP: u16 = 5;

    pub fn normalized(self) -> Self {
        let step = |value: u16| (value + Self::STEP / 2) / Self::STEP * Self::STEP;
        Self {
            size_percent: step(self.size_percent.clamp(Self::MIN_SIZE, Self::MAX_SIZE)),
            transparency_percent: step(self.transparency_percent.min(Self::MAX_TRANSPARENCY)),
        }
    }

    pub fn scale(self) -> f32 {
        f32::from(self.size_percent) / 100.
    }
}

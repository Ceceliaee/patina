use super::{OVERVIEW_MIN_WIDTH, RANKING_ROW_HEIGHT};
use crate::windows::main::MainLayout;
use gpui_kit::{Pixels, Window, px};
use quietpro::{APP_CARD_GAP, CARD_GAP, CONTENT_INSET};

#[derive(Clone, Copy)]
pub(super) struct TodayLayout {
    pub maximized: bool,
    pub scale: f32,
    pub overview_width: f32,
    ranking_width: f32,
}

impl TodayLayout {
    pub fn for_window(window: &Window) -> Self {
        Self::new(MainLayout::for_window(window))
    }

    fn new(main: MainLayout) -> Self {
        let MainLayout {
            maximized,
            scale,
            page_width,
        } = main;
        let columns = f32::from(page_width) - 2. * (CONTENT_INSET * scale + 1.) - CARD_GAP * scale;
        let mut overview_width = columns * 0.45;
        if !maximized {
            overview_width = overview_width.max(OVERVIEW_MIN_WIDTH);
        }
        Self {
            maximized,
            scale,
            overview_width,
            ranking_width: columns - overview_width,
        }
    }

    pub fn scaled(self, logical: f32) -> Pixels {
        px(logical * self.scale)
    }

    pub fn inset(self) -> Pixels {
        self.scaled(CONTENT_INSET) + px(1.)
    }

    pub fn chart_width(self) -> f32 {
        self.overview_width - 2. * f32::from(self.inset())
    }

    pub fn stacked_ranking(self) -> bool {
        self.maximized && self.ranking_width < 352. * self.scale
    }

    pub fn track_width(self) -> Pixels {
        if self.maximized {
            px((self.ranking_width * 0.22).clamp(100. * self.scale, 160. * self.scale))
        } else {
            px(100.)
        }
    }

    pub fn row_height(self) -> Pixels {
        self.scaled(if self.stacked_ranking() {
            76.
        } else {
            RANKING_ROW_HEIGHT
        })
    }

    pub fn row_step(self) -> Pixels {
        self.row_height() + self.scaled(APP_CARD_GAP)
    }

    pub fn donut_size(self, height: f32) -> f32 {
        let width = self.chart_width();
        let base = if width < 320. {
            quietpro::DONUT_COMPACT_SIZE
        } else {
            quietpro::DONUT_SIZE
        };
        if self.maximized {
            (height * 0.89).min(width * 0.43).clamp(base, 320.)
        } else {
            base
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    #[test]
    fn overview_and_ranking_share_the_space_between_insets() {
        for (w, h) in [(810., 1080.), (1366., 728.), (2048., 1104.), (3440., 1440.)] {
            let viewport = size(px(w), px(h));
            for maximized in [true, false] {
                let layout = TodayLayout::new(MainLayout::new(viewport, maximized));
                let share = layout.overview_width / (layout.overview_width + layout.ranking_width);
                assert!((share - 0.45).abs() < 0.001);
                assert_eq!(layout.stacked_ranking(), maximized && w == 810.);
                assert_eq!(
                    layout.row_step(),
                    layout.row_height() + layout.scaled(APP_CARD_GAP)
                );
            }
        }
    }

    #[test]
    fn maximized_today_defaults_to_125_percent_when_both_axes_fit() {
        let layout =
            |w, h, maximized| TodayLayout::new(MainLayout::new(size(px(w), px(h)), maximized));
        let windowed = layout(2560., 1440., false);
        assert_eq!(windowed.scale, 1.);
        assert_eq!(windowed.donut_size(600.), quietpro::DONUT_SIZE);
        assert_eq!(windowed.row_step(), px(RANKING_ROW_HEIGHT + APP_CARD_GAP));
        assert_eq!(layout(3440., 720., true).scale, 1.);
        assert_eq!(layout(1280., 1920., true).scale, 1.);
        assert_eq!(layout(1440., 1080., true).scale, 1.125);
        assert_eq!(layout(1920., 810., true).scale, 1.125);
        assert_eq!(layout(1600., 900., true).scale, 1.25);
        assert_eq!(layout(2048., 1104., true).scale, 1.25);
        let large = layout(2560., 1440., true);
        assert_eq!(large.scale, 1.25);
        assert_eq!(large.donut_size(600.), 320.);
        assert!(large.donut_size(200.) <= 200.);
    }
}

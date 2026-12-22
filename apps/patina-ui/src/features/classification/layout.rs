use super::*;
use crate::windows::main::MainLayout;

pub(super) fn available_dialog_width(viewport: Size<Pixels>, scale: f32) -> Pixels {
    (viewport.width - px(quietpro::DIALOG_WINDOW_MARGIN * 2. * scale)).max(px(0.))
}

// Round the width of a standard windowed card up to the next grid step.
const MIN_CARD_WIDTH: f32 = 416.;
pub(super) const CARD_ICON_SIZE: f32 = 40.;
pub(super) const CARD_CONTENT_GAP: f32 = 12.;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct RuleGrid {
    pub scale: f32,
    pub columns: usize,
    pub category_width: Option<Pixels>,
    height: Pixels,
}

impl RuleGrid {
    pub fn for_window(win: &Window) -> Self {
        Self::new(MainLayout::for_window(win), win.viewport_size().height)
    }

    fn new(main: MainLayout, height: Pixels) -> Self {
        // Reserve both the outer frame and the list card's border and inset.
        let scale = main.scale;
        let inset = quietpro::CONTENT_INSET * scale + 1.;
        let width = f32::from(main.page_width) - 4. * inset;
        let gap = APP_CARD_GAP * scale;
        let columns = if main.maximized {
            (((width + gap) / (MIN_CARD_WIDTH * scale + gap)).floor() as usize).clamp(2, 4)
        } else {
            2
        };
        let category_width = main.maximized.then(|| {
            let card = (width + gap) / columns as f32 - gap;
            // Split the space after the icon and both gaps between details and controls.
            let available = card - 2. * inset - (CARD_ICON_SIZE + 2. * CARD_CONTENT_GAP) * scale;
            px((available * 0.5).floor().max(0.))
        });
        Self {
            scale,
            columns,
            category_width,
            height,
        }
    }

    pub fn scaled(self, value: f32) -> Pixels {
        px(value * self.scale)
    }

    pub fn card_height(self) -> Pixels {
        self.scaled(92.)
    }

    pub fn row_height(self) -> Pixels {
        self.card_height() + self.scaled(APP_CARD_GAP)
    }

    fn row_top(self, index: usize) -> Pixels {
        self.row_height() * (index / self.columns) as f32
    }

    pub fn preload(self, offset: Pixels) -> (usize, usize) {
        let pitch = f32::from(self.row_height());
        let row = (-f32::from(offset) / pitch) as usize;
        let count = (f32::from(self.height) / pitch).ceil() as usize;
        (
            row.saturating_sub(1) * self.columns,
            (count + 2) * self.columns,
        )
    }

    // Keep the first partially visible card in the top row when the grid reflows.
    pub fn reflow(self, next: Self, scroll: &ScrollHandle) {
        if self.scale != next.scale || self.columns != next.columns {
            let offset = scroll.offset();
            let row = -f32::from(offset.y) / f32::from(self.row_height());
            let first = row as usize * self.columns;
            let top = next.row_top(first) + next.row_height() * row.fract();
            scroll.set_offset(point(offset.x, -top));
        }
    }
}

#[derive(Default)]
pub(super) struct LinkLayout {
    visible: Vec<String>,
    slots: Option<Vec<String>>,
    active: Option<String>,
    view: String,
    restore: Option<(String, Pixels)>,
    focus_target: bool,
    pub pointer_down: bool,
}

impl LinkLayout {
    pub fn regroup(&mut self, source: &str, target: String, scroll: &ScrollHandle, grid: RuleGrid) {
        if let Some(index) = self.visible.iter().position(|key| key == source) {
            self.restore = Some((target, scroll.offset().y + grid.row_top(index)));
        }
        self.slots = None;
        self.active = None;
        self.focus_target = true;
    }

    pub fn arrange(
        &mut self,
        keys: Vec<String>,
        active: Option<&str>,
        view: String,
        scroll: &ScrollHandle,
        grid: RuleGrid,
    ) -> (Vec<String>, Option<String>) {
        let view_changed = self.view != view;
        if view_changed {
            *self = Self {
                view,
                ..Self::default()
            };
        }
        if view_changed {
            self.visible = keys.clone();
        }
        let active = active.filter(|key| keys.iter().any(|k| k == key));
        if active.is_some() && self.active.as_deref() != active {
            self.slots = Some(self.slots.take().unwrap_or_else(|| self.visible.clone()));
            self.active = active.map(str::to_owned);
        }
        let mut focus = None;
        if active.is_none() && (!self.pointer_down || self.focus_target) {
            if self.restore.is_none()
                && let Some(previous) = self.active.take()
            {
                let index = self
                    .visible
                    .iter()
                    .position(|key| key == &previous)
                    .unwrap_or(0);
                let anchor = self
                    .visible
                    .iter()
                    .enumerate()
                    .filter(|(_, key)| keys.contains(key))
                    .min_by_key(|(i, _)| i.abs_diff(index));
                if let Some((i, key)) = anchor {
                    self.restore = Some((key.clone(), scroll.offset().y + grid.row_top(i)));
                }
            }
            self.slots = None;
            if let Some((target, top)) = self.restore.take()
                && let Some(index) = keys.iter().position(|key| key == &target)
            {
                scroll.set_offset(point(px(0.), (top - grid.row_top(index)).min(px(0.))));
                if self.focus_target {
                    focus = Some(target);
                }
            }
        }
        if active.is_none() && !self.pointer_down {
            self.focus_target = false;
        }
        self.visible = self.slots.clone().unwrap_or(keys);
        (self.visible.clone(), focus)
    }
}

#[cfg(test)]
mod tests {
    use super::{LinkLayout, MainLayout, RuleGrid};
    use gpui_kit::{ScrollHandle, point, px, size};

    fn grid(width: f32, maximized: bool) -> RuleGrid {
        let viewport = size(px(width), px(1104.));
        RuleGrid::new(MainLayout::new(viewport, maximized), viewport.height)
    }

    #[test]
    fn virtual_rows_and_icon_preloads_share_the_grid() {
        for (width, columns) in [(1280., 2), (2048., 3), (2560., 4), (3440., 4)] {
            let layout = grid(width, true);
            assert_eq!(layout.columns, columns);
            let top = layout.row_top(columns * 5 + columns - 1);
            assert_eq!(top, layout.row_height() * 5.);
            let (start, count) = layout.preload(-top);
            assert_eq!(start, 4 * columns);
            assert!(count >= columns * 10);
        }
        let windowed = grid(2048., false);
        assert_eq!((windowed.columns, windowed.row_height()), (2, px(104.)));
        let intermediate = grid(1440., true);
        assert_eq!(
            (intermediate.columns, intermediate.row_height()),
            (2, px(117.))
        );
    }

    #[test]
    fn category_limit_follows_the_card_in_maximized_grids_only() {
        assert_eq!(grid(1920., false).category_width, None);
        assert_eq!(grid(1280., true).category_width, Some(px(208.)));
        assert_eq!(grid(1920., true).category_width, Some(px(204.)));
        assert_eq!(grid(2560., true).category_width, Some(px(216.)));
    }

    #[test]
    fn reflow_and_unlink_keep_the_anchor_in_the_same_visible_row() {
        let scroll = ScrollHandle::new();
        let windowed = grid(1080., false);
        let wide = grid(2048., true);
        scroll.set_offset(point(px(0.), -windowed.row_height() * 6.5));
        windowed.reflow(wide, &scroll);
        assert_eq!(scroll.offset().y, -wide.row_height() * 4.5);
        let keys: Vec<_> = (0..30).map(|i| i.to_string()).collect();
        let mut links = LinkLayout::default();
        links.arrange(keys.clone(), None, String::from("apps"), &scroll, wide);
        links.regroup("15", String::from("24"), &scroll, wide);
        let (_, focus) = links.arrange(keys, None, String::from("apps"), &scroll, wide);
        assert_eq!(focus.as_deref(), Some("24"));
        assert_eq!(scroll.offset().y, -wide.row_height() * 7.5);
    }
}

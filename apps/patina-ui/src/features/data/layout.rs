use crate::windows::main::MainLayout;
use gpui_kit::{prelude::*, *};
use quietpro::{CARD_GAP, CARD_TITLE_GAP, CONTENT_INSET, Palette, content_card};

#[derive(Clone, Copy)]
pub(super) struct DataLayout {
    pub maximized: bool,
    pub scale: f32,
    detail_width: f32,
}

impl DataLayout {
    pub fn new(main: MainLayout) -> Self {
        let scale = main.scale;
        // The page and the shared panel each have two insets. The columns share one gap.
        let inset = CONTENT_INSET * scale + 1.;
        let columns = f32::from(main.page_width) - 4. * inset - CARD_GAP * scale;
        Self {
            maximized: main.maximized,
            scale,
            detail_width: columns.max(0.) * 0.75,
        }
    }

    pub fn scaled(self, value: f32) -> Pixels {
        px(value * self.scale)
    }

    pub fn detail_chart_width(self) -> f32 {
        self.detail_width
    }

    pub fn joined_panel(self, c: Palette) -> Div {
        quietpro::scaled_content_card(c.border, c.panel, self.scale).min_h(self.scaled(520.))
    }

    pub fn trend(self, chart: quietpro::TrendChart) -> AnyElement {
        if self.maximized {
            chart.fit(self.scale).into_any_element()
        } else {
            chart.into_any_element()
        }
    }

    pub fn charts(self, trend: Div, heat: Stateful<Div>, c: Palette) -> Div {
        if !self.maximized {
            return trend.child(
                heat.flex_none()
                    .pt(px(CARD_TITLE_GAP))
                    .border_t_1()
                    .border_color(c.border),
            );
        }
        let slot = |weight| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .flex_grow(weight)
                .min_w_0()
                .min_h_0()
        };
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .gap(self.scaled(CARD_TITLE_GAP))
            .child(slot(3.).child(trend.flex_1().min_h_0()))
            .child(div().flex_none().h(px(1.)).bg(c.border))
            .child(slot(2.).child(heat.flex_1().min_h_0()))
    }

    pub fn columns(self, main: Div, sidebar: Div, c: Palette) -> Stateful<Div> {
        let panel = if self.maximized {
            self.joined_panel(c)
                .child(main.flex_none().w(px(self.detail_width)))
                .child(sidebar.flex_1().min_w_0())
        } else {
            content_card(c.border, c.panel)
                .min_h(px(480.))
                .child(main.flex_1().flex_grow(4.).min_w_0())
                .child(sidebar.flex_1())
        };
        panel
            .id("data-destination")
            .accessibility_id("data-destination")
            .flex_1()
            .flex_row()
            .gap(self.scaled(CARD_GAP))
    }
}

#[cfg(test)]
mod tests {
    use super::{CARD_GAP, CONTENT_INSET, DataLayout, MainLayout};
    use gpui_kit::{px, size};

    #[test]
    fn detail_shares_remaining_width_after_insets_and_one_gap() {
        for (w, h) in [
            (1024., 768.),
            (1280., 720.),
            (1536., 864.),
            (2048., 1104.),
            (3440., 1440.),
        ] {
            let viewport = size(px(w), px(h));
            let main = MainLayout::new(viewport, true);
            let width = f32::from(main.page_width);
            let layout = DataLayout::new(main);
            let available =
                width - 4. * (CONTENT_INSET * layout.scale + 1.) - CARD_GAP * layout.scale;
            assert!((layout.detail_width - 3. * (available - layout.detail_width)).abs() < 0.001);
            let windowed = DataLayout::new(MainLayout::new(viewport, false));
            assert!(!windowed.maximized);
            assert_eq!(windowed.scale, 1.);
        }
    }
}

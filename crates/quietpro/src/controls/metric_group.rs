use crate::Palette;
use gpui_kit::{base::TestSupportExt, prelude::*, *};

const FONT_SIZE: f32 = 14.;

/// Read-only summary values; labels and formatted values belong to the consumer.
#[derive(IntoElement)]
pub struct MetricGroup {
    pub id: ElementId,
    pub items: [(String, String); 4],
    pub colors: Palette,
}

impl RenderOnce for MetricGroup {
    fn render(self, win: &mut Window, _: &mut App) -> impl IntoElement {
        self.with_layout(1., None, win)
    }
}

impl MetricGroup {
    /// Keep all four labels above their values unless every pair fits on a single line.
    pub fn with_layout(
        self,
        scale: f32,
        inline_width: Option<Pixels>,
        win: &Window,
    ) -> Stateful<Div> {
        let c = self.colors;
        let scaled = |v: f32| px(v * scale);
        let padding = scaled(16.);
        let gap = scaled(8.);
        let inline = inline_width.is_some_and(|width| {
            let measure = |text: &str| {
                let mut run = win.text_style().to_run(text.len());
                run.font.weight = FontWeight::MEDIUM;
                win.text_system()
                    .shape_line(text.to_owned().into(), scaled(FONT_SIZE), &[run], None)
                    .width
                    .ceil()
            };
            let available = width * (1. / self.items.len() as f32) - padding * 2. - gap;
            self.items
                .iter()
                .all(|(label, value)| measure(label) + measure(value) <= available)
        });
        let divider = scaled(if inline { 20. } else { 40. });
        div()
            .id(self.id)
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .flex_none()
            .pb(scaled(12.))
            .border_b_1()
            .border_color(c.border)
            .text_color(c.text)
            .text_size(scaled(FONT_SIZE))
            .line_height(scaled(20.))
            .font_weight(FontWeight::MEDIUM)
            .children(
                self.items
                    .into_iter()
                    .enumerate()
                    .map(|(column, (label, value))| {
                        div()
                            .id(("metric", column))
                            .role(Role::Group)
                            .aria_label(format!("{label} ･ {value}"))
                            .test_support()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .when(column > 0, |s| s.pl(padding))
                            .when(column < 3, |s| s.pr(padding))
                            .when(inline, |s| {
                                s.flex().items_center().justify_center().gap(gap)
                            })
                            .when(column > 0, |s| {
                                s.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top(relative(0.5))
                                        .mt(-divider * 0.5)
                                        .w(px(1.))
                                        .h(divider)
                                        .bg(c.border),
                                )
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(c.secondary)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .when(inline, |s| s.flex_none())
                                    .when(!inline, |s| s.mt(scaled(4.)))
                                    .child(value),
                            )
                    }),
            )
    }
}

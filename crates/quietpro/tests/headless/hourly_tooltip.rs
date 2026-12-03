use gpui_kit::{
    App, AppContext, Context, IntoElement, MouseMoveEvent, Pixels, PlatformInput, Point, Render,
    ScrollDelta, ScrollEvent, ScrollHandle, TestAppContext, Window, WindowOptions, div, point,
    prelude::*, px, test::TestWindowExt,
};
use quietpro::{HourlyBar, HourlyChart, HourlySegment, Palette};

struct ChartPage(ScrollHandle);

impl Render for ChartPage {
    fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::from(win.appearance());
        let bars = std::array::from_fn(|hour| {
            let count = match hour {
                0 => 1,
                1 => 16,
                _ => 0,
            };
            HourlyBar {
                label: format!("{hour}:00"),
                fraction: if count > 0 { 1. } else { 0. },
                segments: (0..count)
                    .map(|item| HourlySegment {
                        label: format!("Item {item}"),
                        value: "1m".into(),
                        fraction: 1. / count as f32,
                        color: colors.accent,
                        dotted: false,
                    })
                    .collect(),
            }
        });
        div()
            .id("chart-page")
            .w(px(600.))
            .h(px(400.))
            .overflow_y_scroll()
            .track_scroll(&self.0)
            .child(div().h(px(80.)))
            .child(div().h(px(240.)).flex().child(HourlyChart {
                bars,
                colors,
                total_color: colors.accent,
                min_plot_height: px(120.),
                tooltip_id: "chart-tip",
            }))
            .child(div().h(px(400.)))
    }
}

fn scroll_at(win: &mut Window, cx: &mut App, position: Point<Pixels>, dy: f32) {
    win.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
            ..Default::default()
        }),
        cx,
    );
    win.render_frame(cx);
}

#[gpui_kit::test]
fn wheel_stays_inside_short_and_long_hourly_tooltips(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (handle, page) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| ChartPage(ScrollHandle::new()))
        })
        .unwrap()
    });
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let background = page.read(cx).0.clone();
        background.set_offset(point(px(0.), px(-40.)));
        win.render_frame(cx);
        assert!(background.max_offset().y > px(40.));

        for hour in [0_usize, 1] {
            win.hover(("hour", hour), cx);
            win.render_frame(cx);
            let tip = win.find("chart-tip").bounds();
            let middle = tip.center();
            let wheel = |win: &mut Window, cx: &mut App, position, delta| {
                scroll_at(win, cx, position, delta);
                assert_eq!(background.offset().y, px(-40.), "hour {hour}, {position:?}");
                assert_eq!(win.find("chart-tip").bounds(), tip);
            };
            for position in [
                point(tip.left() + px(1.), middle.y),
                point(tip.right() - px(1.), middle.y),
                point(middle.x, tip.top() + px(1.)),
                point(middle.x, tip.bottom() - px(1.)),
            ] {
                for delta in [-48., 48.] {
                    wheel(win, cx, position, delta);
                }
            }
            let first = ("hour-tooltip-row", 0_usize);
            let start = win.find(first).bounds();
            wheel(win, cx, middle, -2_000.);
            if hour == 0 {
                assert_eq!(win.find(first).bounds(), start);
            } else {
                let last = ("hour-tooltip-row", 15_usize);
                let end = win.find(last).bounds();
                assert!(end.bottom() <= tip.bottom() && end.top() > middle.y);
                wheel(win, cx, middle, -48.);
                assert_eq!(win.find(last).bounds(), end);
                wheel(win, cx, middle, 16.);
                assert!(win.find(last).bounds().top() > end.top());
            }
            for delta in [2_000., 48.] {
                wheel(win, cx, middle, delta);
                assert_eq!(win.find(first).bounds(), start);
            }
        }
    })
    .unwrap();
}

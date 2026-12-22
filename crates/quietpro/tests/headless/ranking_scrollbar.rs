use gpui_kit::{
    AnyWindowHandle, AppContext, Context, Entity, IntoElement, MouseButton, Render, ScrollDelta,
    ScrollHandle, TestAppContext, Window, WindowOptions, div, point,
    prelude::*,
    px, size,
    test::{TestEventExt, TestSupportExt, TestWindowExt},
};
use quietpro::{Palette, VerticalScrollbar};
use std::time::Duration;

struct ScrollList(ScrollHandle, gpui_kit::FocusHandle);

impl Render for ScrollList {
    fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .w(px(240.))
            .h(px(240.))
            .child(
                div()
                    .id("list")
                    .test_support()
                    .track_focus(&self.1)
                    .flex_1()
                    .h_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.0)
                    .child(div().h(px(960.))),
            )
            .child(VerticalScrollbar {
                id: "ranking-scrollbar",
                scroll: self.0.clone(),
                scale: 1.,
                step: px(76.),
                label: "Ranking".into(),
                up_label: "Previous app".into(),
                down_label: "Next app".into(),
                colors: Palette::from(win.appearance()),
                auto_hide: Some(true),
            })
    }
}

fn open_list(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<ScrollList>) {
    cx.update(gpui_kit::init);
    let opened = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| ScrollList(ScrollHandle::new(), cx.focus_handle().tab_stop(true)))
        })
        .unwrap()
    });
    cx.run_until_parked();
    opened
}

#[gpui_kit::test]
fn keyboard_focus_reveals_scrollbar_and_moves_the_list(cx: &mut TestAppContext) {
    let (handle, list) = open_list(cx);
    cx.update_window(handle, |_, win, cx| {
        win.focus(&list.read(cx).1.clone(), cx);
        win.press("tab", cx);
        win.render_frame(cx);
        assert_eq!(win.find("ranking-scrollbar").focused(), Some(true));
        win.find("scrollbar-thumb");
        for (key, offset) in [
            ("down", -76.),
            ("pagedown", -316.),
            ("pageup", -76.),
            ("end", -720.),
            ("home", 0.),
        ] {
            win.press(key, cx);
            assert_eq!(list.read(cx).0.offset().y, px(offset), "{key}");
        }
    })
    .unwrap();
}

fn thumb_alpha_after(cx: &mut TestAppContext, handle: AnyWindowHandle, millis: u64) -> Option<f32> {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        win.render_frame(cx);
        let thumb = win.try_find("scrollbar-thumb");
        for arrow in ["scrollbar-up", "scrollbar-down"] {
            assert_eq!(win.try_find(arrow).is_some(), thumb.is_some());
        }
        let bounds = thumb?.bounds().scale(win.scale_factor());
        let alpha = win
            .painted_quads()
            .into_iter()
            .find(|quad| {
                quad.bounds.size.width == bounds.size.width
                    && bounds.contains(&quad.bounds.center())
            })
            .map_or(0., |fill| fill.background.as_solid().unwrap().a);
        Some(alpha)
    })
    .unwrap()
}

#[gpui_kit::test]
fn wheel_fades_in_once_and_reverses_a_fade_out_without_jumping(cx: &mut TestAppContext) {
    let (handle, _) = open_list(cx);
    let wheel = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, win, cx| {
            win.scroll("list", ScrollDelta::Pixels(point(px(0.), px(-32.))), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    assert_eq!(thumb_alpha_after(cx, handle, 0), None);
    wheel(cx);
    assert_eq!(thumb_alpha_after(cx, handle, 0), Some(0.));
    let emerging = thumb_alpha_after(cx, handle, 75).unwrap();
    wheel(cx);
    assert_eq!(thumb_alpha_after(cx, handle, 0), Some(emerging));
    let brighter = thumb_alpha_after(cx, handle, 150).unwrap();
    let full = thumb_alpha_after(cx, handle, 75).unwrap();
    assert!(0. < emerging && emerging < brighter && brighter < full);
    assert_eq!(thumb_alpha_after(cx, handle, 475), Some(full));
    let early = thumb_alpha_after(cx, handle, 75).unwrap();
    let late = thumb_alpha_after(cx, handle, 150).unwrap();
    assert!(
        full > early && early > late && late > 0.,
        "{full} → {early} → {late}"
    );
    wheel(cx);
    assert_eq!(thumb_alpha_after(cx, handle, 0), Some(late));
    let rising = thumb_alpha_after(cx, handle, 75).unwrap();
    assert!(late < rising && rising < full);
    assert_eq!(thumb_alpha_after(cx, handle, 225), Some(full));
    assert_eq!(thumb_alpha_after(cx, handle, 400), Some(full));
    assert_eq!(thumb_alpha_after(cx, handle, 300), None);
}

#[gpui_kit::test]
fn hovering_restores_the_thumb_and_leaving_starts_a_new_fade(cx: &mut TestAppContext) {
    let (handle, _) = open_list(cx);
    let hover = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, win, cx| win.hover(id, cx))
            .unwrap();
        cx.run_until_parked();
    };
    hover(cx, "ranking-scrollbar");
    assert_eq!(thumb_alpha_after(cx, handle, 0), Some(0.));
    let emerging = thumb_alpha_after(cx, handle, 150).unwrap();
    let full = thumb_alpha_after(cx, handle, 150).unwrap();
    assert!(0. < emerging && emerging < full);
    assert_eq!(thumb_alpha_after(cx, handle, 1_600), Some(full));
    hover(cx, "list");
    assert_eq!(thumb_alpha_after(cx, handle, 700), Some(full));
    let fading = thumb_alpha_after(cx, handle, 150).unwrap();
    assert!(fading > 0. && fading < full);
    hover(cx, "ranking-scrollbar");
    assert_eq!(thumb_alpha_after(cx, handle, 0), Some(fading));
    let rising = thumb_alpha_after(cx, handle, 75).unwrap();
    assert!(fading < rising && rising < full);
    assert_eq!(thumb_alpha_after(cx, handle, 225), Some(full));
    assert_eq!(thumb_alpha_after(cx, handle, 1_600), Some(full));
    hover(cx, "list");
    assert_eq!(thumb_alpha_after(cx, handle, 700), Some(full));
    assert_eq!(thumb_alpha_after(cx, handle, 300), None);
}

#[gpui_kit::test]
fn reduced_motion_hides_the_thumb_as_soon_as_the_hold_ends(cx: &mut TestAppContext) {
    let (handle, _) = open_list(cx);
    cx.update(|app| app.set_reduce_motion(true));
    cx.update_window(handle, |_, win, cx| {
        win.scroll("list", ScrollDelta::Pixels(point(px(0.), px(-32.))), cx);
    })
    .unwrap();
    let full = cx
        .update_window(handle, |_, win, _| {
            Palette::from(win.appearance()).scrollbar_thumb.a
        })
        .unwrap();
    assert_eq!(thumb_alpha_after(cx, handle, 0), Some(full));
    assert_eq!(thumb_alpha_after(cx, handle, 699), Some(full));
    assert_eq!(thumb_alpha_after(cx, handle, 1), None);
}

#[gpui_kit::test]
fn wheel_keeps_thumb_between_arrows_at_both_ends(cx: &mut TestAppContext) {
    let (handle, list) = open_list(cx);
    cx.update_window(handle, |_, win, cx| {
        win.scroll("list", ScrollDelta::Pixels(point(px(0.), px(-32.))), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        for (delta, expected_offset) in [
            (120., 0.),
            (120., 0.),
            (-32., -32.),
            (-840., -720.),
            (-120., -720.),
            (32., -688.),
        ] {
            win.scroll("list", ScrollDelta::Pixels(point(px(0.), px(delta))), cx);
            assert_eq!(list.read(cx).0.offset().y, px(expected_offset));
            let thumb = win.find("scrollbar-thumb").bounds();
            let viewport = win.find("list").bounds();
            let up = win.find("scrollbar-up").bounds();
            let down = win.find("scrollbar-down").bounds();
            assert_eq!(up.size, size(px(16.), px(16.)));
            assert_eq!(down.size, up.size);
            assert_eq!(up.top(), viewport.top());
            assert_eq!(down.bottom(), viewport.bottom());
            let top = viewport.top() + px(6.);
            let bottom = viewport.bottom() - px(6.);
            assert!(
                thumb.top() >= top && thumb.bottom() <= bottom,
                "{delta}: {thumb:?} outside {top:?}..{bottom:?}"
            );
            if expected_offset == 0. {
                assert_eq!(thumb.top(), top);
            } else if expected_offset == -720. {
                assert_eq!(thumb.bottom(), bottom);
            } else {
                assert!(thumb.top() > top && thumb.bottom() < bottom);
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn arrows_step_one_row_and_clicking_the_empty_lane_moves_one_page(cx: &mut TestAppContext) {
    let (handle, list) = open_list(cx);
    cx.update_window(handle, |_, win, cx| win.hover("ranking-scrollbar", cx))
        .unwrap();
    assert_eq!(thumb_alpha_after(cx, handle, 0), Some(0.));
    for (arrow, offset) in [("scrollbar-down", -76.), ("scrollbar-up", 0.)] {
        cx.run_until_parked();
        cx.update_window(handle, |_, win, cx| {
            win.click_at(arrow, point(px(2.), px(8.)), cx);
            assert_eq!(list.read(cx).0.offset().y, px(offset));
        })
        .unwrap();
    }
    cx.run_until_parked();
    cx.update_window(handle, |_, win, cx| {
        for (y, expected_offset) in [(180., -240.), (30., 0.)] {
            let gutter = win.find("ranking-scrollbar").bounds();
            let position = point(gutter.center().x, gutter.top() + px(y));
            win.pointer_move(position, None, cx);
            win.pointer_down(position, MouseButton::Left, cx);
            win.pointer_up(position, MouseButton::Left, cx);
            assert_eq!(list.read(cx).0.offset().y, px(expected_offset));
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn thumb_drags_from_both_arrow_hit_areas_even_when_released_outside_the_gutter(
    cx: &mut TestAppContext,
) {
    let (handle, list) = open_list(cx);
    cx.update_window(handle, |_, win, cx| {
        win.hover("ranking-scrollbar", cx);
        win.render_frame(cx);
        let viewport = win.find("list").bounds();
        for (button, wheel_delta, end, expected_offset) in [
            ("scrollbar-up", 0., viewport.bottom(), -720.),
            ("scrollbar-down", 8., viewport.top(), 0.),
            ("scrollbar-up", -8., viewport.bottom(), -720.),
            ("scrollbar-down", 0., viewport.top(), 0.),
        ] {
            if wheel_delta != 0. {
                win.scroll(
                    "list",
                    ScrollDelta::Pixels(point(px(0.), px(wheel_delta))),
                    cx,
                );
            }
            let arrow = win.find(button).bounds();
            let thumb = win.find("scrollbar-thumb").bounds();
            assert_eq!(thumb.size.width, px(4.));
            let y = if button == "scrollbar-up" {
                arrow.bottom() - px(4.)
            } else {
                arrow.top() + px(4.)
            };
            let start = point(arrow.center().x, y);
            assert!(
                thumb.contains(&start),
                "visible thumb must overlap {button}"
            );
            win.drag(start, point(viewport.center().x, end), cx);
            assert_eq!(list.read(cx).0.offset().y, px(expected_offset));
        }
    })
    .unwrap();
}

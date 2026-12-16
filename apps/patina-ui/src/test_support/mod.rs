pub(crate) mod fixtures;

use gpui_kit::{
    AnyWindowHandle, AppContext, ElementId, SharedString, TestAppContext, test::TestWindowExt,
};
use std::{sync::mpsc, time::Duration};

pub(crate) fn click_and_settle(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    id: impl Into<ElementId>,
) {
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

// The first click has already been dispatched to allow reads between clicks.
pub(crate) fn second_click(
    win: &mut gpui_kit::Window,
    position: gpui_kit::Point<gpui_kit::Pixels>,
    cx: &mut gpui_kit::App,
) {
    use gpui_kit::{InputEvent, MouseButton, MouseDownEvent, MouseUpEvent};
    for event in [
        MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 2,
            ..Default::default()
        }
        .to_platform_input(),
        MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 2,
            ..Default::default()
        }
        .to_platform_input(),
    ] {
        win.dispatch_event(event, cx);
        win.render_frame(cx);
    }
}

pub(crate) fn assert_hour_axis_fits(win: &gpui_kit::Window) {
    use gpui_kit::px;
    let labels = [0usize, 1, 2, 3].map(|i| win.find(("hour-label", i)).bounds());
    for (index, label) in labels.iter().enumerate() {
        let first = win.find(("hour", index * 6)).bounds();
        let last = win.find(("hour", index * 6 + 5)).bounds();
        assert!(label.size.height >= px(12.) && label.size.width >= px(30.));
        assert!(label.top() >= first.bottom() && label.top() == labels[0].top());
        assert!(label.left() <= first.center().x && label.right() >= last.center().x);
    }
    assert!(
        labels
            .windows(2)
            .all(|pair| pair[0].right() <= pair[1].left() + px(1.))
    );
}

pub(crate) fn assert_popover_scroll_limits(
    win: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
    panel: &'static str,
    body: &'static str,
    top_button: &'static str,
    bottom_button: &'static str,
) {
    use gpui_kit::{ScrollDelta, point, px};
    let frame = win.find(panel).bounds();
    let viewport = win.find(body).bounds();
    let first = win.within(panel).find(top_button).bounds();
    assert!(frame.top() < viewport.top() && viewport.bottom() < frame.bottom());
    assert!(first.top() >= viewport.top() && first.bottom() <= viewport.bottom());
    for delta in [500., 500., -16.] {
        win.scroll(body, ScrollDelta::Pixels(point(px(0.), px(delta))), cx);
        let shift = if delta < 0. { px(-16.) } else { px(0.) };
        assert_eq!(
            win.within(panel).find(top_button).bounds().top(),
            first.top() + shift
        );
    }
    for _ in 0..2 {
        win.scroll(body, ScrollDelta::Pixels(point(px(0.), px(-2000.))), cx);
        assert_eq!(win.find(panel).bounds(), frame);
        assert_eq!(win.find(body).bounds(), viewport);
        let last = win.within(panel).find(bottom_button).bounds();
        assert!(last.top() >= viewport.top() && last.bottom() <= viewport.bottom());
        assert!(last.size.height >= px(24.));
    }
    win.within(panel).click(bottom_button, cx);
}

pub(crate) fn observe_tooltips(cx: &mut TestAppContext) -> mpsc::Receiver<SharedString> {
    let (sender, receiver) = mpsc::channel();
    cx.update(|cx| {
        cx.observe_new::<quietpro::TextTooltip>(move |tooltip, _, _| {
            let _ = sender.send(tooltip.0.clone());
        })
        .detach();
    });
    receiver
}

pub(crate) fn assert_tooltip(
    cx: &mut TestAppContext,
    tips: &mpsc::Receiver<SharedString>,
    expected: Option<&str>,
) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(tips.try_iter().last().as_deref(), expected);
}

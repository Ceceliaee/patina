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

use super::{icons, rules};
use crate::{
    client::Client,
    windows::main::{MainWindow, Section},
};
use futures::FutureExt;
use gpui_kit::{AnyWindowHandle, AsyncApp, Bounds, Pixels, Window, test::TestWindowExt};
use patina_desktop_protocol::{FromWindow, WindowRequest};
use std::{collections::hash_map::DefaultHasher, hash::Hasher, time::Duration};

fn surface(win: &Window, id: &'static str) -> (Bounds<Pixels>, u64) {
    let bounds = win.find(id).bounds();
    let scale = win.scale_factor();
    let frame = win.render_to_image().unwrap();
    let edge = |value: Pixels| (f32::from(value) * scale).round() as u32;
    let (left, top, right, bottom) = (
        edge(bounds.left()),
        edge(bounds.top()),
        edge(bounds.right()),
        edge(bounds.bottom()),
    );
    assert!(right > left + 8 && bottom > top + 8);
    assert!(right <= frame.width() && bottom <= frame.height());
    let mut pixels = DefaultHasher::new();
    let mut colors = std::collections::HashSet::new();
    for y in top..bottom {
        for x in left..right {
            if x - left < 4 || right - x <= 4 || y - top < 4 || bottom - y <= 4 {
                let rgba = frame.get_pixel(x, y).0;
                pixels.write(&rgba);
                colors.insert(rgba);
            }
        }
    }
    assert!(colors.len() > 1, "{id} needs a visible edge");
    (bounds, pixels.finish())
}

async fn stable(window: AnyWindowHandle, id: &'static str, cx: &mut AsyncApp) {
    let first = window.update(cx, |_, win, _| surface(win, id)).unwrap();
    for delay in [16, 64, 80] {
        cx.background_executor()
            .timer(Duration::from_millis(delay))
            .await;
        let later = window
            .update(cx, |_, win, cx| {
                win.render_frame(cx);
                surface(win, id)
            })
            .unwrap();
        assert_eq!(later, first, "{id} changed after its first frame");
    }
    eprintln!("{id}: {:?}, pixel edge {:016x}", first.0, first.1);
}

#[test]
#[ignore = "isolated Win32 desktop with the native renderer"]
fn opening_a_color_editor_confirmation_and_save_toast_keeps_the_first_painted_position() {
    if !patina_test_support::run_case().unwrap() {
        return;
    }
    crate::windows::placement::enable_monitor_dpi().unwrap();
    let (done, result) = std::sync::mpsc::channel();
    gpui_kit::application()
        .with_assets(quietpro::QuietProAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let (client, requests) = Client::test_connection();
            client
                .navigation
                .set(patina_desktop_protocol::MainNavigation {
                    section: Section::Classification,
                    ..client.navigation.get()
                });
            let (window, _) = MainWindow::open(cx, client.clone()).unwrap();
            cx.spawn(async move |cx| {
                let check = std::panic::AssertUnwindSafe(async {
                    let ready = std::time::Instant::now();
                    loop {
                        assert!(
                            ready.elapsed() < Duration::from_secs(12),
                            "catalog did not open"
                        );
                        for msg in requests.try_iter() {
                            if let FromWindow::Request(id, query) = msg {
                                match *query {
                                    WindowRequest::Rules => client.test_answer(id, rules(false)),
                                    WindowRequest::Icons(_) => client.test_answer(id, icons()),
                                    _ => {}
                                }
                            }
                        }
                        if window
                            .update(cx, |_, win, cx| {
                                win.render_frame(cx);
                                win.try_find("app:Editor.EXE").is_some()
                            })
                            .unwrap()
                        {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(15))
                            .await;
                    }
                    window
                        .update(cx, |_, win, cx| {
                            win.within("app:Editor.EXE").click("color", cx)
                        })
                        .unwrap();
                    stable(window, "color-editor", cx).await;
                    window
                        .update(cx, |_, win, cx| {
                            win.press("escape", cx);
                            win.click("title-policy", cx);
                            win.click("data.title", cx);
                        })
                        .unwrap();
                    stable(window, "unsaved-confirmation", cx).await;
                    window
                        .update(cx, |_, win, cx| {
                            win.click("keep-editing", cx);
                            win.click("save", cx);
                        })
                        .unwrap();
                    let id =
                        super::request(&requests, |r| matches!(r, WindowRequest::SaveRules(..)));
                    client.test_answer(id, patina_desktop_protocol::Reply::Done);
                    let ready = std::time::Instant::now();
                    loop {
                        assert!(
                            ready.elapsed() < Duration::from_secs(2),
                            "saved feedback did not appear"
                        );
                        if window
                            .update(cx, |_, win, cx| {
                                win.render_frame(cx);
                                win.try_find("save-toast")
                                    .and_then(|s| s.label().map(str::to_owned))
                            })
                            .unwrap()
                            == Some(patina_i18n::text(client.locale.get(), "common.saved"))
                        {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(1))
                            .await;
                    }
                    stable(window, "save-toast", cx).await;
                })
                .catch_unwind()
                .await;
                done.send(check).unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    if let Err(failure) = result.recv().unwrap() {
        std::panic::resume_unwind(failure);
    }
}

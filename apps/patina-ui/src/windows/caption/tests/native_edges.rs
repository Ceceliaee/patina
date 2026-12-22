use crate::{
    client::Client,
    windows::{main::MainWindow, placement},
};
use futures::FutureExt;
use gpui_kit::{App, Image, ImageFormat, Window, test::TestWindowExt};
use std::time::Duration;
use windows::Win32::{
    Foundation::RECT,
    Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWINDOWATTRIBUTE, DwmGetWindowAttribute, DwmIsCompositionEnabled,
    },
    UI::WindowsAndMessaging::{GetWindowRect, IsZoomed},
};

fn caption_palette(window: &Window, cx: &App) {
    let icon = Image::from_bytes(
        ImageFormat::Ico,
        include_bytes!("../../../../../patina/assets/icons/icon.ico").to_vec(),
    )
    .to_image_data(cx.svg_renderer())
    .unwrap();
    let source = icon.size(0).width.0 as usize;
    let bgra = icon.as_bytes(0).unwrap();
    let scale = window.scale_factor() * crate::windows::main::MainLayout::for_window(window).scale;
    let side = (18. * scale).round() as usize;
    let left = (12. * scale).round() as u32;
    let top = ((super::super::MAIN_TITLEBAR_HEIGHT * scale - side as f32) / 2.).round() as u32;
    let frame = window.render_to_image().unwrap();
    let bg = frame.get_pixel(left - 3, top).0;
    let mut reference = vec![[0_u32; 3]; side * side];
    for y in 0..source {
        for x in 0..source {
            let pixel = &bgra[(y * source + x) * 4..][..4];
            let sum = &mut reference[(y * side / source) * side + x * side / source];
            for c in 0..3 {
                sum[c] += (u32::from(pixel[2 - c]) * u32::from(pixel[3])
                    + u32::from(bg[c]) * u32::from(255 - pixel[3]))
                    / 255;
            }
        }
    }
    let (mut error, mut rotated, mut blank) = (0_u32, 0_u32, 0_u32);
    for y in 0..side {
        for x in 0..side {
            let samples = ((x + 1) * source).div_ceil(side) - (x * source).div_ceil(side);
            let samples =
                samples * (((y + 1) * source).div_ceil(side) - (y * source).div_ceil(side));
            let paint = frame.get_pixel(left + x as u32, top + y as u32).0;
            let inverted = frame
                .get_pixel(left + (side - 1 - x) as u32, top + (side - 1 - y) as u32)
                .0;
            for c in 0..3 {
                let expected = reference[y * side + x][c] / samples as u32;
                error += expected.abs_diff(paint[c].into());
                rotated += expected.abs_diff(inverted[c].into());
                blank += expected.abs_diff(bg[c].into());
            }
        }
    }
    let n = (side * side * 3) as f32;
    eprintln!(
        "caption physical {left},{top} {side}x{side}, ICO {source}, mean RGB error {:.2}, rotated {:.2}, blank {:.2}",
        error as f32 / n,
        rotated as f32 / n,
        blank as f32 / n
    );
    assert!(error * 2 < rotated && error * 2 < blank);
    let size = frame.dimensions();
    let corners = [
        (0, 0),
        (size.0 - 1, 0),
        (0, size.1 - 1),
        (size.0 - 1, size.1 - 1),
    ];
    eprintln!(
        "client scene {}x{} corner RGBA {:?}",
        size.0,
        size.1,
        corners.map(|(x, y)| frame.get_pixel(x, y).0)
    );
    for (x, y) in corners {
        let mut colors = std::collections::BTreeSet::new();
        for dy in 0..8 {
            for dx in 0..8 {
                let pixel = frame.get_pixel(x.abs_diff(dx), y.abs_diff(dy)).0;
                assert_eq!(pixel[3], 255);
                colors.insert(pixel);
            }
        }
        eprintln!("client corner {x},{y} 8x8 has {} RGBA values", colors.len());
    }
}

fn inspect(window: &Window, zoomed: bool) -> RECT {
    let hwnd = placement::hwnd(window).unwrap();
    unsafe {
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).unwrap();
        assert_eq!(IsZoomed(hwnd).as_bool(), zoomed);
        let flag = |attr: DWMWINDOWATTRIBUTE| -> windows::core::Result<u32> {
            let mut value = 0u32;
            DwmGetWindowAttribute(
                hwnd,
                attr,
                (&raw mut value).cast(),
                size_of_val(&value) as u32,
            )?;
            Ok(value)
        };
        let mut bounds = RECT::default();
        let frame = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut bounds).cast(),
            size_of_val(&bounds) as u32,
        )
        .map(|()| bounds);
        eprintln!(
            "zoomed {zoomed}, Win32 {rect:?}, composition {:?}, DWM frame {frame:?}, corner {:?}, cloak {:?}",
            DwmIsCompositionEnabled().map(|x| x.as_bool()),
            flag(DWMWA_WINDOW_CORNER_PREFERENCE),
            flag(DWMWA_CLOAKED)
        );
        rect
    }
}

#[test]
#[ignore = "isolated Win32 desktop with the native renderer"]
fn native_main_caption_matches_packaged_icon_across_zoom_and_restore() {
    if !patina_test_support::run_case().unwrap() {
        return;
    }
    placement::enable_monitor_dpi().unwrap();
    let (done, result) = std::sync::mpsc::channel();
    gpui_kit::application()
        .with_assets(quietpro::QuietProAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let (client, _requests) = Client::test_connection();
            client.theme.set(patina_activity_model::Theme::Light);
            let (main, _) = MainWindow::open(cx, client).unwrap();
            cx.spawn(async move |cx| {
                let check = std::panic::AssertUnwindSafe(async {
                    let mut states = Vec::new();
                    for (index, zoomed) in [false, true, false].into_iter().enumerate() {
                        if index != 0 {
                            main.update(cx, |_, win, cx| win.click("zoom", cx)).unwrap();
                        }
                        let start = std::time::Instant::now();
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(16))
                                .await;
                            if main
                                .update(cx, |_, win, _| win.is_maximized() == zoomed)
                                .unwrap()
                            {
                                break;
                            }
                            assert!(
                                start.elapsed() < Duration::from_secs(3),
                                "window zoom did not change"
                            );
                        }
                        let bounds = main
                            .update(cx, |_, win, cx| {
                                win.render_frame(cx);
                                let bounds = inspect(win, zoomed);
                                caption_palette(win, cx);
                                bounds
                            })
                            .unwrap();
                        states.push(bounds);
                    }
                    assert_ne!(states[0], states[1]);
                    assert_eq!(states[0], states[2]);
                })
                .catch_unwind()
                .await;
                done.send(check).unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    if let Err(err) = result.recv().unwrap() {
        std::panic::resume_unwind(err);
    }
}

use super::logo;
use gpui_kit::{
    Context, IntoElement, Render, Window, div, prelude::*, px, rgb, test::TestWindowExt,
};

struct Sample(u32);

impl Render for Sample {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(self.0))
            .child(logo(px(48.), window, cx))
    }
}

#[test]
#[ignore = "isolated Win32 desktop with the native renderer"]
fn window_logo_keeps_the_brand_palette() -> Result<(), Box<dyn std::error::Error>> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    crate::windows::placement::enable_monitor_dpi()?;
    gpui_kit::application()
        .with_assets(quietpro::QuietProAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            for surface in [0xf4f4f4, 0x212121] {
                let (handle, _) = gpui_kit::open_window(Default::default(), cx, |_, cx| {
                    cx.new(|_| Sample(surface))
                })
                .unwrap();
                let (frame, side) = handle
                    .update(cx, |_, window, cx| {
                        window.render_frame(cx);
                        (
                            window.render_to_image().unwrap(),
                            (48.0 * window.scale_factor()).round(),
                        )
                    })
                    .unwrap();
                for (x, y, expected) in [
                    (0.846, 0.241, [88u8, 102, 122]),
                    (0.506, 0.074, [111, 125, 144]),
                ] {
                    let pixel = frame.get_pixel((x * side) as u32, (y * side) as u32).0;
                    assert!(
                        expected.iter().zip(pixel).all(|(a, b)| a.abs_diff(b) <= 9),
                        "logo at ({x}, {y}) on {surface:#x}: {pixel:?}, expected {expected:?}"
                    );
                }
                // Follow the center of the hand from its tail, through the bend, to the arrow.
                for (x, y, expected) in [
                    (0.478, 0.69, [70u8, 84, 104]),
                    (0.478, 0.56, [79, 93, 113]),
                    (0.505, 0.505, [82, 96, 116]),
                    (0.58, 0.45, [83, 97, 117]),
                ] {
                    let pixel = frame.get_pixel((x * side) as u32, (y * side) as u32).0;
                    assert!(
                        expected.iter().zip(pixel).all(|(a, b)| a.abs_diff(b) <= 4),
                        "hand at ({x}, {y}) on {surface:#x}: {pixel:?}, expected {expected:?}"
                    );
                }
            }
            cx.quit();
        });
    Ok(())
}

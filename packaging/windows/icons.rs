use image::{
    ExtendedColorType, ImageResult, RgbaImage,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops::{FilterType, resize},
};
use std::{env, fs, path::PathBuf};

pub(super) fn directory() -> ImageResult<PathBuf> {
    let source = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("assets/icons");
    println!("cargo:rerun-if-changed={}", source.display());
    let local_fix = env::var_os("CARGO_FEATURE_LOCAL_FIX").is_some();
    if !local_fix && env::var_os("CARGO_FEATURE_DISTRIBUTION").is_some() {
        return Ok(source);
    }

    // Use the original alpha, shading and taskbar states for both test colors.
    let tint = |mut image: RgbaImage| {
        for pixel in image.pixels_mut() {
            let shade = pixel[1];
            let low = shade.saturating_sub(68);
            let high = shade.saturating_add(98);
            let rgb = if local_fix {
                [high, low, low]
            } else {
                [low, shade, high]
            };
            pixel.0[..3].copy_from_slice(&rgb);
        }
        image
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("icons");
    fs::create_dir_all(out.join("tray"))?;
    for name in [
        "32x32.png",
        "tray/on-light-active.png",
        "tray/on-light-paused.png",
        "tray/on-dark-active.png",
        "tray/on-dark-paused.png",
    ] {
        tint(image::open(source.join(name))?.into_rgba8()).save(out.join(name))?;
    }
    let mark = tint(image::open(source.join("icon.ico"))?.into_rgba8());
    let mut frames = Vec::new();
    for side in [32, 16, 24, 48, 64, 256] {
        let frame = resize(&mark, side, side, FilterType::Lanczos3);
        frames.push(IcoFrame::as_png(
            &frame,
            side,
            side,
            ExtendedColorType::Rgba8,
        )?);
    }
    IcoEncoder::new(fs::File::create(out.join("icon.ico"))?).encode_images(&frames)?;
    Ok(out)
}

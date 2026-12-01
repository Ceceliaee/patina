use ico::{IconDir, IconDirEntry, IconImage};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub(super) fn tinted_directory(source: &Path, local_fix: bool) -> io::Result<PathBuf> {
    let tint = |image: &mut IconImage| {
        let (pixels, _) = image.rgba_data_mut().as_chunks_mut::<4>();
        for pixel in pixels {
            let shade = pixel[1];
            let low = shade.saturating_sub(68);
            let high = shade.saturating_add(98);
            let rgb = if local_fix {
                [high, low, low]
            } else {
                [low, shade, high]
            };
            pixel[..3].copy_from_slice(&rgb);
        }
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("icons");
    fs::create_dir_all(out.join("tray"))?;
    for (input, output) in [
        ("icon.ico", "taskbar.ico"),
        ("tray/on-light-active.ico", "tray/on-light-active.ico"),
        ("tray/on-light-paused.ico", "tray/on-light-paused.ico"),
        ("tray/on-dark-active.ico", "tray/on-dark-active.ico"),
        ("tray/on-dark-paused.ico", "tray/on-dark-paused.ico"),
    ] {
        let original = IconDir::read(fs::File::open(source.join(input))?)?;
        let mut tinted = IconDir::new(original.resource_type());
        for entry in original.entries() {
            let mut frame = entry.decode()?;
            tint(&mut frame);
            tinted.add_entry(IconDirEntry::encode_as_png(&frame)?);
        }
        tinted.write(fs::File::create(out.join(output))?)?;
    }
    Ok(out)
}

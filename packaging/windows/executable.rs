use std::env;

#[path = "icons.rs"]
mod icons;

pub fn main() {
    let rc = "../../packaging/windows/executable.rc";
    let fonts = "../../crates/quietpro/assets/fonts";
    println!("cargo:rerun-if-changed=../../packaging/windows/executable.rs");
    println!("cargo:rerun-if-changed={rc}");
    println!("cargo:rerun-if-changed=../../packaging/windows/icons.rs");
    println!("cargo:rerun-if-changed={fonts}/Font-Licenses.txt");
    let icon_dir = icons::directory().expect("prepare Windows application and tray icons");
    println!("cargo:rustc-env=PATINA_ICON_DIR={}", icon_dir.display());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let definitions = [
        format!("MAJOR={}", env::var("CARGO_PKG_VERSION_MAJOR").unwrap()),
        format!("MINOR={}", env::var("CARGO_PKG_VERSION_MINOR").unwrap()),
        format!("PATCH={}", env::var("CARGO_PKG_VERSION_PATCH").unwrap()),
        format!("VERSION_TEXT={version}"),
    ];
    embed_resource::compile_for(
        rc,
        ["patina"],
        embed_resource::ParamsMacrosAndIncludeDirs(
            definitions,
            [icon_dir.to_str().unwrap(), fonts],
        ),
    )
    .manifest_required()
    .expect("embed the Patina executable icon and version information");
}

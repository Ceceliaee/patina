use std::{env, path::PathBuf};

#[path = "icons.rs"]
mod icons;

pub fn main() {
    let rc = "../../packaging/windows/executable.rc";
    let fonts = "../../crates/quietpro/assets/fonts";
    println!("cargo:rerun-if-changed=../../packaging/windows/executable.rs");
    println!("cargo:rerun-if-changed={rc}");
    println!("cargo:rerun-if-changed=../../packaging/windows/icons.rs");
    println!("cargo:rerun-if-changed={fonts}/Font-Licenses.txt");
    let source = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("assets/icons");
    println!("cargo:rerun-if-changed={}", source.display());
    let local_fix = env::var_os("CARGO_FEATURE_LOCAL_FIX").is_some();
    let tinted_shell = local_fix || env::var_os("CARGO_FEATURE_DISTRIBUTION").is_none();
    let icon_dir = if tinted_shell {
        icons::tinted_directory(&source, local_fix).expect("prepare Windows taskbar and tray icons")
    } else {
        source.clone()
    };
    println!("cargo:rustc-env=PATINA_ICON_DIR={}", icon_dir.display());
    let shell_icon = if tinted_shell {
        "taskbar.ico"
    } else {
        "icon.ico"
    };
    println!(
        "cargo:rustc-env=PATINA_SHELL_ICON={}",
        icon_dir.join(shell_icon).display()
    );
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let mut definitions = vec![
        format!("MAJOR={}", env::var("CARGO_PKG_VERSION_MAJOR").unwrap()),
        format!("MINOR={}", env::var("CARGO_PKG_VERSION_MINOR").unwrap()),
        format!("PATCH={}", env::var("CARGO_PKG_VERSION_PATCH").unwrap()),
        format!("VERSION_TEXT={version}"),
    ];
    let mut includes = vec![source.to_str().unwrap(), fonts];
    if tinted_shell {
        definitions.push("PATINA_TINTED_TASKBAR=1".into());
        includes.push(icon_dir.to_str().unwrap());
    }
    embed_resource::compile_for(
        rc,
        ["patina"],
        embed_resource::ParamsMacrosAndIncludeDirs(definitions, includes),
    )
    .manifest_required()
    .expect("embed the Patina executable icon and version information");
}

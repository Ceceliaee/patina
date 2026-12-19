use serde::Deserialize;
use std::{
    error::Error,
    path::{Path, PathBuf},
    process::Command,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn cargo(root: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new(env!("CARGO"))
        .current_dir(root)
        .args(args)
        .status()?;
    if !status.success() {
        return Err(format!("cargo {} failed ({status})", args.join(" ")).into());
    }
    Ok(())
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    match args {
        [] => {
            tools(root)?;
            desktop(root)?;
            plugins(root)?;
            native(root)?;
            super::audit::run(root, false)
        }
        [scope] if scope == "tools" => tools(root),
        [scope] if scope == "desktop" => desktop(root),
        [scope] if scope == "plugins" => plugins(root),
        [scope] if scope == "native" => native(root),
        _ => Err("Usage: cargo xtask check [tools|desktop|plugins|native]".into()),
    }
}

fn tools(root: &Path) -> Result<()> {
    check_lockfiles(root)?;
    super::docs::run(root, false)?;
    cargo(root, &["test", "--locked", "-p", "xtask"])?;
    cargo(
        root,
        &[
            "clippy",
            "--locked",
            "-p",
            "xtask",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )
}

fn desktop(root: &Path) -> Result<()> {
    desktop_dependencies(root)?;
    super::release::check_current_notes(root)?;
    super::i18n::run(root, vec!["check".into()])?;
    let bridge = root.join("examples/remote-status-bridge-worker");
    cargo(&bridge, &["test", "--locked"])?;
    cargo(&bridge, &["fmt", "--all", "--", "--check"])?;
    cargo(
        &bridge,
        &[
            "build",
            "--locked",
            "--workspace",
            "--target",
            "wasm32-unknown-unknown",
            "--release",
        ],
    )
}

const OFFICIAL: &str = "plugins/official/Cargo.toml";
const COUNTER: &str = "plugins/examples/counter/Cargo.toml";

pub(crate) fn plugin_fixtures(root: &Path) -> Result<()> {
    plugin_wasm(root, OFFICIAL, "build")
}

fn plugin_wasm(root: &Path, manifest: &str, action: &str) -> Result<()> {
    let mut args = vec![
        action,
        "--locked",
        "--manifest-path",
        manifest,
        "--workspace",
        "--lib",
        "--target",
        "wasm32-unknown-unknown",
        "--release",
        "--target-dir",
    ];
    if manifest == COUNTER {
        args.extend(["target/plugins", "--examples"]);
    } else {
        args.push("target/plugin-fixtures");
    }
    if action == "clippy" {
        args.extend(["--", "-D", "clippy::suspicious"]);
    }
    cargo(root, &args)
}

fn plugins(root: &Path) -> Result<()> {
    for manifest in [OFFICIAL, COUNTER] {
        cargo(
            root,
            &["fmt", "--manifest-path", manifest, "--all", "--", "--check"],
        )?;
        plugin_wasm(root, manifest, "clippy")?;
        plugin_wasm(root, manifest, "build")?;
    }
    cargo(
        root,
        &["test", "--locked", "-p", "patina-plugin-sdk", "--lib"],
    )?;
    // Select portable tests explicitly. The packages integration test imports Windows APIs.
    cargo(
        root,
        &[
            "test",
            "--locked",
            "-p",
            "patina-plugin-host",
            "--lib",
            "--bin",
            "pack-tool",
            "--test",
            "zip_install",
        ],
    )
}

fn native(root: &Path) -> Result<()> {
    cargo(root, &["fmt", "--all", "--", "--check"])?;
    plugin_fixtures(root)?;
    cargo(root, &["test-headless", "--locked"])?;
    cargo(
        root,
        &[
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
    )
}

fn desktop_dependencies(root: &Path) -> Result<()> {
    let metadata = Command::new(env!("CARGO"))
        .current_dir(root)
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()?;
    if !metadata.status.success() {
        return Err(String::from_utf8_lossy(&metadata.stderr)
            .into_owned()
            .into());
    }
    check_desktop_binaries(&metadata.stdout)?;
    for target in ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"] {
        for package in [
            "patina",
            "patina-cli",
            "patina-cli-protocol",
            "patina-ui",
            "patina-activity",
            "patina-activity-model",
            "patina-desktop-protocol",
            "patina-i18n",
            "patina-plugin-host",
            "patina-plugin-sdk",
            "patina-storage",
            "patina-windows-integration",
            "quietpro",
        ] {
            let output = Command::new(env!("CARGO"))
                .current_dir(root)
                .args([
                    "tree",
                    "--locked",
                    "-p",
                    package,
                    "--target",
                    target,
                    "-e",
                    "normal,build",
                    "--prefix",
                    "none",
                    "--format",
                    "{p}",
                ])
                .output()?;
            if !output.status.success() {
                return Err(format!(
                    "cargo tree {package} {target}: {}",
                    String::from_utf8_lossy(&output.stderr)
                )
                .into());
            }
            let tree = std::str::from_utf8(&output.stdout)?;
            for name in tree
                .lines()
                .filter_map(|line| line.split_whitespace().next())
            {
                if forbidden_dependency(package, name) {
                    return Err(format!("{target}: {package} pulls in {name}").into());
                }
            }
        }
    }
    Ok(())
}

fn check_lockfiles(root: &Path) -> Result<()> {
    for lock in super::audit::LOCKS
        .iter()
        .copied()
        .chain(["vendor/accesskit_windows/Cargo.lock"])
    {
        let manifest: toml::Value = toml::from_str(&std::fs::read_to_string(root.join(lock))?)?;
        for package in manifest["package"].as_array().ok_or("invalid Cargo.lock")? {
            let name = package["name"].as_str().ok_or("missing package name")?;
            if name.contains("tauri") {
                return Err(format!("{lock} resolves {name}").into());
            }
        }
    }
    Ok(())
}

fn forbidden_dependency(package: &str, name: &str) -> bool {
    let gui = matches!(name, "patina-ui" | "quietpro") || name.starts_with("gpui");
    let storage = name.starts_with("sqlx")
        || matches!(
            name,
            "patina-activity" | "patina-storage" | "libsqlite3-sys"
        );
    let engine = matches!(name, "patina-plugin-host" | "wasmi" | "wasmtime" | "wasmer");
    name.contains("tauri")
        || match package {
            "patina-ui" | "quietpro" => storage || engine,
            "patina-cli" | "patina-cli-protocol" => {
                gui || storage
                    || engine
                    || (name.starts_with("patina-")
                        && name != package
                        && name != "patina-cli-protocol")
            }
            "patina-activity-model"
            | "patina-desktop-protocol"
            | "patina-i18n"
            | "patina-plugin-sdk" => gui || storage || engine,
            "patina-storage" => gui || engine || name == "patina-activity",
            "patina-activity" => gui,
            "patina-plugin-host" => gui || storage || name == "patina-desktop-protocol",
            "patina-windows-integration" => gui || storage || engine,
            _ => false,
        }
}

fn check_desktop_binaries(metadata: &[u8]) -> Result<()> {
    #[derive(Deserialize)]
    struct Workspace {
        workspace_root: PathBuf,
        packages: Vec<Package>,
    }
    #[derive(Deserialize)]
    struct Package {
        name: String,
        manifest_path: PathBuf,
        targets: Vec<Target>,
    }
    #[derive(Deserialize)]
    struct Target {
        name: String,
        kind: Vec<String>,
    }
    let workspace: Workspace = serde_json::from_slice(metadata)?;
    let apps = workspace.workspace_root.join("apps");
    let mut binaries = Vec::new();
    for package in &workspace.packages {
        if package.manifest_path.starts_with(&apps) {
            for target in &package.targets {
                if target.kind.iter().any(|kind| kind == "bin") {
                    binaries.push((package.name.as_str(), target.name.as_str()));
                }
            }
        }
    }
    binaries.sort_unstable();
    if binaries != [("patina", "patina"), ("patina-cli", "patina-cli")] {
        return Err(
            format!("Expected the Patina desktop and CLI binaries, found {binaries:?}").into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_and_headless_suites_keep_their_explicit_feature_gates() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for (project, suite, feature) in [
            ("apps/patina", "cli", "native-tests"),
            ("apps/patina", "lifecycle", "native-tests"),
            ("apps/patina", "pages", "native-tests"),
            ("apps/patina", "resources", "native-tests"),
            ("apps/patina", "today", "native-tests"),
            ("apps/patina", "updater", "ci-update-acceptance"),
            ("crates/updater", "installer", "native-tests"),
            ("crates/quietpro", "controls", "native-tests"),
            ("crates/quietpro", "headless", "test-support"),
        ] {
            let manifest = root.join(project).join("Cargo.toml");
            let package: toml::Value =
                toml::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
            let target = package["test"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"].as_str() == Some(suite))
                .unwrap_or_else(|| panic!("{project}: missing test {suite}"));
            assert_eq!(
                target["required-features"].as_array().unwrap(),
                &[toml::Value::from(feature)],
                "{project}: {suite}"
            );
            let features = package["features"].as_table().unwrap();
            let mut todo = vec!["default"];
            let mut visited = std::collections::BTreeSet::new();
            while let Some(name) = todo.pop() {
                if !visited.insert(name) {
                    continue;
                }
                assert_ne!(name, feature, "{project}: {suite} enabled by default");
                if let Some(items) = features.get(name).and_then(toml::Value::as_array) {
                    todo.extend(items.iter().filter_map(toml::Value::as_str));
                }
            }
        }
    }

    #[test]
    fn desktop_inventory_counts_binary_targets_and_excludes_examples_and_tools() {
        let mut workspace = serde_json::json!({"workspace_root": "/repo", "packages": [
            {"name":"patina","manifest_path":"/repo/apps/patina/Cargo.toml","targets":[
                {"name":"patina","kind":["lib"]}, {"name":"patina","kind":["bin"]},
                {"name":"windows-resource-sample","kind":["example"]}]},
            {"name":"patina-ui","manifest_path":"/repo/apps/patina-ui/Cargo.toml","targets":[
                {"name":"patina_ui","kind":["lib"]}]},
            {"name":"xtask","manifest_path":"/repo/xtask/Cargo.toml","targets":[
                {"name":"xtask","kind":["bin"]}]}
        ]});
        assert!(check_desktop_binaries(&serde_json::to_vec(&workspace).unwrap()).is_err());
        workspace["packages"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "name":"patina-cli","manifest_path":"/repo/apps/patina-cli/Cargo.toml",
                "targets":[{"name":"patina-cli","kind":["bin"]}]
            }));
        assert!(check_desktop_binaries(&serde_json::to_vec(&workspace).unwrap()).is_ok());
        workspace["packages"].as_array_mut().unwrap().swap(0, 3);
        assert!(check_desktop_binaries(&serde_json::to_vec(&workspace).unwrap()).is_ok());
        workspace["packages"][1]["targets"][0]["kind"] = serde_json::json!(["bin"]);
        assert!(check_desktop_binaries(&serde_json::to_vec(&workspace).unwrap()).is_err());
    }

    #[test]
    fn role_libraries_keep_their_dependency_boundaries() {
        assert!(!forbidden_dependency("patina", "gpui-kit"));
        assert!(!forbidden_dependency("patina-ui", "gpui-kit"));
        assert!(!forbidden_dependency("patina-activity", "sqlx-core"));
        assert!(!forbidden_dependency(
            "patina-plugin-host",
            "patina-plugin-sdk"
        ));
        assert!(!forbidden_dependency("patina-plugin-host", "wasmtime"));
        for name in ["patina-desktop-protocol", "gpui-kit", "sqlx-core"] {
            assert!(forbidden_dependency("patina-plugin-host", name));
        }
        for name in ["sqlx-core", "patina-activity", "wasmtime"] {
            assert!(forbidden_dependency("patina-ui", name));
            assert!(forbidden_dependency("quietpro", name));
            assert!(forbidden_dependency("patina-windows-integration", name));
        }
        for package in [
            "patina-activity-model",
            "patina-desktop-protocol",
            "patina-i18n",
            "patina-plugin-sdk",
        ] {
            assert!(!forbidden_dependency(package, "serde"));
            for name in ["quietpro", "sqlx", "patina-storage", "wasmi", "gpui-kit"] {
                assert!(forbidden_dependency(package, name));
            }
        }
        assert!(!forbidden_dependency("patina-storage", "sqlx"));
        assert!(forbidden_dependency("patina-storage", "patina-activity"));
        assert!(!forbidden_dependency("patina-cli", "patina-cli-protocol"));
        assert!(forbidden_dependency("patina-cli", "patina-activity-model"));
        for name in ["patina-ui", "gpui-kit"] {
            assert!(forbidden_dependency("patina-windows-integration", name));
            assert!(forbidden_dependency("patina-activity", name));
        }
        assert!(forbidden_dependency("patina", "tauri-runtime"));
        for package in ["patina-cli", "patina-cli-protocol"] {
            for name in [
                "patina-ui",
                "sqlx",
                "patina-updater",
                "patina-desktop-protocol",
                "wasmtime",
            ] {
                assert!(forbidden_dependency(package, name));
            }
        }
    }
}

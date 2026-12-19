use super::{Candidate, Command, Path, Result, Value, output, require, valid_sha};

#[derive(Default)]
pub(super) struct Scope {
    desktop: bool,
    plugin: bool,
    extension: bool,
    plugin_link: bool,
    extension_link: bool,
}

impl Scope {
    fn all() -> Self {
        Self {
            desktop: true,
            plugin: true,
            extension: true,
            plugin_link: true,
            extension_link: true,
        }
    }

    pub(super) fn outputs(&self) -> [(&'static str, bool); 5] {
        [
            ("desktop", self.desktop),
            ("plugin", self.plugin),
            ("extension", self.extension),
            ("plugin_link", self.plugin_link),
            ("extension_link", self.extension_link),
        ]
    }

    // A mixed push may touch several independent products. Only shared contracts
    // require the other product's results at release time.
    pub(super) fn include(&mut self, path: &str, version_only: impl FnOnce() -> bool) {
        if crate::docs::product_guide(path) {
            return;
        }
        let under = |dirs: &[&str]| dirs.iter().any(|&dir| path.starts_with(dir));
        if matches!(
            path,
            "plugins/origin.txt"
                | "rust-toolchain.toml"
                | ".cargo/config.toml"
                | ".github/scripts/plugin-release/catalog.mjs"
                | ".github/scripts/plugin-release/channel.mjs"
                | "services/plugin-api/src/api.mjs"
                | "services/plugin-api/src/index.mjs"
                | "services/plugin-api/src/common.mjs"
                | "services/plugin-api/src/codes.mjs"
                | "services/plugin-api/src/handoff.mjs"
                | "services/plugin-api/src/accounts.mjs"
                | "services/plugin-api/src/orders.mjs"
                | "apps/patina/src/dev_preview.rs"
                | "apps/patina/tests/pages/tools.rs"
                | "crates/desktop-protocol/src/tools.rs"
                | "crates/activity-model/src/tools.rs"
                | "crates/activity-model/src/tool_notifications.rs"
        ) || under(&[
            "crates/plugin-host/",
            "crates/plugin-sdk/",
            "crates/activity/src/recording/tools",
            "crates/activity/src/data/repositories/tools",
            "apps/patina/src/bundled_tools",
            "apps/patina/src/tool_service",
            "apps/patina/src/tool_events",
            "apps/patina/src/plugin_account",
            "apps/patina-ui/src/features/tools/",
        ]) || (matches!(
            path,
            "Cargo.toml"
                | "Cargo.lock"
                | "plugins/official/focus/manifest.json"
                | "plugins/official/reminders/manifest.json"
        ) && !version_only())
        {
            self.plugin_link = true;
            self.desktop = true;
            self.plugin = true;
        } else if matches!(
            path,
            "docs/web-sync-protocol.md"
                | "crates/activity-model/src/settings.rs"
                | "crates/activity-model/src/web_activity.rs"
                | "extensions/web-sync/src/browser.d.ts"
                | "extensions/web-sync/src/chromium/background.ts"
                | "extensions/web-sync/src/firefox/background.ts"
                | "extensions/web-sync/src/shared/background-status.ts"
                | "extensions/web-sync/src/shared/ui/options.ts"
                | "extensions/web-sync/src/shared/runtime.d.ts"
        ) || under(&[
            "crates/activity/src/engine/web_activity",
            "crates/activity/src/platform/web_activity_",
        ]) {
            self.extension_link = true;
            self.desktop = true;
            self.extension = true;
        } else if matches!(
            path,
            ".github/workflows/plugin-verify.yml" | ".github/workflows/plugin-release.yml"
        ) || under(&[
            "plugins/",
            "services/plugin-api/",
            ".github/scripts/plugin-release/",
        ]) {
            self.plugin = true;
        } else if matches!(
            path,
            ".github/workflows/extension-verify.yml"
                | ".github/workflows/extension-release.yml"
                | ".github/workflows/extension-packages.yml"
                | ".github/scripts/setup-web-sync-pnpm.mjs"
        ) || path.starts_with("extensions/web-sync/")
        {
            self.extension = true;
        } else if matches!(
            path,
            "Cargo.toml"
                | "Cargo.lock"
                | "CHANGELOG.md"
                | ".github/workflows/desktop-verify.yml"
                | ".github/workflows/desktop-release.yml"
                | "xtask/src/ci/windows.rs"
                | "xtask/src/ci/nsis.rs"
                | "xtask/src/desktop.rs"
        ) || under(&[
            "apps/",
            "crates/",
            "locales/",
            "packaging/",
            "vendor/",
            "examples/remote-status-bridge-worker/",
            "xtask/src/i18n/",
        ]) {
            self.desktop = true;
        } else if !repo_only(path) {
            // Shared CI and unknown inputs must never suppress a verification.
            *self = Self::all();
        }
    }
}

fn repo_only(path: &str) -> bool {
    matches!(path, "LICENSE" | ".github/pull_request_template.md")
        || (!path.contains('/') && path.ends_with(".md"))
        || path.starts_with("docs/")
        || path.starts_with(".agents/skills/")
        || path.starts_with("skills/")
        || path.starts_with(".github/assets/")
        || path.starts_with(".github/ISSUE_TEMPLATE/")
}

// Version bumps in the desktop workspace and the two embedded plugin listings
// are routine releases. Compare the actual Git blobs before narrowing the scope.
fn without_versions(path: &str, raw: &[u8]) -> Option<Value> {
    fn remove_version(package: &mut Value) -> Option<()> {
        let version = package.as_object_mut()?.remove("version")?;
        semver::Version::parse(version.as_str()?).ok()?;
        Some(())
    }
    let mut doc: Value = if path.ends_with(".json") {
        serde_json::from_slice(raw).ok()?
    } else {
        toml::from_str(std::str::from_utf8(raw).ok()?).ok()?
    };
    match path {
        "Cargo.toml" => remove_version(doc.pointer_mut("/workspace/package")?)?,
        "Cargo.lock" => {
            for package in doc.get_mut("package")?.as_array_mut()? {
                let name = package.get("name")?.as_str()?;
                if package.get("source").is_none()
                    && (name == "patina" || name.starts_with("patina-"))
                    && !name.starts_with("patina-plugin-")
                {
                    remove_version(package)?;
                }
            }
        }
        _ => remove_version(&mut doc)?,
    }
    Some(doc)
}

fn changes(root: &Path, candidate: &Candidate, before: Option<&str>) -> Result<Scope> {
    let git = |args: &[&str]| output(Command::new("git").current_dir(root).args(args));
    let head = &candidate.head;
    let base = if let Some(pr) = &candidate.pull {
        String::from_utf8(git(&["merge-base", "--all", &pr.base, head])?)?
            .trim()
            .to_owned()
    } else {
        before.unwrap_or_default().to_owned()
    };
    require(
        valid_sha(&base) && !base.bytes().all(|b| b == b'0'),
        "Missing or ambiguous base",
    )?;
    // Disabling rename detection keeps both sides of moves between products.
    let bytes = git(&[
        "diff",
        "--name-only",
        "-z",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        &base,
        head,
        "--",
    ])?;
    let mut scope = Scope::default();
    if bytes.is_empty() {
        // Rechecking an unchanged main tree must not waive a failed compatibility check.
        return Ok(if candidate.pull.is_none() {
            Scope::all()
        } else {
            scope
        });
    }
    let paths = std::str::from_utf8(&bytes)?
        .strip_suffix('\0')
        .ok_or("Incomplete Git diff")?;
    for path in paths.split('\0') {
        scope.include(path, || {
            let read = |rev: &str| {
                let blob = git(&["cat-file", "blob", &format!("{rev}:{path}")]).ok()?;
                without_versions(path, &blob)
            };
            read(&base).is_some_and(|old| read(head).as_ref() == Some(&old))
        });
    }
    Ok(scope)
}

pub(super) fn detect(root: &Path, candidate: &Candidate, before: Option<&str>) -> Scope {
    changes(root, candidate, before).unwrap_or_else(|error| {
        eprintln!("Cannot determine verification scope ({error}). Running all checks.");
        Scope::all()
    })
}

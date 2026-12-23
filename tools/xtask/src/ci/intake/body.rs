use super::{Change, WEB_SYNC, ui, web_sync_ui};
use regex::Regex;
use std::collections::BTreeMap;
use url::Url;

const GOVERNANCE: [&str; 6] = [
    "AGENTS.md",
    "extensions/web-sync/AGENTS.md",
    "CONTRIBUTING.md",
    "docs/quality.md",
    "docs/documentation.md",
    ".github/pull_request_template.md",
];
const PLUGIN_API: &str = "services/plugin-api/";
const API_TEST: &str = "node --test --test-isolation=none services/plugin-api/test/*.test.ts";
fn is_documentation_path(path: &str) -> bool {
    GOVERNANCE.contains(&path)
        || crate::docs::product_guide(path)
        || matches!(path, "README.md" | "README.zh-CN.md" | "CHANGELOG.md")
        || ((path.starts_with("docs/") || crate::docs::web_sync_document(path))
            && path.ends_with(".md")
            && path
                .split('/')
                .all(|s| !s.starts_with('.') && !s.is_empty() && !s.contains('\\')))
}
fn sections(body: &str) -> BTreeMap<String, String> {
    let comments = Regex::new(r"(?s)<!--.*?(?:-->|$)").unwrap();
    let body = comments.replace_all(body, "");
    let mut parts = BTreeMap::<String, String>::new();
    let mut key = String::new();
    for line in body.lines() {
        if let Some(h) = line.trim_end().strip_prefix("## ") {
            key = h.trim().to_ascii_lowercase();
        } else {
            let section = parts.entry(key.clone()).or_default();
            section.push_str(line);
            section.push('\n');
        }
    }
    parts
}
fn checked(section: &str) -> impl Iterator<Item = &str> {
    section.lines().filter_map(|l| {
        let t = l.trim().strip_prefix('-')?.trim_start();
        t.strip_prefix("[x]")
            .or_else(|| t.strip_prefix("[X]"))
            .map(str::trim)
    })
}
fn field<'a>(section: &'a str, key: &str) -> Option<&'a str> {
    section
        .lines()
        .filter_map(|l| l.trim().strip_prefix('-')?.trim().split_once(':'))
        .find(|(l, v)| l.eq_ignore_ascii_case(key) && !v.trim().is_empty())
        .map(|(_, v)| v.trim())
}
fn screenshots(s: &str) -> bool {
    Regex::new(r#"https://[^\s"'<>]+"#)
        .unwrap()
        .find_iter(s)
        .any(|m| {
            let Ok(u) = Url::parse(m.as_str().trim_end_matches([')', '>', '.', ',', ';'])) else {
                return false;
            };
            match u.host_str() {
                None | Some("raw.githubusercontent.com") => false,
                Some("github.com") => u
                    .path()
                    .strip_prefix("/user-attachments/assets/")
                    .is_some_and(|v| !v.is_empty()),
                Some(_) => [".png", ".jpg", ".jpeg", ".webp"]
                    .iter()
                    .any(|ext| u.path().to_ascii_lowercase().ends_with(ext)),
            }
        })
}
// Resolve from repository layout, without consulting manifests supplied by a PR.
fn package_for(path: &str) -> Option<(String, String)> {
    let mut parts = path.split('/');
    let area = parts.next()?;
    let dir = parts.next()?;
    let package = match (area, dir) {
        ("apps", _) | ("crates", "quietpro") | ("tools", "xtask") => dir.to_owned(),
        ("crates", _) => format!("patina-{dir}"),
        ("vendor", "gpui-platform") => {
            let variant = parts.next()?;
            return Some((
                format!("gpui-{variant}-platform"),
                format!("vendor/gpui-platform/{variant}/Cargo.toml"),
            ));
        }
        ("vendor", _) => dir.to_owned(),
        _ => return None,
    };
    Some((package, format!("{area}/{dir}/Cargo.toml")))
}

fn selects_package(args: std::str::SplitWhitespace<'_>, path: &str) -> bool {
    let owner = package_for(path);
    let vendor = path.starts_with("vendor/");
    let mut args = args.take_while(|&arg| arg != "--");
    let mut workspace = false;
    let mut package = None;
    let mut manifest = None;
    let mut excluded = false;
    let mut target_selected = false;
    let mut target_matches = false;
    let has_bin = owner
        .as_ref()
        .is_some_and(|(name, _)| matches!(name.as_str(), "patina" | "patina-cli" | "xtask"));
    let matches = |value: &str| {
        let name = value
            .trim_matches(['\'', '"'])
            .split(['@', ':'])
            .next()
            .unwrap_or("");
        owner
            .as_ref()
            .map_or(!matches!(name, "" | "xtask"), |(target, _)| name == target)
    };
    while let Some(arg) = args.next() {
        let (flag, value) = arg
            .split_once('=')
            .map_or((arg, None), |(f, v)| (f, Some(v)));
        let mut argument = || value.or_else(|| args.next()).unwrap_or("");
        match flag {
            "--workspace" | "--all" => workspace = true,
            "-p" | "--package" => {
                package = Some(matches(argument()) || package.unwrap_or(false));
            }
            _ if arg.starts_with("-p") => {
                package = Some(matches(&arg[2..]) || package.unwrap_or(false));
            }
            "--exclude" => {
                let name = argument();
                if name.contains(['*', '?', '[']) {
                    return false;
                }
                excluded |= owner.is_some() && matches(name);
            }
            "--manifest-path" => {
                let raw = argument().trim_matches(['\'', '"']).replace('\\', "/");
                manifest = Some(raw.strip_prefix("./").unwrap_or(&raw).to_string());
            }
            "--bin" | "--bins" | "--lib" | "--test" | "--tests" | "--all-targets" => {
                target_selected = true;
                target_matches |= match flag {
                    "--bin" => matches(argument()) && has_bin,
                    "--bins" => has_bin,
                    "--lib" => {
                        !path.starts_with("apps/patina-cli/") && !path.starts_with("tools/xtask/")
                    }
                    "--test" => {
                        let case = argument().trim_matches(['\'', '"']);
                        !case.is_empty()
                            && case
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                            && owner.as_ref().is_some_and(|(_, manifest)| {
                                let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                                    .join("../..")
                                    .join(manifest)
                                    .with_file_name("tests");
                                tests.join(format!("{case}.rs")).is_file()
                                    || tests.join(case).join("main.rs").is_file()
                            })
                    }
                    _ => true,
                };
            }
            _ => {}
        }
    }
    if target_selected && !target_matches {
        return false;
    }
    let exact_manifest = manifest.as_ref().is_some_and(|m| {
        owner.as_ref().map_or_else(
            || m.starts_with("apps/") || m.starts_with("crates/"),
            |(_, target)| m == target,
        )
    });
    if vendor || manifest.as_ref().is_some_and(|m| m.starts_with("vendor/")) {
        return vendor && exact_manifest && package.unwrap_or(true);
    }
    if manifest
        .as_ref()
        .is_some_and(|m| m != "Cargo.toml" && package_for(m).is_none_or(|(_, target)| target != *m))
    {
        return false;
    }
    if workspace {
        return !excluded;
    }
    package.unwrap_or(exact_manifest || (manifest.is_none() && path.starts_with("tools/xtask/")))
}

fn covers_docs_tests(command: &str) -> bool {
    matches!(
        command,
        "cargo test -p xtask docs::"
            | "cargo test --locked -p xtask docs::"
            | "cargo test -p xtask"
            | "cargo test --locked -p xtask"
            | "cargo test --workspace"
            | "cargo test --locked --workspace"
            | "cargo test --workspace --locked"
            | "cargo xtask check native"
    )
}

fn test_command(s: &str, path: &str) -> bool {
    let mut tokens = s.split_whitespace();
    if tokens.next() != Some("cargo") {
        return false;
    }
    let manifest = matches!(path, "Cargo.toml" | "Cargo.lock");
    let workspace_crate = path.starts_with("apps/") || path.starts_with("crates/");
    match tokens.next() {
        Some("test") => {
            let docs_filter = tokens
                .clone()
                .any(|arg| arg.trim_matches(['\'', '"']).starts_with("docs::"));
            if docs_filter
                && path != "tools/xtask/src/docs.rs"
                && !path.starts_with("tools/xtask/src/docs/")
            {
                return false;
            }
            !path.starts_with("plugins/")
                && !path.starts_with("locales/")
                && !path.starts_with("examples/")
                && !tokens
                    .clone()
                    .any(|arg| matches!(arg, "--list" | "--no-run" | "--help" | "-h"))
                && (!(manifest
                    || workspace_crate
                    || path.starts_with("vendor/")
                    || path.starts_with("tools/xtask/"))
                    || selects_package(tokens, path))
        }
        Some("xtask") => match tokens.collect::<Vec<_>>().as_slice() {
            ["check", "tools"] => path.starts_with("tools/xtask/"),
            ["check", "desktop"] => {
                manifest
                    || (workspace_crate && path.ends_with("/Cargo.toml"))
                    || path.starts_with("locales/")
                    || path.starts_with("examples/remote-status-bridge-worker/")
            }
            ["check", "plugins"] => {
                path.starts_with("plugins/")
                    || path.starts_with("crates/plugin-sdk/")
                    || path.starts_with("crates/plugin-host/")
            }
            ["check", "native"] => manifest || workspace_crate,
            _ => false,
        },
        _ => false,
    }
}
pub(super) fn assess(body: &str, files: &[Change], errors: &mut Vec<String>) {
    let parts = sections(body);
    let get = |k: &str| parts.get(k).map(String::as_str).unwrap_or("").trim();
    for heading in [
        "purpose",
        "accepted scope",
        "changes",
        "scope boundary",
        "owner check",
        "risk review",
        "ui review",
        "validation",
        "contributor checklist",
    ] {
        if get(heading).is_empty() {
            errors.push(format!("missing-pr-section: {heading}"))
        }
    }
    if !Regex::new(r"(?i)(?:#\d+\b|https://\S+)")
        .unwrap()
        .is_match(get("accepted scope"))
    {
        errors.push("missing-accepted-scope: link the agreed issue or approval".into())
    }
    for section in ["changes", "purpose"] {
        if !get(section)
            .lines()
            .any(|l| !matches!(l.trim(), "" | "-" | "Refs #" | "Refs#"))
        {
            errors.push(format!("incomplete-pr-sections: describe {section}"))
        }
    }
    for (section, labels) in [
        ("scope boundary", &["In scope", "Out of scope"][..]),
        (
            "owner check",
            &["UI owner", "Rust owner", "Why this placement fits"][..],
        ),
        (
            "risk review",
            &[
                "Tracking correctness",
                "Local data safety",
                "Privacy or security",
                "Compatibility and migration",
                "Failure and recovery behavior",
            ][..],
        ),
    ] {
        for key in labels {
            let value = field(get(section), key).or_else(|| match *key {
                "UI owner" => field(get(section), "GPUI owner"),
                _ => None,
            });
            if value.is_none() {
                errors.push(format!(
                    "incomplete-pr-sections: fill in {key} under {section}"
                ))
            }
        }
    }
    let checklist = get("contributor checklist");
    if checked(checklist).next().is_none()
        || checklist.lines().any(|l| {
            l.trim()
                .strip_prefix('-')
                .is_some_and(|v| v.trim_start().starts_with("[ ]"))
        })
    {
        errors.push("unchecked-contributor-checklist: complete the contributor checklist".into())
    }
    let commands: Vec<_> = checked(get("validation"))
        .filter_map(|l| {
            l.strip_prefix('\x60')?
                .split_once('\x60')
                .map(|(cmd, _)| cmd)
        })
        .collect();
    let document = |f: &Change| {
        !f.binary && matches!(f.status, b'A' | b'D' | b'M') && is_documentation_path(&f.path)
    };
    // Skills share link and packaging checks. Behavior still needs review.
    let skill = |f: &Change| {
        !f.binary
            && matches!(f.status, b'A' | b'D' | b'M')
            && (f.path.starts_with(".agents/skills/") || f.path.starts_with("skills/patina-cli/"))
            && (f.path.ends_with(".md") || f.path.ends_with("/evals/evals.json"))
    };
    let skills_changed = files.iter().any(skill);
    let web = files
        .iter()
        .any(|f| f.path.starts_with(WEB_SYNC) && !document(f));
    if web
        && !commands.contains(&"pnpm --dir extensions/web-sync run check")
        && !commands.contains(&"pnpm run check")
    {
        errors.push(
            "incomplete-pr-sections: confirm pnpm --dir extensions/web-sync run check".into(),
        );
    }
    if files
        .iter()
        .any(|f| f.path.starts_with(PLUGIN_API) && !document(f))
        && !commands.contains(&API_TEST)
    {
        errors.push(format!("incomplete-pr-sections: confirm {API_TEST}"));
    }
    // The full Rust suite includes tools, but neither covers the Node checks above.
    if !commands.contains(&"cargo xtask check") {
        if (files.iter().any(document) || skills_changed)
            && !commands.contains(&"cargo xtask check tools")
        {
            if !commands.contains(&"cargo xtask docs check") {
                errors.push("incomplete-pr-sections: confirm cargo xtask docs check".into())
            }
            if (skills_changed || files.iter().any(|f| GOVERNANCE.contains(&f.path.as_str())))
                && !commands.iter().any(|c| covers_docs_tests(c))
            {
                errors.push("incomplete-pr-sections: confirm documentation governance tests".into())
            }
        }
        if files.is_empty()
            || files.iter().any(|f| {
                !document(f)
                    && !skill(f)
                    && !f.path.starts_with(WEB_SYNC)
                    && !f.path.starts_with(PLUGIN_API)
                    && !commands.iter().any(|s| test_command(s, &f.path))
            })
        {
            errors
                .push("incomplete-pr-sections: confirm focused tests for each changed area".into())
        }
    }
    if files.iter().any(|f| ui(&f.path) || web_sync_ui(&f.path)) {
        let section = get("ui review");
        let checked: Vec<_> = checked(section).collect();
        let repeat=field(section,"Repeatable test or existing owner test").is_some_and(|s|{
            Regex::new(r"(?i)(?:\bcargo (?:test|xtask check)\b|(?:apps|crates)/\S+/tests/\S+\.rs|(?:existing owner|structural|browser) test\s*[:=-]\s*\S)").unwrap().is_match(s)
        });
        if !checked.contains(&"UI follows Quiet Pro")
            || !checked.contains(&"Screenshots attached externally")
            || field(section, "Affected states").is_none()
            || field(section, "Keyboard and focus").is_none()
            || !repeat
            || !screenshots(get("screenshots"))
        {
            errors.push("missing-ui-evidence: provide external screenshots, Quiet Pro review, keyboard and focus states, and a repeatable owner test".into())
        }
    }
}

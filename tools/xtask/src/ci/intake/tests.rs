use super::*;
use std::{collections::BTreeMap, fs, process::Command};

fn change(path: &str) -> Change {
    Change {
        path: path.into(),
        status: b'M',
        add: 1,
        ..Change::default()
    }
}
const BODY: &str = "## Purpose\nFix the report.\n## Accepted Scope\nRefs #123\n## Changes\nFix the report heading.\n## Scope Boundary\n- In scope: report\n- Out of scope: other reports\n## Owner Check\n- UI owner: report page\n- Rust owner: report model\n- Why this placement fits: owner handles headings\n## Risk Review\n- Tracking correctness: N/A\n- Local data safety: N/A\n- Privacy or security: N/A\n- Compatibility and migration: N/A\n- Failure and recovery behavior: N/A\n## UI Review\n- [x] UI follows Quiet Pro\n- [x] Screenshots attached externally\n- Affected states: empty\n- Keyboard and focus: unchanged order\n- Repeatable test or existing owner test: cargo test -p patina-ui\n## Validation\n- [x] \x60cargo xtask check\x60\n## Screenshots\nhttps://github.com/user-attachments/assets/test-id\n## Contributor Checklist\n- [x] Completed owner review.";
fn body_fails(body: &str, files: &[Change]) -> bool {
    let mut errors = vec![];
    body::assess(body, files, &mut errors);
    !errors.is_empty()
}

fn validation(commands: &[&str]) -> String {
    BODY.replace("cargo xtask check", &commands.join("`\n- [x] `"))
}

#[test]
fn intake_requires_accepted_scope_complete_visible_fields_and_external_evidence() {
    let files = [change("apps/patina-ui/src/features/today/mod.rs")];
    assert!(!body_fails(BODY, &files));
    assert!(!body_fails(
        &BODY.replace("- UI owner:", "- GPUI owner:"),
        &files
    ));
    for (old, new) in [
        ("Refs #123", "<!-- Refs #123 -->"),
        ("- In scope: report", "- In scope:"),
        ("- Rust owner: report model", "- Rust owner:"),
        ("- UI owner: report page", "- UI owner:"),
        ("## Changes", "## Else"),
        ("[x] Completed", "[ ] Completed"),
        ("[x] UI follows Quiet Pro", "[ ] UI follows Quiet Pro"),
        ("cargo test -p patina-ui", "I looked at it"),
        (
            "https://github.com/user-attachments/assets/test-id",
            "https://github.com/owner/project/blob/main/a.png",
        ),
        (
            "https://github.com/user-attachments/assets/test-id",
            "https://raw.githubusercontent.com/owner/a.png",
        ),
        (
            "https://github.com/user-attachments/assets/test-id",
            "<!-- https://example.org/review.png -->",
        ),
    ] {
        assert!(body_fails(&BODY.replace(old, new), &files), "{old}")
    }
    assert!(!body_fails(
        &BODY.replace(
            "https://github.com/user-attachments/assets/test-id",
            "https://images.example.org/review.png"
        ),
        &files
    ));
}
#[test]
fn docs_only_and_governance_evidence_match_actual_file_types() {
    let docs = BODY.replace("cargo xtask check", "cargo xtask docs check");
    assert!(!body_fails(&docs, &[change("docs/guide.md")]));
    assert!(!body_fails(
        &docs,
        &[change("services/plugin-api/README.md")]
    ));
    assert!(!body_fails(
        &docs,
        &[change("plugins/examples/counter/README.md")]
    ));
    let governed = docs.replace(
        "## Screenshots",
        "- [x] \x60cargo test -p xtask docs::\x60\n## Screenshots",
    );
    for path in [
        "CONTRIBUTING.md",
        "docs/documentation.md",
        "docs/quality.md",
    ] {
        assert!(body_fails(&docs, &[change(path)]), "{path}");
        assert!(!body_fails(&governed, &[change(path)]), "{path}");
        assert!(!body_fails(BODY, &[change(path)]), "{path}");
    }
    assert!(body_fails(
        &docs,
        &[Change {
            binary: true,
            ..change("docs/guide.md")
        }]
    ));
    assert!(body_fails(
        &docs,
        &[Change {
            status: b'T',
            ..change("docs/guide.md")
        }]
    ));
    assert!(body_fails(&docs, &[change("Cargo.toml")]));
    assert!(!body_fails(
        &BODY.replace("cargo xtask check", "cargo test --locked -p patina-ui"),
        &[change("Cargo.toml")]
    ));
    assert!(body_fails(&docs, &[]));
    let application = [change("apps/patina/src/main.rs")];
    for cmd in [
        "cargo test --no-run",
        "cargo test -- --list",
        "cargo xtask check tools",
    ] {
        assert!(body_fails(
            &BODY.replace("cargo xtask check", cmd),
            &application
        ));
    }
}
#[test]
fn market_guides_are_documents_but_do_not_exempt_code_or_skill_changes() {
    let docs = "cargo xtask docs check";
    let plugins = "cargo xtask check plugins";
    for guide in ["plugins/README.md", "plugins/README.zh-CN.md"] {
        assert!(!body_fails(&validation(&[docs]), &[change(guide)]));
        let files = [change(guide), change("plugins/official/focus/src/lib.rs")];
        assert!(body_fails(&validation(&[docs]), &files));
        assert!(body_fails(&validation(&[plugins]), &files));
        assert!(!body_fails(&validation(&[docs, plugins]), &files));
    }
    let nested = change("plugins/official/focus/README.zh-CN.md");
    let helper = change(".agents/skills/patina-cli/scripts/helper.rs");
    let tools = validation(&["cargo xtask check tools"]);
    assert!(body_fails(&tools, &[helper]));
    assert!(body_fails(&validation(&[docs]), &[nested]));
    let tests = "cargo test -p xtask docs::";
    for path in [
        ".agents/skills/patina-cli/SKILL.md",
        ".agents/skills/patina-cli/evals/evals.json",
        "skills/patina-cli/SKILL.md",
        "skills/patina-cli/references/reports.md",
    ] {
        for insufficient in [docs, tests, "cargo test -p patina"] {
            assert!(body_fails(&validation(&[insufficient]), &[change(path)]));
        }
        assert!(!body_fails(&validation(&[docs, tests]), &[change(path)]));
        assert!(!body_fails(&tools, &[change(path)]));
        assert!(!body_fails(BODY, &[change(path)]), "{path}");
    }
}

#[test]
fn mixed_governance_and_desktop_changes_require_independent_evidence() {
    let docs = "cargo xtask docs check";
    let tools = "cargo xtask check tools";
    let tests = "cargo test -p xtask docs::";
    let desktop = "cargo test -p patina";
    let files = [
        change("docs/documentation.md"),
        change("apps/patina/src/main.rs"),
    ];
    assert!(body_fails(&validation(&[desktop]), &files));
    assert!(body_fails(&validation(&[docs, desktop]), &files));
    assert!(body_fails(&validation(&[tests, desktop]), &files));
    assert!(body_fails(&validation(&[tools]), &files));
    assert!(!body_fails(&validation(&[tools]), &files[..1]));
    assert!(body_fails(&validation(&[docs, tests]), &files));
    for unrelated in [
        "cargo test --locked -p xtask docs::",
        "cargo test -p xtask",
        "cargo test --locked -p xtask",
        "cargo test --package=xtask",
        "cargo test -p 'xtask'",
        "cargo test --workspace --bin xtask",
        "cargo test --workspace --bin=xtask",
        "cargo test --manifest-path apps/patina/Cargo.toml -p xtask",
        "cargo test --workspace docs::",
        "cargo test --manifest-path tools/xtask/Cargo.toml",
        "cargo test",
        "cargo test -- --package patina",
    ] {
        assert!(
            body_fails(&validation(&[docs, tests, unrelated]), &files),
            "{unrelated}"
        );
    }
    for suite in [
        "cargo test --workspace",
        "cargo test --locked --workspace",
        "cargo xtask check native",
    ] {
        assert!(!body_fails(&validation(&[docs, suite]), &files));
        assert!(body_fails(&validation(&[suite]), &files));
    }
    for filtered in [
        "cargo test --workspace --exclude xtask",
        "cargo test --workspace --lib",
        "cargo test --workspace one_case",
    ] {
        assert!(body_fails(&validation(&[docs, filtered]), &files));
    }
    for product in [
        desktop,
        "cargo test --locked --package patina",
        "cargo test --manifest-path apps/patina/Cargo.toml",
        "cargo test --workspace",
        "cargo xtask check native",
    ] {
        assert!(!body_fails(&validation(&[docs, tests, product]), &files));
        assert!(!body_fails(&validation(&[tools, product]), &files));
    }
    assert!(!body_fails(BODY, &files));
}

#[test]
fn focused_rust_tests_select_the_owner_before_the_harness_arguments() {
    let source = change("crates/activity/src/recording/storage.rs");
    let files = [source, change("apps/patina-cli/src/output.rs")];
    for wrong in [
        "cargo test -p patina-cli-protocol",
        "cargo test --manifest-path crates/storage/Cargo.toml",
        "cargo test --workspace --exclude patina-activity",
        "cargo test --workspace --exclude=patina-activity",
        "cargo test --workspace --bin patina-cli",
        "cargo test --workspace --test cli",
        "cargo test --manifest-path examples/remote-status-bridge-worker/Cargo.toml --workspace",
        "cargo test --manifest-path plugins/official/Cargo.toml --workspace",
        "cargo test -p patina-cli -- -p patina-activity",
        "cargo test -p patina-activity --no-run",
        "cargo test -p patina-activity -- --list",
        "cargo test -p xtask",
    ] {
        assert!(body_fails(&validation(&[wrong]), &files[..1]), "{wrong}");
    }
    for good in [
        "cargo test --manifest-path ./crates/activity/Cargo.toml",
        "cargo test --manifest-path crates/activity/Cargo.toml --workspace",
        "cargo test --workspace --test contracts",
        "cargo test -ppatina-activity",
        "cargo test --package='patina-activity'",
        "cargo test --workspace --exclude xtask",
    ] {
        assert!(!body_fails(&validation(&[good]), &files[..1]), "{good}");
    }
    assert!(body_fails(
        &validation(&["cargo test -p patina-activity"]),
        &files
    ));
    assert!(body_fails(
        &validation(&["cargo test --workspace --lib"]),
        &files[1..]
    ));
    assert!(!body_fails(
        &validation(&["cargo test --workspace --bin patina-cli"]),
        &files[1..]
    ));
    for commands in [
        vec!["cargo test -p patina-activity -p patina-cli"],
        vec![
            "cargo test -p patina-activity",
            "cargo test --package patina-cli",
        ],
        vec!["cargo test --workspace"],
    ] {
        assert!(!body_fails(&validation(&commands), &files));
    }
    let tools = [change("tools/xtask/src/check.rs")];
    assert!(body_fails(
        &validation(&["cargo test -p patina-cli"]),
        &tools
    ));
    assert!(!body_fails(&validation(&["cargo test -p xtask"]), &tools));
}

#[test]
fn documentation_tests_cannot_supply_vendored_code_evidence() {
    let files = [
        change("docs/ui.md"),
        change("vendor/gpui-pre-windows/src/smooth_scroll.rs"),
    ];
    let docs = "cargo xtask docs check";
    for unrelated in ["cargo test -p xtask docs::", "cargo test -p xtask"] {
        assert!(body_fails(&validation(&[docs, unrelated]), &files));
    }
    let vendor = "cargo test --manifest-path vendor/gpui-pre-windows/Cargo.toml";
    assert!(!body_fails(&validation(&[docs, vendor]), &files));
}

#[test]
fn focused_checks_must_cover_each_changed_area() {
    let tools = "cargo xtask check tools";
    let desktop = "cargo xtask check desktop";
    let native = "cargo xtask check native";
    let plugins = "cargo xtask check plugins";
    let api = "node --test --test-isolation=none services/plugin-api/test/*.test.ts";
    let web = "pnpm --dir extensions/web-sync run check";
    let template = include_str!("../../../../../.github/pull_request_template.md");
    let areas = [
        (tools, "tools/xtask/src/check.rs"),
        (desktop, "locales/en-US/tools.json"),
        (native, "apps/patina/src/main.rs"),
        (plugins, "plugins/official/focus/src/lib.rs"),
        (api, "services/plugin-api/src/accounts.ts"),
        (web, "extensions/web-sync/src/firefox/background.ts"),
    ];
    let commands = areas.map(|(command, _)| command);
    let files = areas.map(|(_, path)| change(path));
    assert!(!body_fails(&validation(&commands), &files));
    for (command, path) in areas {
        assert!(
            template.contains(&format!("- [ ] `{command}`")),
            "{command}"
        );
        assert!(
            !body_fails(&validation(&[command]), &[change(path)]),
            "{path}"
        );
        let others: Vec<_> = commands.into_iter().filter(|&s| s != command).collect();
        assert!(body_fails(&validation(&others), &files), "{command}");
    }
    for (command, path) in [
        (desktop, "examples/remote-status-bridge-worker/src/lib.rs"),
        (desktop, "Cargo.toml"),
        (plugins, "plugins/examples/counter/src/lib.rs"),
        (plugins, "crates/plugin-sdk/src/lib.rs"),
        (plugins, "crates/plugin-host/src/lib.rs"),
    ] {
        assert!(
            !body_fails(&validation(&[command]), &[change(path)]),
            "{path}"
        );
        assert!(body_fails(&validation(&[tools]), &[change(path)]), "{path}");
    }
    for (wrong, path) in [
        (desktop, "examples/other/src/lib.rs"),
        (desktop, "apps/patina/src/main.rs"),
        (plugins, "crates/plugin-sdk-copy/src/lib.rs"),
        (plugins, "apps/patina/src/plugin_account.rs"),
        (api, "services/plugin-api-copy/test/api.test.ts"),
        ("cargo test -p patina", "plugins/official/focus/src/lib.rs"),
    ] {
        assert!(body_fails(&validation(&[wrong]), &[change(path)]), "{path}");
    }
    let sandbox = change("services/plugin-api/test/accounts.test.ts");
    for wrong in [
        "cargo xtask check",
        "cargo test",
        plugins,
        "node --test",
        &format!("{api} --help"),
    ] {
        assert!(
            body_fails(&validation(&[wrong]), std::slice::from_ref(&sandbox)),
            "{wrong}"
        );
    }
    assert!(!body_fails(
        &validation(&[api, web]),
        &[sandbox, change(areas[5].1)]
    ));
    let mixed = [
        change("docs/documentation.md"),
        change("apps/patina/src/main.rs"),
        change("services/plugin-api/test/accounts.test.ts"),
        change("extensions/web-sync/src/firefox/background.ts"),
    ];
    let full = "cargo xtask check";
    assert!(body_fails(&validation(&[full, api]), &mixed));
    assert!(body_fails(&validation(&[full, web]), &mixed));
    assert!(!body_fails(&validation(&[full, api, web]), &mixed));
    assert!(!body_fails(&validation(&[tools, native, api, web]), &mixed));
}

#[test]
fn web_sync_validation_cannot_replace_desktop_or_documentation_checks() {
    let pnpm = "pnpm --dir extensions/web-sync run check";
    let web = "extensions/web-sync/src/firefox/background.ts";
    let desktop = "apps/patina/src/main.rs";
    let protocol = "docs/web-sync-protocol.md";
    let code = BODY.replace("cargo xtask check", pnpm);
    let docs = BODY.replace("cargo xtask check", "cargo xtask docs check");
    let both = BODY.replace("## Screenshots", &format!("- [x] `{pnpm}`\n## Screenshots"));
    assert!(!body_fails(&code, &[change(web)]));
    assert!(!body_fails(
        &code.replace(pnpm, "pnpm run check"),
        &[change(web)]
    ));
    assert!(body_fails(BODY, &[change(web)]));
    assert!(body_fails(&docs, &[change(web)]));
    for invalid in [
        "npm --prefix extensions/web-sync run check",
        "npm run check",
        "pnpm run check --help",
        "pnpm run check -- --help",
        "pnpm --dir extensions/web-sync run check -h",
        "pnpm --dir extensions/other run check",
    ] {
        assert!(
            body_fails(&code.replace(pnpm, invalid), &[change(web)]),
            "{invalid}"
        );
    }
    assert!(body_fails(&code, &[change(desktop)]));
    assert!(body_fails(&code, &[change(web), change(desktop)]));
    assert!(body_fails(BODY, &[change(web), change(desktop)]));
    assert!(!body_fails(&both, &[change(web), change(desktop)]));
    // The protocol guide has documentation evidence here. Candidate scope
    // independently selects the desktop and extension checks.
    assert!(!body_fails(&docs, &[change(protocol)]));
    assert!(body_fails(&code, &[change(web), change(protocol)]));
    let guidance = "extensions/web-sync/AGENTS.md";
    assert!(body_fails(&code, &[change(web), change(guidance)]));
    assert!(body_fails(
        &both.replace("cargo xtask check", "cargo xtask docs check"),
        &[change(web), change(guidance)]
    ));
    assert!(!body_fails(&both, &[change(web), change(guidance)]));
    assert!(!body_fails(
        &both.replace("cargo xtask check", "cargo xtask docs check"),
        &[change(web), change(protocol)]
    ));
    assert!(!body_fails(
        &docs,
        &[change("extensions/web-sync/PRIVACY.md")]
    ));
    assert!(body_fails(
        &docs,
        &[change("extensions/web-sync/AGENTS.md")]
    ));
    assert!(body_fails(
        &docs,
        &[change("extensions/web-sync/scripts/fake.md")]
    ));
    for path in [
        "extensions/web-sync/src/shared/ui/options.html",
        "extensions/web-sync/src/shared/ui/options.ts",
        "extensions/web-sync/src/shared/ui/popup.ts",
        "extensions/web-sync/src/chromium/popup.js",
    ] {
        let ui = code.replace(
            "cargo test -p patina-ui",
            "Browser test: tab through the popup",
        );
        assert!(!body_fails(&ui, &[change(path)]));
        assert!(body_fails(
            &ui.replace("[x] Screenshots", "[ ] Screenshots"),
            &[change(path)]
        ));
    }
}

#[test]
fn web_sync_exceptions_are_limited_to_owned_typescript_and_product_images() {
    let check = |path: &str| {
        let mut errors = vec![];
        rules(
            &[Change {
                status: b'A',
                ..change(path)
            }],
            &mut errors,
        );
        errors
    };
    for path in [
        "extensions/web-sync/locales/en-US/ui.ts",
        "extensions/web-sync/src/browser.d.ts",
        "extensions/web-sync/src/chromium/background.ts",
        "extensions/web-sync/src/firefox/background.ts",
        "extensions/web-sync/src/shared/background-status.ts",
        "extensions/web-sync/src/shared/runtime.d.ts",
        "extensions/web-sync/src/shared/ui/popup.ts",
        "extensions/web-sync/src/chromium/icons/icon-48.png",
        "extensions/web-sync/store-assets/source/screenshot-options-en-dark-960x600.png",
        "extensions/web-sync/store-assets/firefox-amo/screenshots/01-options-ready-en-US-1280x800.png",
        "extensions/web-sync/store-assets/edge-add-ons/extension-logo-300.png",
    ] {
        assert!(check(path).is_empty(), "{path}");
    }
    for path in [
        "extensions/web-sync/src/chromium/code.ts",
        "extensions/web-sync/src/firefox/background-extra.ts",
        "extensions/web-sync/src/shared-copy/ui/options.ts",
        "extensions/web-sync/src/unowned.d.ts",
        "extensions/other/src/firefox/background.ts",
        "extensions/web-sync/locales/style.css",
        "extensions/web-sync/locales/ui.tsx",
        "extensions/web-sync-copy/locales/a.ts",
        "extensions/web-sync/src/firefox/icons/review.png",
        "extensions/web-sync/store-assets/source/before-1280x800.png",
        "extensions/web-sync/store-assets/evidence.png",
        "extensions/web-sync/store-assets/firefox-amo/screenshots/01-test-1280x800.gif",
        "extensions/other/src/chromium/icons/icon-48.png",
    ] {
        assert!(!check(path).is_empty(), "{path}");
    }
    for path in [
        ".github/workflows/extension-release.yml",
        ".github/workflows/verify.yml",
        ".github/scripts/setup-web-sync-pnpm.ts",
        "pnpm-workspace.yaml",
        "tsconfig.json",
        "tools/typescript/package.json",
        "tools/typescript/pnpm-lock.yaml",
        "tools/typescript/tsconfig.json",
        ".github/scripts/tsconfig.json",
        "plugins/tsconfig.json",
        "services/plugin-api/tsconfig.json",
        "services/plugin-api/web/tsconfig.json",
        "extensions/.pnpmfile.cjs",
        "extensions/web-sync/package.json",
        "extensions/web-sync/package-lock.json",
        "extensions/web-sync/npm-shrinkwrap.json",
        "extensions/web-sync/pnpm-lock.yaml",
        "extensions/web-sync/pnpm-workspace.yaml",
        "extensions/web-sync/tsconfig.json",
        "extensions/web-sync/src/tsconfig.json",
        "extensions/web-sync/.pnpmfile.cjs",
        "extensions/web-sync/.pnpmfile.mjs",
        "extensions/web-sync/pnpmfile.js",
        "extensions/web-sync/.node-version",
        "extensions/web-sync/.npmrc",
        "extensions/web-sync/scripts/check-release-workflow.ts",
    ] {
        assert_eq!(
            check(path),
            [format!("quality-gate-modified: {path} is maintainer-owned")]
        );
    }
}

#[test]
fn plugin_typescript_belongs_to_the_service_and_its_tools() {
    for path in [
        "services/plugin-api/src/api.ts",
        "services/plugin-api/dev/server.ts",
        "services/plugin-api/test/browser.test.ts",
        "services/plugin-api/web/account.ts",
        "services/plugin-api/build.ts",
    ] {
        let mut errors = Vec::new();
        rules(&[change(path)], &mut errors);
        assert!(errors.is_empty(), "{path}: {errors:?}");
    }
    for path in [
        "services/plugin-api/public/account.ts",
        "services/plugin-api/dist/account.ts",
        "services/plugin-api-copy/src/api.ts",
        "plugins/unowned.ts",
    ] {
        assert!(!owned_typescript(path), "{path}");
    }
}

#[test]
fn workflows_release_helpers_and_secret_checks_require_maintainer_review() {
    for path in [
        ".github/workflows/verify.yml",
        ".github/workflows/pr-intake.yml",
        ".github/workflows/desktop-release.yml",
        ".github/workflows/extension-release.yml",
        ".github/workflows/plugin-release.yml",
        ".github/workflows/new-check.yml",
        ".github/scripts/plugin-release/candidate.ts",
        ".github/scripts/plugin-release/catalog.ts",
        ".github/scripts/plugin-release/channel.ts",
        ".github/scripts/plugin-release/r2.ts",
        ".github/scripts/plugin-release/zip.ts",
        ".github/scripts/plugin-release/r2.test.ts",
        ".github/scripts/check-secrets.ts",
        ".github/scripts/check-secrets.test.ts",
        "crates/plugin-host/src/bin/pack-tool.rs",
        "plugins/catalog.ts",
        "plugins/catalog.test.ts",
        "plugins/origin.txt",
    ] {
        for status in *b"AMD" {
            let mut errors = Vec::new();
            rules(
                &[Change {
                    status,
                    ..change(path)
                }],
                &mut errors,
            );
            assert_eq!(
                errors,
                [format!("quality-gate-modified: {path} is maintainer-owned")]
            );
        }
    }
    for path in [
        ".github/ISSUE_TEMPLATE/bug.yml",
        "plugins/catalog.json",
        "plugins/official/focus/src/lib.rs",
        "services/plugin-api/test/accounts.test.ts",
    ] {
        assert!(!governance(path), "{path}");
    }
}

#[test]
fn metadata_keeps_unusual_paths_and_fails_closed_on_malformed_counts() {
    let files = git::metadata(
        b"A\0docs/a\t.md\0M\0img\n.bin\0",
        b"1\t0\tdocs/a\t.md\0-\t-\timg\n.bin\0",
    )
    .unwrap();
    assert_eq!(files[0].path, "docs/a\t.md");
    assert!(files[1].binary);
    for counts in [
        b"1\t0\tname".as_slice(),
        b"-\t1\tname\0",
        b"01\t0\tname\0",
        b"1\t0\tother\0",
        b"1\t0\tname\x001\t0\tname\0",
    ] {
        assert!(git::metadata(b"M\0name\0", counts).is_err());
    }
    assert!(git::metadata(b"R100\0name\0", b"1\t0\tname\0").is_err());
}
#[test]
fn manual_size_ownership_and_design_rules_apply_to_new_workspace() {
    assert!(!generated("dist/manual.rs"));
    assert!(
        size(&[Change {
            add: 999,
            del: 2,
            ..change("crates/storage/x.rs")
        }])
        .is_err()
    );
    assert!(
        size(&[Change {
            add: 20000,
            ..change("Cargo.lock")
        }])
        .is_ok()
    );
    assert!(
        size(
            &(0..26)
                .map(|i| change(&format!("docs/{i}.md")))
                .collect::<Vec<_>>()
        )
        .is_err()
    );
    for (path, lines, rule) in [
        ("tools/xtask/src/check.rs", vec![], "quality-gate-modified"),
        (
            ".github/workflows/verify.yml",
            vec![],
            "quality-gate-modified",
        ),
        (
            "src/styles/shared/token.css",
            vec![],
            "retired-or-unowned-tree-path",
        ),
        ("docs/test.png", vec![], "repository-review-media-added"),
        (
            "apps/patina-ui/src/features/history/mod.rs",
            vec![".child(\"Close\")"],
            "hardcoded-ui-copy",
        ),
        (
            "apps/patina-ui/src/features/history/mod.rs",
            vec![".bg(rgb(0x123456))"],
            "hardcoded-visual-style",
        ),
        (
            "docs/text.md",
            vec!["\u{feff}hello"],
            "encoding-marker-added",
        ),
    ] {
        let mut errors = vec![];
        rules(
            &[Change {
                status: b'A',
                lines: lines.into_iter().map(str::to_owned).collect(),
                ..change(path)
            }],
            &mut errors,
        );
        assert!(errors.iter().any(|e| e.contains(rule)), "{path}")
    }
    let mut errors = vec![];
    rules(
        &[Change {
            status: b'A',
            ..change("apps/patina-ui/assets/about/icon.png")
        }],
        &mut errors,
    );
    assert!(errors.is_empty());
}
#[test]
fn only_reachable_focused_positive_tests_cover_each_risk() {
    let owner = "apps/patina".to_string();
    let mut files = BTreeMap::from([
        (
            "apps/patina/Cargo.toml".into(),
            "[package]\nname='patina'\nversion='1.0.0'".into(),
        ),
        (
            "apps/patina/src/lib.rs".into(),
            "#[cfg(test)] mod tests;".into(),
        ),
        (
            "apps/patina/src/tests.rs".into(),
            "#[test] fn existing() {}".into(),
        ),
        (
            "apps/patina/tests/pages.rs".into(),
            "#[path=\"pages/resident.rs\"] mod resident;".into(),
        ),
        (
            "apps/patina/tests/pages/resident.rs".into(),
            "#[test] fn checks_window() {}".into(),
        ),
        (
            "apps/patina/tests/pages/unused.rs".into(),
            "#[test] fn disconnected() {}".into(),
        ),
    ]);
    let graph = registration::registered(&files, std::slice::from_ref(&owner)).unwrap();
    assert!(graph.contains("apps/patina/src/tests.rs"));
    assert!(graph.contains("apps/patina/tests/pages/resident.rs"));
    assert!(!graph.contains("apps/patina/tests/pages/unused.rs"));
    let window = "apps/patina/src/window_process.rs";
    let resident = "apps/patina/tests/pages/resident.rs";
    let evaluate = |files: &[Change], tests: &BTreeSet<String>| {
        let mut errors = vec![];
        risk::check(files, tests, &mut errors);
        errors
    };
    assert!(!evaluate(&[change(window)], &graph).is_empty());
    assert!(evaluate(&[change(window), change(resident)], &graph).is_empty());
    assert!(
        !evaluate(
            &[
                change(window),
                Change {
                    add: 0,
                    del: 1,
                    ..change(resident)
                }
            ],
            &graph
        )
        .is_empty()
    );
    assert!(
        !evaluate(
            &[
                change("apps/patina-ui/src/windows/notice.rs"),
                change(resident)
            ],
            &graph
        )
        .is_empty()
    );
    assert!(
        !evaluate(
            &[
                change("apps/patina-ui/src/features/data/trend.rs"),
                change(resident)
            ],
            &graph
        )
        .is_empty()
    );
    let inline = Change {
        lines: vec!["#[test]".into()],
        ..change(window)
    };
    assert!(evaluate(&[inline], &BTreeSet::from([window.to_owned()])).is_empty());
    files
        .get_mut("apps/patina/Cargo.toml")
        .unwrap()
        .push_str("\nautotests=false");
    assert!(
        !registration::registered(&files, &[owner])
            .unwrap()
            .contains(resident)
    );
}
#[test]
fn workspace_and_test_manifest_changes_cannot_weaken_validation() {
    let old = "[workspace]\nmembers=['a','b']\nexclude=['out']\n";
    assert!(preserved_manifest(old, &old.replace("'b'", "'b','c'")).unwrap());
    assert!(!preserved_manifest(old, &old.replace("'a','b'", "'a'")).unwrap());
    assert!(!preserved_manifest(old, &old.replace("'out'", "'out','a'")).unwrap());
    let package =
        "[package]\nname='a'\nversion='1'\n[[test]]\nname='native'\npath='tests/native.rs'\n";
    for head in [
        package.replace("native.rs", "noop.rs"),
        format!("{package}test=false"),
        format!("{package}required-features=['disabled']"),
        package.replace("version=", "autotests=false\nversion="),
    ] {
        assert!(!preserved_manifest(package, &head).unwrap())
    }
}
#[test]
fn staged_exemptions_do_not_change_the_external_gate_or_file_limit() {
    let mut files = vec![
        Change {
            add: 1001,
            ..change("docs/guide.md")
        },
        Change {
            add: 1001,
            status: b'A',
            ..change("new.rs")
        },
        Change {
            add: 998,
            del: 2,
            ..change("existing.rs")
        },
    ];
    assert!(review_size(&files, Scope::Staged).is_ok());
    for file in &files[..2] {
        assert!(size(std::slice::from_ref(file)).is_err());
    }
    files[2].del += 1;
    assert!(review_size(&files, Scope::Staged).is_err());
    files[2].del -= 1;
    files.extend((0..22).map(|n| change(&format!("docs/{n}.md"))));
    assert!(review_size(&files, Scope::Staged).is_ok());
    files.push(change("cover.png"));
    assert!(review_size(&files, Scope::Staged).is_err());
}

#[test]
fn trusted_intake_reads_git_blobs_without_checking_out_or_executing_head() -> Result<()> {
    let root = tempfile::tempdir()?;
    let root = root.path();
    let git_cmd = |args: &[&str]| -> Result<String> {
        let out = Command::new("git")
            .current_dir(root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
        }
        Ok(String::from_utf8(out.stdout)?.trim().into())
    };
    git_cmd(&["init", "-q"])?;
    fs::create_dir_all(root.join("apps/patina/src"))?;
    fs::write(
        root.join("apps/patina/Cargo.toml"),
        "[package]\nname='patina'\nversion='1.0.0'\n",
    )?;
    fs::write(root.join("apps/patina/src/lib.rs"), "mod window_process;\n")?;
    fs::write(
        root.join("apps/patina/src/window_process.rs"),
        "fn open() {}\n",
    )?;
    git_cmd(&["add", "."])?;
    git_cmd(&["commit", "-qm", "base"])?;
    let base = git_cmd(&["rev-parse", "HEAD"])?;
    fs::write(
        root.join("apps/patina/src/window_process.rs"),
        "fn open()->bool{true}\n",
    )?;
    fs::create_dir_all(root.join("apps/patina/tests/pages"))?;
    fs::write(
        root.join("apps/patina/tests/pages/resident.rs"),
        "#[test] fn opens(){ assert!(true); }\n",
    )?;
    git_cmd(&["add", "."])?;
    git_cmd(&["commit", "-qm", "unregistered"])?;
    let bad = git_cmd(&["rev-parse", "HEAD"])?;
    fs::write(
        root.join("apps/patina/tests/pages.rs"),
        "#[path=\"pages/resident.rs\"] mod resident;\n",
    )?;
    git_cmd(&["add", "."])?;
    git_cmd(&["commit", "-qm", "registered"])?;
    let good = git_cmd(&["rev-parse", "HEAD"])?;
    git_cmd(&["checkout", "-q", &base])?;
    let args = |head: String| vec!["--base".to_owned(), base.clone(), "--head".into(), head];
    assert!(
        run(root, &args(bad))
            .unwrap_err()
            .to_string()
            .contains("risk-path-without-tests")
    );
    run(root, &args(good))?;
    assert!(!root.join("apps/patina/tests/pages.rs").exists());
    let path = root.join("apps/patina/src/lib.rs");
    fs::write(&path, "fn a() {}\n".repeat(1000))?;
    let check = || super::super::run(root, &["staged".to_owned()]);
    check()?;
    git_cmd(&["add", "apps/patina/src/lib.rs"])?;
    fs::write(&path, "mod window_process;\n")?;
    assert!(
        check()
            .unwrap_err()
            .to_string()
            .contains("1001 changed lines")
    );
    Ok(())
}

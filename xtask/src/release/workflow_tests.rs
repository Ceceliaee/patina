use std::{fs, path::Path};

fn workflow(name: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../.github/workflows/{name}.yml")),
    )
    .unwrap()
    .replace("\r\n", "\n")
}

#[test]
fn workflows_pin_reviewed_actions() {
    let reviewed = [
        "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7",
        "actions/setup-node@820762786026740c76f36085b0efc47a31fe5020 # v7",
        "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2",
        "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8.0.2",
        "actions/attest@1e69f48acb82d1966a394da916b4c1698aa569d6 # v4",
        "softprops/action-gh-release@88b783939ccdbabad21b9a37510aed7fad5f2e60 # v3.0.5",
    ];
    let uses =
        regex::Regex::new(r#"(?im)^[ \t]*(?:-[ \t]+)?["']?uses["']?[ \t]*:[ \t]*([^\n\r]*)"#)
            .unwrap();
    for sample in [
        "  - uses: example/tool@main",
        "    uses: example/tool@main",
        "    'uses': example/tool@main",
    ] {
        assert_eq!(&uses.captures(sample).unwrap()[1], "example/tool@main");
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows");
    for name in [
        "pr-intake",
        "verify",
        "release",
        "web-sync-release",
        "web-sync-packages",
    ] {
        assert!(
            uses.is_match(&workflow(name)),
            "{name}: expected pinned actions"
        );
    }
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("yml" | "yaml")
        ) {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        for found in uses.captures_iter(&source) {
            let action = found[1].trim_end();
            assert!(
                reviewed.contains(&action),
                "{}: review new action revision {action}",
                path.display()
            );
        }
    }
}

#[test]
fn windows_jobs_install_nsis_before_testing_or_signing() {
    let verify = workflow("verify");
    let acceptance = verify.split_once("\n  native-acceptance:\n").unwrap().1;
    let release = workflow("release");
    let build = release
        .split_once("\n  windows-build:\n")
        .unwrap()
        .1
        .split_once("\n  publish:\n")
        .unwrap()
        .0;
    for (job, commands) in [
        (
            acceptance,
            [
                "run: cargo xtask ci setup-nsis\n",
                "run: cargo xtask ci windows resources\n",
                "run: cargo xtask ci windows lifecycle\n",
            ],
        ),
        (
            build,
            [
                "cargo install --locked --path xtask",
                r#"run: '"$RUNNER_TEMP/patina-tools/bin/xtask.exe" ci setup-nsis'"#,
                "xtask.exe\" release package",
            ],
        ),
    ] {
        assert!(!job.contains("continue-on-error"));
        let mut tail = job;
        for cmd in commands {
            assert_eq!(job.matches(cmd).count(), 1, "{cmd}");
            tail = tail
                .split_once(cmd)
                .unwrap_or_else(|| panic!("out of order: {cmd}"))
                .1;
        }
    }
}

#[test]
fn web_sync_installs_only_from_an_isolated_cli_and_frozen_lock() {
    let bootstrap = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/scripts/setup-web-sync-pnpm.mjs"),
    )
    .unwrap();
    for required in [
        r#"mkdtempSync(join(RUNNER_TEMP, "web-sync-pnpm-"))"#,
        "execFileSync(process.execPath, [",
        r#"npm, "install", "--prefix", prefix, "--no-save", "--no-package-lock", "--ignore-scripts", "--no-audit", "--no-fund""#,
        "`@pnpm/exe.${target}@${version}`",
        r#"execFileSync(cli, ["--version"], { cwd: prefix, env,"#,
        "if (actual !== version) throw",
        r#"appendFileSync(GITHUB_PATH, `${bin}\n`)"#,
    ] {
        assert!(bootstrap.contains(required), "{required}");
    }
    let legacy = regex::Regex::new(
        r"(?m)\b(?:npm|npx)\b|package-lock\.json|^\s*cache(?:-dependency-path)?:",
    )
    .unwrap();
    let setup = concat!(
        "shell: bash\n",
        "        working-directory: ${{ runner.temp }}\n",
        "        run: node \"$GITHUB_WORKSPACE/.github/scripts/setup-web-sync-pnpm.mjs\"\n"
    );
    for name in ["verify", "web-sync-release", "web-sync-packages"] {
        let flow = workflow(name);
        let expected_install =
            (name != "web-sync-packages").then_some("run: pnpm install --frozen-lockfile");
        let valid = |source: &str| {
            let installs = source
                .lines()
                .filter(|line| line.contains("pnpm install"))
                .map(str::trim);
            !legacy.is_match(source)
                && source.matches(setup).count() == 1
                && source.matches("package-manager-cache: false").count()
                    == source.matches("uses: actions/setup-node@").count()
                && installs.eq(expected_install)
        };
        assert!(valid(&flow), "{name}");
        for (from, to) in [
            ("pnpm run ", "npm run "),
            (
                "package-manager-cache: false",
                "cache-dependency-path: extensions/web-sync/package-lock.json",
            ),
            ("pnpm install --frozen-lockfile", "npm ci"),
            ("pnpm install --frozen-lockfile", "pnpm install"),
            ("setup-web-sync-pnpm.mjs", "other.mjs"),
            (
                "working-directory: ${{ runner.temp }}",
                "working-directory: .",
            ),
        ] {
            if flow.contains(from) {
                assert!(!valid(&flow.replace(from, to)), "{name}: {to}");
            }
        }
    }
    let release = workflow("web-sync-release");
    let (build, publish) = release.split_once("\n  publish:\n").unwrap();
    assert!(!build.contains(": write") && !publish.contains("pnpm"));
    assert!(publish.contains(concat!(
        "run: node scripts/release-assets.ts verify dist-release ",
        "${{ needs.build.outputs.version }}\n"
    )));
    assert!(publish.contains(
        "\n          node scripts/release-assets.ts verify remote-verify \"$VERSION\"\n"
    ));
}

#[test]
fn web_sync_only_runs_after_intake_on_the_verified_checkout() {
    let verify = workflow("verify");
    let (candidate, rest) = verify.split_once("\n  tooling:\n").unwrap();
    let (tooling, native) = rest.split_once("\n  native-desktop:\n").unwrap();
    let manager = regex::Regex::new(r"\b(?:pnpm|npm|npx)\b").unwrap();
    for phase in [
        &workflow("pr-intake")[..],
        candidate,
        native,
        &workflow("release")[..],
    ] {
        assert!(!phase.contains("actions/setup-node@") && !manager.is_match(phase));
    }
    for required in [
        "github.event.workflow_run.conclusion == 'success'",
        "ref: ${{ github.workflow_sha }}",
        "fetch-depth: 0",
        "run: cargo xtask ci candidate",
        "base_sha: ${{ steps.verify.outputs.base_sha }}",
        "web_sync: ${{ steps.verify.outputs.web_sync }}",
    ] {
        assert!(candidate.contains(required), "{required}");
    }
    assert!(!verify.contains(": write") && !tooling.contains("continue-on-error"));
    let mut tail = tooling;
    for required in [
        "needs: candidate",
        "ref: ${{ needs.candidate.outputs.head_sha }}",
        "fetch-depth: 0",
        "persist-credentials: false",
        "Verified candidate HEAD mismatch",
        "cargo xtask check tools",
        "PR_BASE: ${{ needs.candidate.outputs.base_sha }}",
        "PUSH_BASE: ${{ github.event.before }}",
        "base=\"$PUSH_BASE\"",
        "git merge-base \"$PR_BASE\" HEAD",
        "cargo xtask docs check --archives --base \"$base\"",
        "cargo xtask audit",
        "uses: actions/setup-node@",
        "node-version-file: extensions/web-sync/.node-version",
        "package-manager-cache: false",
        "working-directory: ${{ runner.temp }}",
        ".github/scripts/setup-web-sync-pnpm.mjs",
        "run: pnpm install --frozen-lockfile\n",
        "run: pnpm run check\n",
    ] {
        tail = tail
            .split_once(required)
            .unwrap_or_else(|| panic!("{required}"))
            .1;
    }
    for step in tooling.split("\n      - name: ") {
        if step.contains("actions/setup-node@") || manager.is_match(step) {
            assert!(step.contains("if: needs.candidate.outputs.web_sync == 'true'"));
        }
        if step.contains("run: pnpm ") {
            assert!(step.contains("working-directory: extensions/web-sync"));
        }
    }
}

#[test]
fn web_sync_package_comparison_is_read_only_and_bound_to_one_main_attempt() {
    let flow = workflow("web-sync-packages");
    for forbidden in [
        "pull_request",
        "workflow_run",
        ": write",
        "secrets.",
        "continue-on-error",
        "extension:firefox:sign",
        "dist-release",
    ] {
        assert!(!flow.contains(forbidden), "{forbidden}");
    }
    let mut tail = flow.as_str();
    for required in [
        "branches: [main]",
        "paths:",
        "\"extensions/web-sync/**\"",
        "\".github/scripts/setup-web-sync-pnpm.mjs\"",
        "workflow_dispatch:",
        "permissions:\n  contents: read",
        "if: github.repository == 'Ceceliaee/patina' && github.ref == 'refs/heads/main'",
        "os: [ubuntu-latest, windows-latest]",
        "ref: ${{ github.sha }}",
        "persist-credentials: false",
        "node-version-file: extensions/web-sync/.node-version",
        "package-manager-cache: false",
        "working-directory: ${{ runner.temp }}",
        ".github/scripts/setup-web-sync-pnpm.mjs",
        "working-directory: extensions/web-sync",
        "pnpm_config_verify_deps_before_run: 'false'",
        "(git rev-parse HEAD) -cne $env:GITHUB_SHA",
        "if (Test-Path node_modules)",
        "$pnpm = pnpm --version",
        "\n          pnpm run check:toolchain\n",
        "node scripts/i18n/generate.ts --write",
        "\n          pnpm run i18n:generate\n",
        "node scripts/i18n/generate.ts",
        "\n          pnpm run check:package-determinism\n",
        "if (git status --porcelain)",
        "if (Test-Path node_modules)",
        "\"pnpm $pnpm\"",
        "import {buildGeneratedOutputs} from \"./scripts/runtime.ts\"",
        "Get-FileHash -LiteralPath $file -Algorithm SHA256",
        "Get-FileHash -LiteralPath $file -Algorithm SHA256",
        "Get-FileHash -InputStream $stream -Algorithm SHA256",
        "name: web-sync-${{ runner.os }}-${{ github.run_attempt }}",
        "path: extensions/web-sync/dist/web-sync.sha256",
        "if-no-files-found: error",
        "needs: package",
        "pattern: web-sync-*-${{ github.run_attempt }}",
        "web-sync-Linux-$GITHUB_RUN_ATTEMPT/web-sync.sha256",
        "web-sync-Windows-$GITHUB_RUN_ATTEMPT/web-sync.sha256",
        "diff -u \"$linux\" \"$windows\"",
    ] {
        tail = tail
            .split_once(required)
            .unwrap_or_else(|| panic!("{required}"))
            .1;
    }
}

#[test]
fn release_tag_namespaces_are_disjoint() {
    for (name, prefix) in [("release", "v"), ("web-sync-release", "web-sync-v")] {
        let source = workflow(name);
        let tags = source.split_once("\n    tags:\n").unwrap().1;
        let filters: Vec<_> = tags
            .lines()
            .take_while(|l| l.starts_with("      "))
            .collect();
        assert!(!filters.is_empty());
        for filter in filters {
            assert!(
                filter.starts_with(&format!("      - \"{prefix}[0-9]")),
                "{filter}"
            );
        }
    }
}

#[test]
fn release_jobs_publish_only_verified_immutable_assets() {
    let flow = workflow("release");
    let (before, after) = flow.split_once("\n  publish:\n").unwrap();
    let (publish, mirror) = after.split_once("\n  r2:\n").unwrap();
    for phrase in [
        "ref: refs/heads/main",
        "persist-credentials: false",
        "cargo xtask release resolve",
        "needs: [resolve, prepare]",
        "target: x86_64-pc-windows-msvc",
        "runner: windows-11-arm",
        "target: aarch64-pc-windows-msvc",
        "name: native-bundle-",
        "cargo install --locked --path xtask",
        "--signing-key-env SIGNING_PRIVATE_KEY",
        "--password-env SIGNING_PASSWORD",
        "permissions:\n  contents: read",
        "group: publish-release-",
        "cancel-in-progress: false",
    ] {
        assert!(before.contains(phrase), "{phrase}");
    }
    assert!(!before.contains("contents: write") && !before.contains("id-token: write"));
    let (_, prepare_and_build) = before.split_once("\n  prepare:\n").unwrap();
    let (mut prepare, _) = prepare_and_build
        .split_once("\n  windows-build:\n")
        .unwrap();
    for phase in [
        "needs: resolve",
        "ref: \x24{{ needs.resolve.outputs.commit }}",
        "cargo xtask release validate-version-files",
        "cargo xtask release write-release-notes",
        "name: release-notes",
        "path: dist-release/release-notes.md",
    ] {
        prepare = prepare.split_once(phase).unwrap().1;
    }
    for phrase in [
        "needs: [resolve, prepare, windows-build]",
        "contents: write",
        "id-token: write",
        "attestations: write",
        "artifact-metadata: write",
        "overwrite_files: false",
    ] {
        assert!(publish.contains(phrase), "{phrase}");
    }
    let mut tail = publish;
    for phase in [
        "cargo xtask release prepare",
        "cargo xtask release verify",
        "subject-path: dist-release/Patina_",
        "_x64-setup.exe",
        "subject-path: dist-release/Patina_",
        "_arm64-setup.exe",
        "name: Upload release assets",
        "uses: softprops/action-gh-release@",
        "cargo xtask release readback",
    ] {
        tail = tail.split_once(phase).unwrap().1;
    }
    let public_files = publish
        .split_once("          files: |\n")
        .unwrap()
        .1
        .lines()
        .take_while(|l| l.starts_with("            "))
        .map(str::trim)
        .collect::<Vec<_>>();
    assert_eq!(
        public_files,
        [
            "dist-release/Patina_\x24{{ needs.resolve.outputs.version }}_x64-setup.exe",
            "dist-release/Patina_\x24{{ needs.resolve.outputs.version }}_arm64-setup.exe",
            "dist-release/SHA256SUMS.txt",
            "dist-release/latest.json"
        ]
    );
    for phrase in [
        "needs: [resolve, publish]",
        "group: patina-updater-mirror",
        "cancel-in-progress: false",
        "cargo xtask release sync-mirror",
    ] {
        assert!(mirror.contains(phrase), "{phrase}");
    }
    for id in super::gate::JOBS {
        assert!(
            workflow("verify").contains(
                id.replace("(x64)", "(\x24{{ matrix.arch }})")
                    .replace("(arm64)", "(\x24{{ matrix.arch }})")
                    .as_str()
            ),
            "{id}"
        );
    }
}

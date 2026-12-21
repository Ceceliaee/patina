use crate::repository_root;
use std::fs;

fn workflow(name: &str) -> String {
    fs::read_to_string(repository_root().join(format!(".github/workflows/{name}.yml")))
        .unwrap()
        .replace("\r\n", "\n")
}

fn job<'a>(workflow: &'a str, id: &str) -> &'a str {
    let (_, rest) = workflow
        .split_once(&format!("\n  {id}:\n"))
        .unwrap_or_else(|| panic!("Missing job {id}"));
    let boundary = regex::Regex::new(r"(?m)^  [a-z][a-z0-9-]*:\n").unwrap();
    boundary.split(rest).next().unwrap()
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
    let dir = repository_root().join(".github/workflows");
    let workflows = [
        ("pr-intake", "PR Intake"),
        ("verify", "Verify"),
        ("desktop-release", "Desktop Release"),
        ("plugin-release", "Plugin Release"),
        ("extension-release", "Web Sync Release"),
    ];
    for (name, title) in workflows {
        let flow = workflow(name);
        assert!(flow.starts_with(&format!("name: {title}\n")));
        assert!(uses.is_match(&flow), "{name}: expected pinned actions");
    }
    let mut count = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("yml" | "yaml")
        ) {
            continue;
        }
        count += 1;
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
    assert_eq!(count, workflows.len());
}

#[test]
fn windows_jobs_install_nsis_before_testing_or_signing() {
    let verify = workflow("verify");
    let acceptance = job(&verify, "windows");
    let release = workflow("desktop-release");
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
                "cargo install --locked --path tools/xtask",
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
    let bootstrap =
        fs::read_to_string(repository_root().join(".github/scripts/setup-web-sync-pnpm.ts"))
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
        "        run: node \"$GITHUB_WORKSPACE/.github/scripts/setup-web-sync-pnpm.ts\"\n"
    );
    let verify = workflow("verify");
    let release = workflow("extension-release");
    for (name, flow) in [
        ("web-sync", job(&verify, "web-sync")),
        ("extension-release", release.as_str()),
        ("packages", job(&verify, "packages")),
    ] {
        let expected_install =
            (name != "packages").then_some("run: pnpm install --frozen-lockfile");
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
        assert!(valid(flow), "{name}");
        for (from, to) in [
            ("pnpm run ", "npm run "),
            (
                "package-manager-cache: false",
                "cache-dependency-path: extensions/web-sync/package-lock.json",
            ),
            ("pnpm install --frozen-lockfile", "npm ci"),
            ("pnpm install --frozen-lockfile", "pnpm install"),
            ("setup-web-sync-pnpm.ts", "other.ts"),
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
fn verification_uses_one_trusted_candidate_and_read_only_product_jobs() {
    let verify = workflow("verify");
    let candidate = job(&verify, "candidate");
    let tooling = job(&verify, "tooling");
    assert!(verify.contains("permissions:\n  contents: read\n\njobs:"));
    assert!(verify.contains("workflow_run:\n    workflows:\n      - PR Intake\n"));
    assert!(verify.contains("options: [pr, packages]\n        default: pr\n"));
    let pr_number = verify.split_once("\n      pr_number:\n").unwrap().1;
    assert!(
        pr_number
            .split_once("\n\n")
            .unwrap()
            .0
            .contains("required: false")
    );
    let secret_context = regex::Regex::new(r"(?i)\$\{\{[^}]*\bsecrets\b").unwrap();
    assert!(!verify.contains("workflow_call:") && !secret_context.is_match(&verify));
    for required in [
        "github.event.workflow_run.conclusion == 'success'",
        "github.event.workflow_run.event == 'pull_request'",
        "github.event_name == 'workflow_dispatch' && inputs.mode == 'pr'",
        "ref: ${{ github.workflow_sha }}",
        "fetch-depth: 0",
        "run: cargo xtask ci candidate",
        "head_sha: ${{ steps.verify.outputs.head_sha }}",
        "base_sha: ${{ steps.verify.outputs.base_sha }}",
    ] {
        assert!(candidate.contains(required), "{required}");
    }
    for product in ["plugin", "extension"] {
        assert!(candidate.contains(&format!(
            "name: Require desktop and {product} compatibility\n        if: steps.verify.outputs.{product}_link != 'false'"
        )));
    }
    assert!(!verify.contains(": write") && !verify.contains("continue-on-error"));
    for source in [
        candidate,
        &workflow("pr-intake"),
        &workflow("desktop-release"),
    ] {
        assert!(!source.contains("pnpm ") && !source.contains("plugins/catalog.ts"));
    }
    assert!(!tooling.contains("plugins/catalog.ts"));
    let mut tail = tooling;
    for required in [
        "needs: candidate",
        "ref: ${{ needs.candidate.outputs.head_sha }}",
        "fetch-depth: 0",
        "persist-credentials: false",
        "Verified candidate HEAD mismatch",
        "cargo xtask check tools",
        "node-version: 24.24.0\n",
        "node .github/scripts/check-secrets.ts --all",
        "node --test --test-isolation=none .github/scripts/check-secrets.test.ts",
        ".github/scripts/setup-web-sync-pnpm.ts",
        "git ls-files -- ':(icase)*.js' ':(icase)*.mjs' ':(icase)*.cjs' ':(icase)*.jsx'",
        "pnpm --dir tools/typescript install --frozen-lockfile --ignore-scripts",
        "pnpm --dir tools/typescript run check:types",
        "PR_BASE: ${{ needs.candidate.outputs.base_sha }}",
        "PUSH_BASE: ${{ github.event.before }}",
        "base=\"$PUSH_BASE\"",
        "git merge-base \"$PR_BASE\" HEAD",
        "cargo xtask docs check --archives --base \"$base\"",
        "cargo xtask audit",
    ] {
        tail = tail
            .split_once(required)
            .unwrap_or_else(|| panic!("{required}"))
            .1;
    }
    for (id, product) in [
        ("desktop-tools", "desktop"),
        ("windows", "desktop"),
        ("plugins", "plugin"),
        ("api", "plugin"),
        ("web-sync", "extension"),
    ] {
        let flow = job(&verify, id);
        assert!(candidate.contains(&format!(
            "{product}: ${{{{ steps.verify.outputs.{product} }}}}"
        )));
        assert!(flow.contains(&format!(
            "needs: candidate\n    if: needs.candidate.outputs.{product} == 'true'\n"
        )));
        for forbidden in ["github.token", "permissions:", "secrets:"] {
            assert!(!flow.contains(forbidden), "{id}: {forbidden}");
        }
        for required in [
            "ref: ${{ needs.candidate.outputs.head_sha }}",
            "allow-unsafe-pr-checkout: ${{ github.event_name == 'workflow_run' && needs.candidate.result == 'success' }}",
            "persist-credentials: false",
            "VERIFIED_HEAD_SHA: ${{ needs.candidate.outputs.head_sha }}",
            "Verified candidate HEAD mismatch",
        ] {
            assert_eq!(flow.matches(required).count(), 1, "{id}: {required}");
        }
    }
}

#[test]
fn windows_matrix_runs_both_suites_on_each_native_architecture() {
    let verify = workflow("verify");
    let windows = job(&verify, "windows");
    assert!(windows.contains(concat!(
        "runs-on: ${{ matrix.runner }}\n",
        "    strategy:\n      fail-fast: false\n      matrix:\n",
        "        suite: [Headless, E2E]\n        arch: [x64, arm64]\n",
        "        include:\n",
        "          - arch: x64\n            runner: windows-latest\n            target: x86_64-pc-windows-msvc\n",
        "          - arch: arm64\n            runner: windows-11-arm\n            target: aarch64-pc-windows-msvc\n",
    )));
    assert!(windows.contains("rustup set default-host ${{ matrix.target }}"));
    assert!(!verify.contains("max-parallel:") && !verify.contains("exclude:"));
    assert_eq!(windows.matches("if: matrix.suite").count(), 5);
    for (suite, command) in [
        ("Headless", "cargo xtask check native"),
        (
            "Headless",
            "cargo test --locked -p patina --features distribution --lib plugin_account::tests",
        ),
        ("E2E", "cargo xtask ci setup-nsis"),
        ("E2E", "cargo xtask ci windows resources"),
        ("E2E", "cargo xtask ci windows lifecycle"),
    ] {
        let step = windows
            .split("\n      - name: ")
            .find(|s| s.contains(command))
            .unwrap();
        assert!(
            step.contains(&format!("\n        if: matrix.suite == '{suite}'\n")),
            "{command}"
        );
    }
    assert!(windows.contains("PATINA_PLUGIN_API_ORIGIN: https://plugins.example.invalid"));
    assert!(
        windows.contains("if ($LASTEXITCODE -ne 0) { throw \"Native workspace checks failed\" }")
    );
}

#[test]
fn product_checks_cover_their_own_toolchains() {
    let verify = workflow("verify");
    assert!(job(&verify, "desktop-tools").contains("run: cargo xtask check desktop"));
    let plugin = job(&verify, "plugins");
    let api = job(&verify, "api");
    for forbidden in [
        "node-version-file",
        "extensions/web-sync",
        "PATINA_PLUGIN_SIGNING_KEY",
        "R2_ACCESS_KEY_ID",
        "--official",
        "\n        if:",
    ] {
        assert!(
            !plugin.contains(forbidden) && !api.contains(forbidden),
            "{forbidden}"
        );
    }
    assert!(api.contains("node-version: 24.24.0\n          package-manager-cache: false"));
    assert!(
        api.contains("run: node --test --test-isolation=none services/plugin-api/test/*.test.ts\n")
    );
    let mut tail = plugin;
    for required in [
        "Verified candidate HEAD mismatch",
        "node-version: 24.24.0\n",
        "package-manager-cache: false",
        "node plugins/catalog.ts\n",
        "node --test --test-isolation=none plugins/*.test.ts\n",
        "node --test --test-isolation=none .github/scripts/plugin-release/*.test.ts\n",
        "cargo xtask check plugins",
        "pack-tool",
        r#"node .github/scripts/plugin-release/compiled.ts --check-entry "$1" "$2""#,
        r#"./target/debug/pack-tool "$1" "$2" "$workspace/plugin.zip" "$workspace/key""#,
    ] {
        tail = tail
            .split_once(required)
            .unwrap_or_else(|| panic!("{required}"))
            .1;
    }

    let mut tail = job(&verify, "web-sync");
    for required in [
        "Verified candidate HEAD mismatch",
        "node-version-file: extensions/web-sync/.node-version",
        "package-manager-cache: false",
        "working-directory: ${{ runner.temp }}",
        ".github/scripts/setup-web-sync-pnpm.ts",
        "working-directory: extensions/web-sync\n        run: pnpm install --frozen-lockfile\n",
        "working-directory: extensions/web-sync\n        run: pnpm run check\n",
    ] {
        tail = tail
            .split_once(required)
            .unwrap_or_else(|| panic!("{required}"))
            .1;
    }
    let release = workflow("extension-release");
    let (gate, build) = release.split_once("\n  build:\n").unwrap();
    for required in [
        "actions: read",
        "ref: refs/heads/main",
        "persist-credentials: false",
        "git merge-base --is-ancestor",
        "cargo xtask release verify-commit extension \"$GITHUB_SHA\"",
    ] {
        assert!(gate.contains(required), "{required}");
    }
    assert!(build.contains("needs: gate"));
}

#[test]
fn web_sync_package_comparison_is_read_only_and_bound_to_one_main_attempt() {
    let verify = workflow("verify");
    let (_, flow) = verify.split_once("\n  packages:\n").unwrap();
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
    let mut tail = flow;
    for required in [
        "needs: candidate",
        "if: >-\n      ${{ !cancelled() &&",
        "github.repository == 'Ceceliaee/patina' && github.ref == 'refs/heads/main' && github.event.deleted != true",
        "github.event_name == 'push' && needs.candidate.result == 'success' && needs.candidate.outputs.extension == 'true'",
        "github.event_name == 'workflow_dispatch' && inputs.mode == 'packages' && needs.candidate.result == 'skipped'",
        "fail-fast: false",
        "- os: Linux\n            runner: ubuntu-latest",
        "- os: Windows\n            runner: windows-latest",
        "runs-on: ${{ matrix.runner }}",
        "ref: ${{ github.sha }}",
        "persist-credentials: false",
        "node-version-file: extensions/web-sync/.node-version",
        "package-manager-cache: false",
        "working-directory: ${{ runner.temp }}",
        ".github/scripts/setup-web-sync-pnpm.ts",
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
        "$generated = node scripts/i18n/generate.ts --list",
        "Get-FileHash -LiteralPath $file -Algorithm SHA256",
        "Get-FileHash -LiteralPath $file -Algorithm SHA256",
        "Get-FileHash -InputStream $stream -Algorithm SHA256",
        "name: web-sync-${{ runner.os }}-${{ github.run_attempt }}",
        "path: extensions/web-sync/dist/web-sync.sha256",
        "if-no-files-found: error",
        "needs: packages\n    if: ${{ !cancelled() && needs.packages.result == 'success' }}",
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
    for (name, prefix) in [
        ("desktop-release", "v"),
        ("extension-release", "web-sync-v"),
    ] {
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
    let plugins = workflow("plugin-release");
    let tags = plugins.split_once("\n    tags:\n").unwrap().1;
    let filters: Vec<_> = tags
        .lines()
        .take_while(|l| l.starts_with("      "))
        .collect();
    assert_eq!(filters, [r#"      - "plugin-*-v[0-9]+.[0-9]+.[0-9]+""#]);
}

#[test]
fn plugin_releases_publish_only_to_r2_from_verified_inputs() {
    let flow = workflow("plugin-release");
    for forbidden in [
        ": write",
        "gh release",
        "/releases/",
        "plugin-channel",
        "delete-object",
        "latest.json",
        "crates/updater/config.json",
        "updater.json",
        "R2_PUBLIC_BASE_URL",
        "continue-on-error",
        "upload-artifact",
        "download-artifact",
        "retention-days:",
        "actions/cache",
        "git checkout",
        "git switch",
    ] {
        assert!(!flow.contains(forbidden), "{forbidden}");
    }
    let (prepare, rest) = flow
        .split_once("      - name: Run the R2 operation")
        .unwrap();
    let (publish, cleanup) = rest
        .split_once("      - name: Remove the local plugin files")
        .unwrap();
    let (before_sign, rest) = prepare
        .split_once("      - name: Sign, pack and verify the official ZIP")
        .unwrap();
    let (sign, after_sign) = rest
        .split_once("      - name: Record the signed ZIP digest")
        .unwrap();
    for block in [before_sign, after_sign, cleanup] {
        assert!(!block.contains("secrets."));
    }
    assert_eq!(sign.matches("secrets.").count(), 1);
    assert_eq!(flow.matches("secrets.PATINA_PLUGIN_SIGNING_KEY").count(), 1);
    assert!(sign.contains("if: github.event_name == 'push'"));
    for forbidden in ["GH_TOKEN", "github.token", "cargo ", "node ", "docker "] {
        assert!(!sign.contains(forbidden), "{forbidden}");
    }
    assert!(!publish.contains("GH_TOKEN") && !publish.contains("github.token"));
    assert_eq!(flow.matches("actions/checkout@").count(), 1);
    assert_eq!(
        prepare.matches("if: github.event_name == 'push'").count(),
        7
    );
    let mut tail = prepare;
    for required in [
        "options: [verify, withdraw, initialize]",
        "default: verify",
        "jobs:\n  r2:",
        "github.repository == 'Ceceliaee/patina'",
        "github.event_name == 'push' && github.event.created && !github.event.deleted && !github.event.forced",
        "github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main'",
        "contents: read",
        "actions: read",
        "ref: ${{ github.event_name == 'push' && 'refs/heads/main' || github.sha }}",
        "persist-credentials: false",
        "node-version: 24.24.0\n          package-manager-cache: false",
        "git merge-base --is-ancestor",
        r#"release verify-commit plugin "$commit""#,
        "COMMIT: ${{ steps.source.outputs.commit }}",
        "node --test --test-isolation=none .github/scripts/plugin-release/*.test.ts",
        "node plugins/catalog.ts",
        "git show HEAD:plugins/catalog.json",
        r#"git archive "$COMMIT" -- plugins/official plugins/catalog.json crates/plugin-sdk | tar -x -C "$RUNNER_TEMP/tagged""#,
        "working-directory: ${{ runner.temp }}/tagged",
        r#"run: node "$GITHUB_WORKSPACE/.github/scripts/plugin-release/candidate.ts""#,
        "docker run --rm",
        "--cap-drop=ALL --security-opt=no-new-privileges",
        r#"src=$RUNNER_TEMP/tagged,dst=/src,readonly"#,
        r#"src=$(rustc --print sysroot),dst=/rust,readonly"#,
        "buildpack-deps:bookworm@sha256:",
        r#"cargo build --locked --manifest-path plugins/official/Cargo.toml --package "patina-$NAME""#,
        "--lib --target wasm32-unknown-unknown --release --target-dir /build",
        "--message-format=json-render-diagnostics",
        "node .github/scripts/plugin-release/compiled.ts",
        "cargo build --locked -p patina-plugin-host --bin pack-tool",
        "PATINA_PLUGIN_SIGNING_KEY: ${{ secrets.PATINA_PLUGIN_SIGNING_KEY }}",
        r#"exec ./target/debug/pack-tool --official "$RUNNER_TEMP/tagged/$DIRECTORY/manifest.json""#,
        r#""$RUNNER_TEMP/incoming/plugin.wasm" "$RUNNER_TEMP/incoming/patina.$NAME.zip""#,
        r#"asset="$RUNNER_TEMP/incoming/patina.$NAME.zip""#,
        r#"sha256sum "$asset""#,
        "COMMIT: ${{ steps.source.outputs.commit }}",
        "SHA256: ${{ steps.pack.outputs.sha256 }}",
        r#"cp plugins/origin.txt "$RUNNER_TEMP/origin.txt""#,
        r#"if [[ "$GITHUB_EVENT_NAME" == push ]]; then"#,
        r#"echo "$SHA256  $RUNNER_TEMP/incoming/patina.$name.zip" | sha256sum --check --strict"#,
        r#"test "$(gh api "$repo/commits/refs/tags/$tag" --jq .sha)" = "$COMMIT""#,
        "contents/plugins/catalog.json?ref=main",
        r#"> "$RUNNER_TEMP/main-catalog.json""#,
        r#"[[ "$MANUAL_OPERATION" =~ ^(verify|withdraw|initialize)$ ]]"#,
    ] {
        tail = tail
            .split_once(required)
            .unwrap_or_else(|| panic!("{required}"))
            .1;
    }
    for required in [
        "working-directory: ${{ runner.temp }}",
        "OPERATION: ${{ github.event_name == 'push' && 'publish' || inputs.operation }}",
        "TARGET_TAG: ${{ github.event_name == 'push' && github.ref_name || inputs.release_tag }}",
        "ENTRY: ${{ steps.plugin.outputs.entry }}",
        "SHA256: ${{ steps.pack.outputs.sha256 }}",
        "AWS_ACCESS_KEY_ID: ${{ secrets.R2_ACCESS_KEY_ID }}",
        "AWS_SECRET_ACCESS_KEY: ${{ secrets.R2_SECRET_ACCESS_KEY }}",
        "R2_ACCOUNT_ID: ${{ secrets.R2_ACCOUNT_ID }}",
        "R2_BUCKET: ${{ secrets.R2_BUCKET }}",
        r#"run: node "$GITHUB_WORKSPACE/.github/scripts/plugin-release/r2.ts""#,
    ] {
        assert!(publish.contains(required), "{required}");
    }
    assert!(cleanup.contains("if: always() && steps.plugin.outcome == 'success'"));
    assert!(cleanup.contains(r#"rm -f -- "$RUNNER_TEMP/incoming/patina.$NAME.zip""#));
    let dir = repository_root().join(".github/scripts/plugin-release");
    for module in ["candidate", "catalog", "compiled", "channel", "r2", "zip"] {
        let content = fs::read_to_string(dir.join(format!("{module}.ts"))).unwrap();
        for forbidden in [
            "delete-object",
            "plugin-channel",
            "github.com/",
            "gh release",
        ] {
            assert!(!content.contains(forbidden), "{module}: {forbidden}");
        }
    }
}

#[test]
fn release_jobs_publish_only_verified_immutable_assets() {
    let flow = workflow("desktop-release");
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
        "cargo install --locked --path tools/xtask",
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
    assert!(!mirror.contains("R2_PUBLIC_BASE_URL"));
}

#[test]
fn release_job_names_match_the_full_verify_run() {
    use super::gate::Product;

    let verify = workflow("verify");
    let name = |id: &str| {
        job(&verify, id)
            .lines()
            .next()
            .unwrap()
            .strip_prefix("    name: ")
            .unwrap()
    };
    assert_eq!(name("candidate"), "Verify commit");
    assert_eq!(name("tooling"), "Repo checks");
    let mut desktop = vec![name("desktop-tools").to_owned()];
    for suite in ["Headless", "E2E"] {
        for arch in ["x64", "arm64"] {
            desktop.push(
                name("windows")
                    .replace("${{ matrix.suite }}", suite)
                    .replace("${{ matrix.arch }}", arch),
            );
        }
    }
    assert_eq!(desktop.as_slice(), Product::Desktop.jobs());
    assert_eq!([name("plugins"), name("api")], Product::Plugin.jobs());
    let mut extension = vec![name("web-sync").to_owned()];
    for os in ["Linux", "Windows"] {
        extension.push(name("packages").replace("${{ matrix.os }}", os));
    }
    extension.push(name("compare").to_owned());
    assert_eq!(extension.as_slice(), Product::Extension.jobs());
    // Nine job definitions expand to thirteen runs through the Windows and packaging matrices.
    assert_eq!(verify.matches("\n    name: ").count(), 9);
    assert_eq!(verify.matches("\n      matrix:\n").count(), 2);
}

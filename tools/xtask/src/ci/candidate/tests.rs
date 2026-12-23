use super::*;
use serde_json::json;

const BASE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn repo() -> Value {
    json!({"id":1,"full_name":"owner/project","default_branch":"main"})
}
fn fork() -> Value {
    json!({"id":2,"full_name":"fork/project"})
}
fn pr() -> Value {
    json!({"number":4,"id":12,"state":"open","draft":false,"body":"draft text","base":{"repo":repo(),"ref":"main","sha":BASE},"head":{"repo":fork(),"ref":"feature","sha":HEAD}})
}
fn run_event() -> Value {
    json!({"repository":repo(),"workflow_run":{"id":123,"run_attempt":1,"workflow_id":7,"repository":repo(),"head_repository":fork(),"head_branch":"feature","path":".github/workflows/pr-intake.yml","event":"pull_request","status":"completed","conclusion":"success","pull_requests":[]}})
}
fn ctx(event: &str) -> Context<'_> {
    Context {
        event,
        repo: serde_json::from_value(repo()).unwrap(),
        default: "main",
        workflow: "owner/project/.github/workflows/verify.yml@refs/heads/main",
        sha: HEAD,
    }
}

#[test]
fn push_matches_exact_default_branch_and_commit() {
    let context = ctx("push");
    let mut event =
        json!({"repository":repo(),"ref":"refs/heads/main","after":HEAD,"deleted":false});
    assert_eq!(resolve(&context, &event, |_| panic!()).unwrap().head, HEAD);
    for (key, value) in [
        ("after", json!(BASE)),
        ("ref", json!("refs/heads/fork")),
        ("deleted", json!(true)),
        ("repository", fork()),
    ] {
        let mut invalid = event.clone();
        invalid[key] = value;
        assert!(resolve(&context, &invalid, |_| panic!()).is_err());
    }
    event["ref"] = json!("refs/heads/main");
    let mut untrusted = ctx("push");
    untrusted.workflow = "owner/project/.github/workflows/verify.yml@refs/heads/feature";
    assert!(resolve(&untrusted, &event, |_| panic!()).is_err());
}

#[test]
fn dispatch_snapshots_body_and_rejects_malformed_id_or_pr() {
    let mut event = json!({"repository":repo(),"inputs":{"pr_number":"4"}});
    let verified = resolve(&ctx("workflow_dispatch"), &event, |_| Ok(pr())).unwrap();
    assert_eq!(verified.pull.unwrap().body, "draft text");
    for (k, v) in [
        ("state", json!("closed")),
        ("draft", json!(true)),
        ("number", json!(5)),
        ("body", json!({})),
        ("head", json!({"sha":HEAD,"ref":"feature","repo":null})),
        ("base", json!({"repo":fork(),"ref":"main","sha":BASE})),
    ] {
        let mut bad = pr();
        bad[k] = v;
        assert!(resolve(&ctx("workflow_dispatch"), &event, |_| Ok(bad.clone())).is_err());
    }
    for n in [
        "0",
        "04",
        "-4",
        "4.5",
        "9007199254740992",
        "9999999999999999999999999",
    ] {
        event["inputs"]["pr_number"] = json!(n);
        assert!(resolve(&ctx("workflow_dispatch"), &event, |_| panic!()).is_err());
    }
}

fn resolve_run(
    event: &Value,
    upstream: Value,
    matches: Value,
    snapshot: Value,
) -> Result<Candidate> {
    resolve(&ctx("workflow_run"), event, |url| {
        if url.ends_with("/actions/runs/123") {
            Ok(upstream.clone())
        } else if url.contains("/pulls?") {
            assert!(url.contains("head=fork%3Afeature"));
            Ok(matches.clone())
        } else {
            assert!(url.ends_with("/pulls/4"));
            Ok(snapshot.clone())
        }
    })
}

#[test]
fn fork_lookup_requires_exact_run_source_and_unique_result() {
    let event = run_event();
    let upstream = event["workflow_run"].clone();
    assert_eq!(
        resolve_run(&event, upstream.clone(), json!([pr()]), pr())
            .unwrap()
            .head,
        HEAD
    );
    for items in [json!([]), json!([pr(), pr()]), json!(vec![pr(); 100])] {
        assert!(resolve_run(&event, upstream.clone(), items, pr()).is_err());
    }
    for (k, v) in [
        ("run_attempt", json!(2)),
        ("workflow_id", json!(10)),
        ("head_repository", repo()),
        ("conclusion", json!("failure")),
        ("path", json!("other")),
        ("head_branch", json!("other")),
    ] {
        let mut bad = upstream.clone();
        bad[k] = v;
        assert!(resolve_run(&event, bad, json!([pr()]), pr()).is_err());
    }
    let mut changed = pr();
    changed["head"]["ref"] = json!("other");
    assert!(resolve_run(&event, upstream, json!([pr()]), changed).is_err());
}

#[test]
fn associated_pull_request_must_match_both_snapshots() {
    let mut event = run_event();
    event["workflow_run"]["pull_requests"] = json!([pr()]);
    let upstream = event["workflow_run"].clone();
    assert!(resolve_run(&event, upstream.clone(), Value::Null, pr()).is_ok());
    let mut changed = upstream.clone();
    changed["pull_requests"][0]["id"] = json!(888);
    assert!(resolve_run(&event, changed, Value::Null, pr()).is_err());
    let mut changed = pr();
    changed["head"]["repo"] = repo();
    assert!(resolve_run(&event, upstream, Value::Null, changed).is_err());
}

fn checks(scope: scope::Scope) -> Vec<&'static str> {
    scope
        .outputs()
        .into_iter()
        .filter(|&(_, run)| run)
        .map(|(name, _)| name)
        .collect()
}

const ALL: [&str; 5] = [
    "desktop",
    "plugin",
    "extension",
    "plugin_link",
    "extension_link",
];
const PLUGIN_LINK: [&str; 3] = ["desktop", "plugin", "plugin_link"];
const EXTENSION_LINK: [&str; 3] = ["desktop", "extension", "extension_link"];

#[test]
fn product_paths_distinguish_shared_contracts_and_independent_changes() {
    let cases: &[(&[&str], &[&str])] = &[
        (
            &["desktop"],
            &[
                "apps/patina-ui/src/features/history/usage.rs",
                "crates/quietpro/src/controls/tooltip.rs",
                "locales/zh-CN/history.json",
                ".github/workflows/desktop-release.yml",
                "tools/xtask/src/desktop.rs",
                "tools/xtask/src/ci/nsis.rs",
                "tools/xtask/src/ci/windows.rs",
                "tools/xtask/src/i18n/catalog.rs",
                "CHANGELOG.md",
            ],
        ),
        (
            &["plugin"],
            &[
                "plugins/official/focus/src/lib.rs",
                "plugins/official/reminders/locales/en-US.json",
                "plugins/catalog.json",
                "plugins/official/focus/README.zh-CN.md",
                ".github/workflows/plugin-release.yml",
                ".github/scripts/plugin-release/compiled.ts",
                "services/plugin-api/test/accounts.test.ts",
                "services/plugin-api/web/account.ts",
                "services/plugin-api/build.ts",
            ],
        ),
        (
            &["extension"],
            &[
                "extensions/web-sync/src/shared/ui/popup.ts",
                "extensions/web-sync/docs/release.md",
                ".github/scripts/setup-web-sync-pnpm.ts",
                ".github/workflows/extension-release.yml",
            ],
        ),
        (
            &PLUGIN_LINK,
            &[
                "plugins/origin.txt",
                "plugins/official/reminders/manifest.json",
                "crates/plugin-sdk/src/lib.rs",
                "crates/plugin-host/src/package.rs",
                "apps/patina/src/tool_service/official.rs",
                "apps/patina-ui/src/features/tools/store/market.rs",
                "crates/desktop-protocol/src/tools.rs",
                "services/plugin-api/src/api.ts",
                "services/plugin-api/src/index.ts",
                "services/plugin-api/src/common.ts",
                "services/plugin-api/src/codes.ts",
                "services/plugin-api/src/types.ts",
            ],
        ),
        (
            &EXTENSION_LINK,
            &[
                "docs/web-sync-protocol.md",
                "extensions/web-sync/src/browser.d.ts",
                "extensions/web-sync/src/chromium/background.ts",
                "extensions/web-sync/src/firefox/background.ts",
                "extensions/web-sync/src/shared/background-status.ts",
                "extensions/web-sync/src/shared/ui/options.ts",
                "crates/activity-model/src/settings.rs",
                "crates/activity-model/src/web_activity.rs",
                "crates/activity/src/platform/web_activity_bridge.rs",
                "crates/activity/src/platform/web_activity_request.rs",
                "crates/activity/src/engine/web_activity/mod.rs",
            ],
        ),
        (
            &ALL,
            &[
                "new-product/config.json",
                "extensions/web-sync-copy/package.json",
                ".gitattributes",
                ".github/workflows/verify.yml",
                ".github/workflows/pr-intake.yml",
                ".github/workflows/new-check.yml",
                "tools/xtask/src/ci/candidate/scope.rs",
                "tools/xtask/src/release/gate.rs",
            ],
        ),
        (
            &[],
            &[
                "docs/quality.md",
                "CONTRIBUTING.md",
                "README.zh-CN.md",
                "plugins/README.md",
                "plugins/README.zh-CN.md",
                "services/plugin-api/README.md",
                "plugins/examples/counter/README.md",
                "extensions/web-sync/docs/development.md",
                ".agents/skills/patina-cli/SKILL.md",
                ".agents/skills/patina-cli/evals/evals.json",
                "skills/patina-cli/SKILL.md",
                "skills/patina-cli/references/reports.md",
            ],
        ),
    ];
    for &(expected, paths) in cases {
        for path in paths {
            let mut scope = scope::Scope::default();
            scope.include(path, || false);
            assert_eq!(checks(scope), expected, "{path}");
        }
    }
}

#[test]
fn market_guides_do_not_override_code_or_shared_protocol_scope() {
    let mut scope = scope::Scope::default();
    scope.include("plugins/official/focus/src/lib.rs", || false);
    scope.include("plugins/README.zh-CN.md", || false);
    assert_eq!(checks(scope), ["plugin"]);

    let mut scope = scope::Scope::default();
    scope.include("plugins/README.md", || false);
    scope.include("docs/web-sync-protocol.md", || false);
    assert_eq!(checks(scope), EXTENSION_LINK);
}

#[test]
fn scope_follows_the_entire_push_and_the_pr_merge_base() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let git = |args: &[&str]| {
        let bytes = output(Command::new("git").current_dir(root).args(args)).unwrap();
        String::from_utf8(bytes).unwrap().trim().to_owned()
    };
    git(&["init", "-q"]);
    let commit = |path: &str, contents: &str| {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
        git(&["add", "--", path]);
        git(&[
            "-c",
            "user.name=fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "fixture",
        ]);
        Candidate {
            head: git(&["rev-parse", "HEAD"]),
            pull: None,
        }
    };
    let changed = |before: &Candidate, after: &Candidate| {
        checks(scope::detect(root, after, Some(&before.head)))
    };
    let base = commit("README.md", "fixture");
    let desktop = commit("apps/patina-ui/button.rs", "fixture");
    assert_eq!(changed(&base, &desktop), ["desktop"]);
    let zero = "0".repeat(40);
    for before in [None, Some("bad"), Some(HEAD), Some(zero.as_str())] {
        assert_eq!(checks(scope::detect(root, &desktop, before)), ALL);
    }
    assert_eq!(changed(&desktop, &desktop), ALL);
    let extension = commit("extensions/web-sync/src/shared/ui/popup.ts", "fixture");
    let plugin = commit("plugins/official/focus/src/lib.rs", "fixture");
    assert_eq!(changed(&base, &plugin), ["desktop", "plugin", "extension"]);
    assert_eq!(changed(&desktop, &plugin), ["plugin", "extension"]);
    let mut mixed = commit("docs/web-sync-protocol.md", "fixture");
    assert_eq!(changed(&plugin, &mixed), EXTENSION_LINK);
    mixed.pull = Some(Pull {
        number: 4,
        base: extension.head,
        body: String::new(),
    });
    assert_eq!(
        changed(&mixed, &mixed),
        ["desktop", "plugin", "extension", "extension_link"]
    );
    // A PR started before the protocol change must not inherit it from main.
    mixed.pull.as_mut().unwrap().base = mixed.head;
    mixed.head = plugin.head;
    assert!(changed(&desktop, &mixed).is_empty());

    // Moving a file out of a product still verifies the product that lost it.
    git(&["mv", "apps/patina-ui/button.rs", "moved.md"]);
    let moved = commit("moved.md", "fixture");
    let old_tip = Candidate {
        head: mixed.pull.unwrap().base,
        pull: None,
    };
    assert_eq!(changed(&old_tip, &moved), ["desktop"]);

    let manifest = "plugins/official/focus/manifest.json";
    let v1 = commit(manifest, r#"{"version":"1.0.0","api":7}"#);
    let v2 = commit(manifest, r#"{"version":"2.0.0","api":7}"#);
    let v3 = commit(manifest, r#"{"version":"3.0.0","api":8}"#);
    let broken = commit(manifest, r#"{"version":"bad","api":8}"#);
    assert_eq!(changed(&moved, &v1), PLUGIN_LINK);
    assert_eq!(changed(&v1, &v2), ["plugin"]);
    assert_eq!(changed(&v1, &v3), PLUGIN_LINK);
    assert_eq!(changed(&v3, &broken), PLUGIN_LINK);

    let root_manifest = |version: &str| {
        commit(
            "Cargo.toml",
            &format!("[workspace.package]\nversion = '{version}'"),
        )
    };
    let lock = |version: &str, sdk: &str| {
        commit(
            "Cargo.lock",
            &format!(
                "[[package]]\nname='patina'\nversion='{version}'\n[[package]]\nname='patina-plugin-sdk'\nversion='{sdk}'"
            ),
        )
    };
    root_manifest("1.0.0");
    let initial = lock("1.0.0", "0.1.0");
    root_manifest("1.1.0");
    let bump = lock("1.1.0", "0.1.0");
    let sdk = lock("1.1.0", "0.2.0");
    assert_eq!(changed(&initial, &bump), ["desktop"]);
    assert_eq!(changed(&bump, &sdk), PLUGIN_LINK);
}

#[test]
fn moved_checkout_cannot_publish_push() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for argv in [
        &["init", "-q"][..],
        &[
            "-c",
            "user.name=fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "fixture",
        ],
    ] {
        assert!(
            Command::new("git")
                .current_dir(root)
                .args(argv)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    assert!(
        verify(
            root,
            &Candidate {
                head: HEAD.into(),
                pull: None
            },
            "owner/project"
        )
        .is_err()
    );
    let oid = String::from_utf8(
        output(
            Command::new("git")
                .current_dir(root)
                .args(["rev-parse", "HEAD"]),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        verify(
            root,
            &Candidate {
                head: oid.trim().into(),
                pull: None
            },
            "owner/project"
        )
        .is_ok()
    );
}

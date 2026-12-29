//! Run each native filter separately so a renamed or skipped test fails CI.
use super::{Result, nsis};
use crate::desktop;
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
};

fn test(package: &str, features: &str, target: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO"));
    cmd.args(["test", "--locked", "-p", package]);
    if !features.is_empty() {
        cmd.args(["--features", features]);
    }
    if target == "--lib" {
        cmd.arg("--lib");
    } else {
        cmd.args(["--test", target]);
    }
    cmd
}

fn ignored(mut cmd: Command, name: &str) -> Command {
    cmd.args([name, "--", "--ignored", "--exact", "--test-threads=1"]);
    cmd
}

fn resources() -> Vec<Command> {
    let gpui = || test("gpui-pre-windows", "", "--lib");
    let mut tests = Vec::new();
    for module in ["smooth_scroll::tests", "direct_manipulation::tests"] {
        let mut cmd = gpui();
        cmd.arg(module);
        tests.push(cmd);
    }
    for case in [
        "directx_atlas::tests::first_pages_fit_the_tile_and_later_pages_use_the_full_size",
        "directx_atlas::tests::test_remove_deallocates_tile_space_for_reuse",
    ] {
        let mut cmd = gpui();
        cmd.args([case, "--", "--exact", "--test-threads=1"]);
        tests.push(cmd);
    }
    tests.push(ignored(
        test("patina", "native-tests", "resources"),
        "idle_metadata_workers_release_resources_and_serve_the_first_new_request",
    ));
    tests
}

fn login() -> Command {
    ignored(
        test("patina", "distribution,native-tests", "pages"),
        "resident::fresh_profile_requires_login_opt_in_and_respects_opt_out",
    )
}

fn lifecycle() -> Vec<Command> {
    let native = |target, name| ignored(test("patina", "native-tests", target), name);
    let mut tests = vec![
        native("cli", "paired_cli_lifecycle"),
        native("cli", "resources::shell_entry"),
        native("cli", "resources::cli_resident_resources"),
        native("--lib", "cli::registration::isolated_registry_round_trip"),
    ];
    for case in [
        "services::settings_services",
        "page_header_layout",
        "classification_draft_survives_system_close_and_discard_keeps_recording",
        "tools::plugin_switcher_and_reminder_preferences_keep_keyboard_selections",
        "tools::mini_opens_the_selected_tool_and_keeps_dirty_settings",
        "tools::in_window_reminder_uses_the_selected_delivery",
        "tools::separate_reminder_survives_window_release",
        "resident::settings_compensate_and_reopen",
        "resident::equivalent_default_login_entries",
    ] {
        tests.push(native("pages", case));
    }
    tests.push(native(
        "--lib",
        "login::interrupted_cleanup_preserves_both_commands_and_can_retry",
    ));
    tests.push(native("today", "mini::top_dock_pin_keyboard_and_reopen"));
    let mut all = test("patina", "native-tests", "lifecycle");
    all.args(["--", "--ignored", "--test-threads=1"]);
    tests.push(all);
    tests.push(ignored(
        test("patina", "ci-update-acceptance", "updater"),
        "native_update_download_confirmation_and_navigation",
    ));
    tests.push(ignored(
        test("patina-updater", "native-tests", "installer"),
        "native_install_upgrade_shutdown_and_uninstall",
    ));
    tests
}

fn handoff(bin: &Path) -> Command {
    let mut cmd = ignored(
        test("patina-updater", "native-tests", "installer"),
        "handoff::published_profile_copy_survives_install_upgrade_and_uninstall",
    );
    cmd.env("PATINA_TEST_RELEASE_BIN_DIR", bin)
        .env("PATINA_TEST_CLI_PROFILE_MARKER", "1");
    cmd
}

pub(super) fn run(root: &Path, suite: &str) -> Result<()> {
    match suite {
        "resources" => {
            for mut test in resources() {
                check(test.current_dir(root))?;
            }
        }
        "lifecycle" => {
            crate::check::plugin_fixtures(root)?;
            let compiler = nsis::compiler()?;
            let run = |mut test: Command| {
                check(
                    test.current_dir(root)
                        .env("PATINA_TEST_MAKENSIS", &compiler),
                )
            };
            run(login())?;
            // Replace the distribution build with the matching development host and CLI.
            let pair = desktop::build(desktop::command(root))?;
            let bin = pair.desktop.parent().ok_or("Missing desktop directory")?;
            if pair.cli.parent() != Some(bin) {
                return Err("Desktop and CLI were built in different directories".into());
            }
            for test in lifecycle() {
                run(test)?;
            }
            run(handoff(bin))?;
        }
        _ => return Err("Usage: cargo xtask ci windows <resources|lifecycle>".into()),
    }
    Ok(())
}

fn check(cmd: &mut Command) -> Result<()> {
    let exact = cmd.get_args().any(|arg| arg == "--exact");
    eprintln!("{cmd:?}");
    let mut child = cmd.stdout(Stdio::piped()).spawn()?;
    let output = BufReader::new(child.stdout.take().unwrap());
    let summary = check_output(output, exact);
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("Native test failed ({status}): {cmd:?}").into());
    }
    summary
}

fn check_output(output: impl BufRead, exact: bool) -> Result<()> {
    let mut counts = Vec::new();
    for line in output.lines() {
        let line = line?;
        println!("{line}");
        if let Some((count, _)) = line
            .strip_prefix("test result: ok. ")
            .and_then(|s| s.split_once(" passed; 0 failed;"))
        {
            counts.push(count.parse::<usize>()?);
        }
    }
    match counts.as_slice() {
        [1] => Ok(()),
        [n] if *n > 1 && !exact => Ok(()),
        _ => Err(format!("Unexpected native test pass counts: {counts:?} (exact: {exact})").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_one_success_summary_with_actual_matches() {
        let single = "running 1 test\r\ntest result: ok. 1 passed; 0 failed; 2 filtered out\r\n";
        let multiple = "test result: ok. 3 passed; 0 failed; 0 ignored\n";
        assert!(check_output(single.as_bytes(), true).is_ok());
        assert!(check_output(multiple.as_bytes(), false).is_ok());
        assert!(check_output(multiple.as_bytes(), true).is_err());
        for output in [
            "running 1 test\n",
            "test result: ok. 0 passed; 0 failed; 1 ignored",
            "test result: FAILED. 1 passed; 1 failed;",
            "test result: ok. 1 passed; 1 failed;",
            &single.repeat(2),
        ] {
            for exact in [true, false] {
                assert!(check_output(output.as_bytes(), exact).is_err(), "{output}");
            }
        }
    }

    #[test]
    fn native_filters_and_handoff_environment_are_scoped() {
        let mut tests = resources();
        tests.push(login());
        tests.extend(lifecycle());
        tests.push(handoff(Path::new("custom/debug")));
        let mut groups = Vec::new();
        let mut names = std::collections::HashSet::new();
        for test in &tests {
            let args: Vec<_> = test.get_args().map(|arg| arg.to_str().unwrap()).collect();
            println!("cargo {}", args.join(" "));
            assert!(args.starts_with(&["test", "--locked", "-p"]));
            if let Some(i) = args.iter().position(|arg| *arg == "--") {
                assert_eq!(args.last(), Some(&"--test-threads=1"));
                if args.contains(&"--exact") {
                    assert!(names.insert(args[i - 1]));
                } else {
                    groups.push(args[i - 1]);
                }
            } else {
                groups.push(args.last().copied().unwrap());
            }
            let handoff = args.iter().any(|name| name.starts_with("handoff::"));
            assert_eq!(test.get_envs().count(), if handoff { 2 } else { 0 });
        }
        assert_eq!(
            groups,
            [
                "smooth_scroll::tests",
                "direct_manipulation::tests",
                "lifecycle"
            ]
        );
        assert_eq!(names.len(), 22);
    }
}

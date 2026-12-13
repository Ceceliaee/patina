use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_patina-cli"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn offline_help_version_and_bad_input() {
    for args in [
        &["help"][..],
        &["classify", "preview", "--help"],
        &["activity", "timeline", "--help"],
    ] {
        let result = run(args);
        assert!(result.status.success(), "{:?}", result);
        assert!(String::from_utf8(result.stdout).unwrap().contains("patina"));
    }
    let result = run(&["version", "--json"]);
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(value["data"]["version"], env!("CARGO_PKG_VERSION"));
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("分类 方案.json");
    std::fs::write(&file, b"{").unwrap();
    for args in [
        &[
            "classify",
            "preview",
            "--file",
            file.to_str().unwrap(),
            "--json",
        ][..],
        &["activity", "summary", "--limit", "0", "--json"],
        &["classify", "apply", "--json"],
    ] {
        let result = run(args);
        assert_eq!(result.status.code(), Some(2));
        let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(value["error"], "invalid_input");
    }
    let result = run(&[
        "tracking",
        "status",
        "--json",
        "--profile-parent",
        dir.path().to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(3));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

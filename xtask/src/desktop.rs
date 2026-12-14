use std::{
    env,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) struct DesktopBuild {
    pub desktop: PathBuf,
    pub cli: PathBuf,
}

// The preview and the installer must select the same two binaries, even when
// Cargo uses a custom target directory or reports one of them as fresh.
pub(crate) fn command(root: &Path) -> Command {
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo.current_dir(root).args([
        "build",
        "--locked",
        "--message-format=json-render-diagnostics",
        "-p",
        "patina",
        "--bin",
        "patina",
        "-p",
        "patina-cli",
        "--bin",
        "patina-cli",
    ]);
    cargo
}

pub(crate) fn build(mut command: Command) -> io::Result<DesktopBuild> {
    let mut cargo = command.stdout(Stdio::piped()).spawn()?;
    let binaries = artifacts(BufReader::new(cargo.stdout.take().unwrap()));
    let status = cargo.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "Cargo build failed with {status}"
        )));
    }
    binaries
}

fn artifacts(output: impl BufRead) -> io::Result<DesktopBuild> {
    let mut desktop = None;
    let mut cli = None;
    for line in output.lines() {
        let message: serde_json::Value = serde_json::from_str(&line?)?;
        if message["reason"] == "compiler-artifact"
            && let Some(path) = message["executable"].as_str()
        {
            match message["target"]["name"].as_str() {
                Some("patina") => desktop = Some(PathBuf::from(path)),
                Some("patina-cli") => cli = Some(PathBuf::from(path)),
                _ => {}
            }
        }
    }
    Ok(DesktopBuild {
        desktop: desktop.ok_or_else(|| io::Error::other("Missing desktop executable"))?,
        cli: cli.ok_or_else(|| io::Error::other("Missing CLI executable"))?,
    })
}

#[test]
fn cargo_must_report_both_executables_in_this_build() {
    let desktop = r#"{"reason":"compiler-artifact","target":{"name":"patina"},"executable":"custom/patina.exe","fresh":true}"#;
    let cli = r#"{"reason":"compiler-artifact","target":{"name":"patina-cli"},"executable":"custom/patina-cli.exe"}"#;
    for partial in [desktop, cli] {
        assert!(artifacts(partial.as_bytes()).is_err());
    }
    let pair = artifacts(format!("{cli}\n{desktop}").as_bytes()).unwrap();
    assert_eq!(pair.desktop, Path::new("custom/patina.exe"));
    assert_eq!(pair.cli, Path::new("custom/patina-cli.exe"));
}

use super::{STOP, develop, watch::WATCHED_DIRECTORIES};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

fn wait_for(path: &Path) -> io::Result<()> {
    let start = Instant::now();
    while !path.exists() {
        if start.elapsed() > Duration::from_secs(30) {
            return Err(io::Error::other(format!(
                "Timed out waiting for {}",
                path.display()
            )));
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn fixture_package(root: &Path, name: &str, main: &str) -> io::Result<()> {
    let package = root.join("apps").join(name);
    fs::create_dir_all(package.join("src/bin"))?;
    fs::write(
        package.join("Cargo.toml"),
        format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'"),
    )?;
    fs::write(package.join("src/main.rs"), main)?;
    fs::write(package.join("version"), "one")?;
    fs::write(
        package.join(format!("src/bin/unrelated-{name}.rs")),
        r#"compile_error!("preview must build only the desktop and CLI executables");"#,
    )?;
    fs::write(
        package.join("build.rs"),
        r#"
fn main() {
    println!("cargo:rerun-if-changed=version");
    let version = std::fs::read_to_string("version").unwrap();
    if version.starts_with("broken") {
        let name = env!("CARGO_PKG_NAME");
        std::fs::write(format!("../../profile/{version}-{name}"), "").unwrap();
        panic!("invalid version fixture");
    }
    println!("cargo:rustc-env=VERSION={version}");
}
"#,
    )
}

fn running_pair(profile: &Path, pair: &str) -> io::Result<PathBuf> {
    let ready = profile.join(format!("ready-{pair}"));
    wait_for(&ready)?;
    Ok(PathBuf::from(fs::read_to_string(ready)?))
}

#[test]
fn failed_build_keeps_preview_until_fixed_save() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path();
    for &(path, _) in WATCHED_DIRECTORIES {
        fs::create_dir_all(root.join(path))?;
    }
    // Keep the fixture's synchronization files outside the watched source trees.
    let profile = root.join("profile");
    fs::create_dir(&profile)?;
    fs::write(
        root.join("patina.ps1"),
        include_bytes!("../../../patina.ps1"),
    )?;
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver='3'\nmembers=['apps/*']",
    )?;
    fixture_package(
        root,
        "patina-cli",
        r#"
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    assert_eq!(args[0], "--profile-parent");
    assert_eq!(args[1], std::env::var_os("PATINA_PROFILE_PARENT").unwrap());
    assert_eq!(args[2..], ["tracking", "status", "--json"]);
    println!("{}", env!("VERSION"));
}
"#,
    )?;
    fixture_package(
        root,
        "patina",
        r#"
use std::{env, fs, io::{self, Read}, path::PathBuf, process::Command};
fn main() {
    let profile = PathBuf::from(env::var_os("PATINA_PROFILE_PARENT").unwrap());
    let executable = env::current_exe().unwrap();
    assert_eq!(executable.file_name().unwrap(), "patina.exe");
    let bin = executable.parent().unwrap();
    assert_eq!(fs::read_dir(bin).unwrap().count(), 2);
    assert!(bin.join("patina.com").is_file());
    let cli = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(profile.parent().unwrap().join("patina.ps1"))
        .args(["tracking", "status", "--json"])
        .output().unwrap();
    assert!(cli.status.success(), "{}", String::from_utf8_lossy(&cli.stderr));
    let pair = format!("{}-{}", env!("VERSION"), std::str::from_utf8(&cli.stdout).unwrap().trim());
    match pair.as_str() {
        "one-one" => {}
        "one-two" => assert!(profile.join("closed-one-one").exists()),
        "two-two" => assert!(profile.join("closed-one-two").exists()),
        _ => panic!("unexpected host/CLI pair {pair}"),
    }
    let pending = profile.join("pending");
    fs::write(&pending, bin.to_str().unwrap()).unwrap();
    fs::rename(pending, profile.join(format!("ready-{pair}"))).unwrap();
    if pair != "two-two" {
        io::stdin().read_to_end(&mut Vec::new()).unwrap();
        fs::write(profile.join(format!("closed-{pair}")), "").unwrap();
    }
}
"#,
    )?;
    let status = std::process::Command::new(env!("CARGO"))
        .args(["generate-lockfile", "--offline"])
        .current_dir(root)
        .status()?;
    assert!(status.success());
    let staged = thread::scope(|scope| {
        let runner = scope.spawn(|| develop(root, &profile, &["--today".into()]));
        let verify = (|| {
            let mut staged = Vec::new();
            for (package, pair) in [("patina-cli", "one-one"), ("patina", "one-two")] {
                let bin = running_pair(&profile, pair)?;
                let version = root.join("apps").join(package).join("version");
                // The second attempt proves the launcher has already handled the first failure.
                for invalid in ["broken", "broken-again"] {
                    fs::write(&version, invalid)?;
                    wait_for(&profile.join(format!("{invalid}-{package}")))?;
                }
                if profile.join(format!("closed-{pair}")).exists()
                    || !bin.join("patina.exe").is_file()
                    || !bin.join("patina.com").is_file()
                {
                    return Err(io::Error::other(format!(
                        "failed {package} build lost {pair}"
                    )));
                }
                fs::write(&version, "two")?;
                staged.push(bin);
            }
            staged.push(running_pair(&profile, "two-two")?);
            Ok(staged)
        })();
        if verify.is_err() {
            STOP.store(true, Ordering::Relaxed);
        }
        let result = runner.join().unwrap();
        STOP.store(false, Ordering::Relaxed);
        result.and(verify)
    })?;
    assert!(staged.windows(2).all(|pair| pair[0] != pair[1]));
    assert!(staged.iter().all(|dir| !dir.parent().unwrap().exists()));
    Ok(())
}

use super::{STOP, cli, develop, watch::WATCHED_DIRECTORIES};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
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

fn running_pair(root: &Path, index: usize, pair: &str) -> io::Result<PathBuf> {
    let profile = root.join("profile");
    let ready = profile.join(format!("ready-{index}"));
    wait_for(&ready)?;
    let ready = fs::read_to_string(ready)?;
    let (desktop, bin) = ready.split_once('\n').unwrap();
    let args = ["tracking", "status", "--json"].into_iter().map(Into::into);
    let output = cli::command(root, args)?
        .env("EXPECTED_PROFILE", &profile)
        .output()?;
    let version = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || format!("{desktop}-{}", version.trim()) != pair {
        return Err(io::Error::other(format!(
            "expected {pair}, got {desktop} and {output:?}"
        )));
    }
    Ok(PathBuf::from(bin))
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
    assert_eq!(args[1], std::env::var_os("EXPECTED_PROFILE").unwrap());
    if args[2..] == ["classify", "preview", "--file", "-"] {
        std::io::copy(&mut std::io::stdin(), &mut std::io::stdout()).unwrap();
        std::process::exit(7);
    }
    assert_eq!(args[2..], ["tracking", "status", "--json"]);
    println!("{}", env!("VERSION"));
}
"#,
    )?;
    fixture_package(
        root,
        "patina",
        r#"
use std::{env, fs, io::{self, Read}, path::PathBuf};
fn main() {
    let profile = PathBuf::from(env::var_os("PATINA_PROFILE_PARENT").unwrap());
    let executable = env::current_exe().unwrap();
    assert_eq!(executable.file_name().unwrap(), "patina.exe");
    let bin = executable.parent().unwrap();
    assert_eq!(fs::read_dir(bin).unwrap().count(), 2);
    assert!(bin.join("patina.com").is_file());
    let index = (0..).find(|n| !profile.join(format!("closed-{n}")).exists()).unwrap();
    let pending = profile.join("pending");
    fs::write(&pending, format!("{}\n{}", env!("VERSION"), bin.display())).unwrap();
    fs::rename(pending, profile.join(format!("ready-{index}"))).unwrap();
    io::stdin().read_to_end(&mut Vec::new()).unwrap();
    fs::write(profile.join(format!("closed-{index}")), "").unwrap();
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
                let index = staged.len();
                let bin = running_pair(root, index, pair)?;
                let version = root.join("apps").join(package).join("version");
                // The second attempt proves the launcher has already handled the first failure.
                for invalid in ["broken", "broken-again"] {
                    fs::write(&version, invalid)?;
                    wait_for(&profile.join(format!("{invalid}-{package}")))?;
                }
                if profile.join(format!("closed-{index}")).exists()
                    || running_pair(root, index, pair)? != bin
                {
                    return Err(io::Error::other(format!(
                        "failed {package} build lost {pair}"
                    )));
                }
                fs::write(&version, "two")?;
                staged.push(bin);
            }
            staged.push(running_pair(root, staged.len(), "two-two")?);
            for flag in ["--profile-parent", "--profile-parent=other"] {
                if cli::command(root, std::iter::once(flag.into())).is_ok() {
                    return Err(io::Error::other("accepted a profile override"));
                }
            }
            let args = ["classify", "preview", "--file", "-"]
                .into_iter()
                .map(Into::into);
            let mut child = cli::command(root, args)?
                .env("EXPECTED_PROFILE", &profile)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let plan = r#"{"name":"开发 🧪"}"#.as_bytes();
            child.stdin.take().unwrap().write_all(plan)?;
            let output = child.wait_with_output()?;
            if output.status.code() != Some(7) || output.stdout != plan {
                return Err(io::Error::other("CLI stdin or exit code changed"));
            }
            Ok(staged)
        })();
        STOP.store(true, Ordering::Relaxed);
        let result = runner.join().unwrap();
        STOP.store(false, Ordering::Relaxed);
        result.and(verify)
    })?;
    assert!(staged.windows(2).all(|pair| pair[0] != pair[1]));
    assert!(staged.iter().all(|dir| !dir.parent().unwrap().exists()));
    assert!(cli::command(root, std::iter::empty()).is_err());
    Ok(())
}

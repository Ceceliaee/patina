#[path = "installer/handoff.rs"]
mod handoff;
#[path = "installer/wizard.rs"]
mod wizard;
use std::{
    env, fs,
    io::Write,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};
type Error = Box<dyn std::error::Error>;

#[track_caller]
fn run(command: &mut Command) -> Result<Output, Error> {
    let output = command.creation_flags(0x08000000).output()?;
    assert!(
        output.status.success(),
        "{:?} {:?} exited with {}\n{}\n{}",
        command.get_program(),
        command.get_args().collect::<Vec<_>>(),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output)
}
struct Cleanup {
    id: String,
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let _ = hkcu.delete_subkey_all(format!("Software\\{}", self.id));
        let _ = hkcu.delete_subkey_all(format!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{}",
            self.id
        ));
        if let Some(appdata) = env::var_os("APPDATA") {
            let _ = fs::remove_file(
                PathBuf::from(appdata)
                    .join("Microsoft/Windows/Start Menu/Programs")
                    .join(format!("{}.lnk", self.id)),
            );
        }
    }
}
fn wait_file(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !path.exists() {
        assert!(Instant::now() < deadline, "missing {}", path.display());
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
#[ignore = "isolated Win32 desktop; requires NSIS and rustc"]
fn native_install_upgrade_shutdown_and_uninstall() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let id = format!("Patina.Setup.Test.{}", std::process::id());
    let _cleanup = Cleanup { id: id.clone() };
    let previous = Cleanup {
        id: format!("{id}.Previous"),
    };
    let nsis = env::var_os("PATINA_TEST_MAKENSIS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::var_os("ProgramFiles(x86)")
                .map(PathBuf::from)
                .map(|dir| dir.join("NSIS/makensis.exe"))
                .unwrap_or_else(|| PathBuf::from("makensis.exe"))
        });
    let source = root.path().join("fixture.rs");
    let binary = root.path().join("fixture.exe");
    fs::write(
        &source,
        r##"#![windows_subsystem = "windows"]
fn main() {
    let args: Vec<_> = std::env::args().collect();
    // Interactive setup uses this recorder in place of the real desktop host.
    if let Some(directory) = std::env::var_os("PATINA_TEST_WIZARD_ACTIONS") {
        let action = match args[1].as_str() {
            "--main" => "opened",
            "--setup-login" => "login",
            "--remove-registration" => "unregistered",
            "--delete-app-data" => {
                let exe = std::env::current_exe().unwrap();
                let root = exe.parent().unwrap().parent().unwrap();
                if !std::path::Path::new(&directory).join("unregistered").is_file()
                    || std::fs::read(root.join(".patina-backing")).unwrap() != b"delete-app-data"
                    || std::fs::read(root.join("patina-installation")).unwrap() != b"patina-desktop"
                {
                    std::process::exit(3);
                }
                "delete"
            }
            _ => std::process::exit(2),
        };
        std::fs::write(std::path::Path::new(&directory).join(action), b"").unwrap();
        return;
    }
    if args.get(1).is_some_and(|s| s == "--remove-registration") {
        if std::env::var_os("PATINA_TEST_FAIL_REMOVAL").is_some() {
            std::process::exit(1);
        }
        return;
    }
    if args.get(1).is_some_and(|s| s == "--gate") {
        std::thread::sleep(std::time::Duration::from_millis(800));
        std::fs::write(&args[2], b"clean").unwrap();
    } else {
        let path = std::env::current_exe().unwrap().parent().unwrap().join("started.txt");
        let pending = path.with_extension("tmp");
        std::fs::write(&pending, args.join("\n")).unwrap();
        std::fs::rename(pending, path).unwrap();
    }
}"##,
    )?;
    run(Command::new("rustc").arg(&source).arg("-o").arg(&binary))?;
    let setup = root.path().join("setup.exe");
    run(Command::new(nsis)
        .arg("/V2")
        .arg("/DAPP_VERSION=0.2.0")
        .arg("/DRESOURCE_VERSION=0.2.0.0")
        .arg(format!("/DINSTALLATION_ID={id}"))
        .arg(format!("/DTAURI_PRODUCT={id}.Tauri"))
        .arg(format!("/DPREVIOUS_INSTALLATION_ID={}", previous.id))
        .arg(format!(
            "/DDEFAULT_INSTALL_DIR={}",
            root.path().join("fresh install").display()
        ))
        .arg(format!("/DAPP_BINARY={}", binary.display()))
        .arg(format!("/DCLI_BINARY={}", binary.display()))
        .arg(format!("/DOUTPUT_FILE={}", setup.display()))
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/windows/patina.nsi")))?;
    wizard::exercise(&setup, &id, root.path())?;
    let destination = root.path().join("install with spaces");
    // An earlier installer shipped this executable and installation marker.
    fs::create_dir_all(&destination)?;
    fs::write(destination.join("patina-gpui.exe"), b"previous application")?;
    fs::write(destination.join("patina-gpui-installation"), b"patina-gpui")?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let previous_key = format!("Software\\{}", previous.id);
    hkcu.create_subkey(&previous_key)?
        .0
        .set_value("InstallLocation", &destination.as_os_str())?;
    run(Command::new(&setup).arg("/S"))?;
    wait_file(&destination.join("started.txt"));
    assert!(!destination.join("patina-gpui-installation").exists());
    assert!(hkcu.open_subkey(previous_key).is_err());
    let shell_id = run(Command::new("powershell.exe")
        .env("PATINA_TEST_LINK", format!("{id}.lnk"))
        .args(["-NoProfile", "-NonInteractive", "-Command",
            "$folder = (New-Object -ComObject Shell.Application).Namespace([Environment]::GetFolderPath('Programs')); $folder.ParseName($env:PATINA_TEST_LINK).ExtendedProperty('System.AppUserModel.ID')"]))?;
    assert_eq!(String::from_utf8(shell_id.stdout)?.trim(), id);
    let mut install = Command::new(&setup);
    install
        .arg("/S")
        .raw_arg(format!("/D={}", destination.display()));
    assert!(!destination.join("patina-gpui.exe").exists());
    assert!(destination.join("patina-installation").is_file());
    let registration = hkcu.open_subkey(format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{id}"
    ))?;
    assert_eq!(
        registration.get_value::<String, _>("Publisher")?,
        "Ceceliaee"
    );
    assert_eq!(
        registration.get_value::<String, _>("DisplayVersion")?,
        "0.2.0"
    );
    let expected = fs::read(&binary)?;
    assert!(fs::read(destination.join("patina.exe"))? == expected);
    assert!(fs::read(destination.join("patina.com"))? == expected);
    let before = b"previous resident executable";
    let mut old_host =
        patina_test_support::polling::wait_observed("installed fixture exit", || {
            fs::OpenOptions::new()
                .write(true)
                .open(destination.join("patina.exe"))
                .map_err(|e| e.to_string())
        })?;
    old_host.set_len(0)?;
    old_host.write_all(before)?;
    drop(old_host);
    let previous_ui = b"previous window executable";
    let previous_probe = b"previous probe executable";
    for (name, bytes) in [
        ("patina-ui.exe", previous_ui.as_slice()),
        ("patina-probe.exe", previous_probe.as_slice()),
    ] {
        assert!(!destination.join(name).exists());
        fs::write(destination.join(name), bytes)?;
    }
    let held_cli = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(destination.join("patina.com"))?;
    let busy = Command::new(&setup)
        .arg("/S")
        .raw_arg(format!("/D={}", destination.display()))
        .output()?;
    assert!(
        !busy.status.success(),
        "locked CLI must preserve both programs"
    );
    assert_eq!(fs::read(destination.join("patina.exe"))?, before);
    assert!(fs::read(destination.join("patina.com"))? == expected);
    assert!(!destination.join(".patina-staging").exists());
    drop(held_cli);
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(destination.join("patina-probe.exe"))?;
    let busy = Command::new(&setup)
        .arg("/S")
        .raw_arg(format!("/D={}", destination.display()))
        .output()?;
    assert!(
        !busy.status.success(),
        "locked installation must not be replaced"
    );
    assert_eq!(fs::read(destination.join("patina.exe"))?, before);
    assert_eq!(fs::read(destination.join("patina-ui.exe"))?, previous_ui);
    assert_eq!(
        fs::read(destination.join("patina-probe.exe"))?,
        previous_probe
    );
    assert!(!destination.join(".patina-staging").exists());
    let blocked_uninstall = Command::new(destination.join("Uninstall.exe"))
        .arg("/S")
        .raw_arg(format!("_?={}", destination.display()))
        .output()?;
    assert!(!blocked_uninstall.status.success());
    assert_eq!(fs::read(destination.join("patina.exe"))?, before);
    assert_eq!(fs::read(destination.join("patina-ui.exe"))?, previous_ui);
    assert_eq!(
        fs::read(destination.join("patina-probe.exe"))?,
        previous_probe
    );
    drop(locked);
    // Recover a setup interrupted after two replacement files were published.
    let prior = destination.join(".patina-previous");
    fs::create_dir(&prior)?;
    for name in [
        "patina.exe",
        "patina.com",
        "patina-ui.exe",
        "patina-probe.exe",
        "Uninstall.exe",
        "patina-installation",
    ] {
        fs::rename(destination.join(name), prior.join(name))?;
    }
    fs::write(destination.join(".patina-publishing"), "")?;
    fs::write(destination.join("patina-ui.exe"), b"partial update")?;
    fs::write(destination.join("patina-probe.exe"), b"partial update")?;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(prior.join("patina-probe.exe"))?;
    let retry = Command::new(&setup)
        .arg("/S")
        .raw_arg(format!("/D={}", destination.display()))
        .output()?;
    assert!(!retry.status.success());
    assert!(destination.join(".patina-backing").is_file());
    assert_eq!(fs::read(prior.join("patina-probe.exe"))?, previous_probe);
    assert_eq!(fs::read(destination.join("patina-ui.exe"))?, previous_ui);
    assert_eq!(fs::read(destination.join("patina.exe"))?, before);
    drop(held);
    fs::remove_file(destination.join("started.txt"))?;
    run(&mut install)?;
    wait_file(&destination.join("started.txt"));
    assert!(fs::read(destination.join("patina.exe"))? == expected);
    for name in ["patina-ui.exe", "patina-probe.exe"] {
        assert!(!destination.join(name).exists());
    }
    assert!(!prior.exists());
    fs::remove_file(destination.join("started.txt"))?;
    fs::write(destination.join("patina-installation"), b"previous install")?;
    let profile_parent = root.path().join("Patina 测试资料");
    let staging = profile_parent.join("update staging");
    fs::create_dir_all(&staging)?;
    let gate = staging.join("shutdown-complete");
    let exited_host = "/UPDATEPID=4294967295";
    for (host_arg, receipt) in [
        (Some(exited_host), None),
        (Some(exited_host), Some("incomplete")),
        (None, Some("clean")),
    ] {
        if let Some(contents) = receipt {
            fs::write(&gate, contents)?;
        }
        let bad = Command::new(&setup)
            .arg("/S")
            .args(host_arg)
            .arg(format!("/UPDATEGATE={}", gate.display()))
            .arg(format!("/PROFILEPARENT={}", profile_parent.display()))
            .raw_arg(format!("/D={}", destination.display()))
            .output()?;
        assert!(!bad.status.success());
        assert!(fs::read(destination.join("patina.exe"))? == expected);
        assert_eq!(
            fs::read(destination.join("patina-installation"))?,
            b"previous install"
        );
        assert!(!destination.join("started.txt").exists());
    }
    fs::remove_file(&gate)?;
    let mut host = Command::new(&binary).arg("--gate").arg(&gate).spawn()?;
    let restart_profile = format!("{}\\", profile_parent.display());
    let mut upgrade = Command::new(&setup);
    upgrade
        .arg(format!("/UPDATEPID={}", host.id()))
        .arg(format!("/UPDATEGATE={}", gate.display()))
        .arg(format!("/PROFILEPARENT={restart_profile}"))
        .raw_arg(format!("/D={}", destination.display()));
    let mut installer = upgrade.spawn()?;
    let exited = patina_test_support::polling::wait_observed("unattended installer exit", || {
        installer
            .try_wait()
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "waiting for setup to finish without input".into())
    });
    if exited.is_err() {
        let _ = installer.kill();
        let _ = installer.wait();
    }
    assert!(exited?.success());
    assert!(host.wait()?.success());
    assert_eq!(
        fs::read(destination.join("patina-installation"))?,
        b"patina-desktop"
    );
    wait_file(&destination.join("started.txt"));
    let started = fs::read_to_string(destination.join("started.txt"))?;
    assert_eq!(
        started.lines().skip(1).collect::<Vec<_>>(),
        ["--main", "--profile-parent", restart_profile.as_str()]
    );
    for (mode, expected) in [
        ("tray", "--resume-tray"),
        ("mini", "--resume-mini"),
        ("mini-collapsed", "--resume-mini-collapsed"),
        ("main-minimized", "--resume-main-minimized"),
        ("main-minimized-mini", "--resume-main-minimized-mini"),
        (
            "main-minimized-mini-collapsed",
            "--resume-main-minimized-mini-collapsed",
        ),
    ] {
        fs::remove_file(destination.join("started.txt"))?;
        run(Command::new(&setup)
            .args(["/S", exited_host])
            .arg(format!("/RESUME={mode}"))
            .arg(format!("/UPDATEGATE={}", gate.display()))
            .arg(format!("/PROFILEPARENT={restart_profile}"))
            .raw_arg(format!("/D={}", destination.display())))?;
        wait_file(&destination.join("started.txt"));
        let started = fs::read_to_string(destination.join("started.txt"))?;
        assert_eq!(
            started.lines().skip(1).collect::<Vec<_>>(),
            [expected, "--profile-parent", restart_profile.as_str()]
        );
    }
    assert!(!destination.join(".patina-previous").exists());
    let data = destination.join("user-data.db");
    fs::write(&data, "preserve")?;
    let mut uninstall = Command::new(destination.join("Uninstall.exe"));
    uninstall
        .arg("/S")
        .raw_arg(format!("_?={}", destination.display()));
    let failed = uninstall.env("PATINA_TEST_FAIL_REMOVAL", "1").output()?;
    assert!(!failed.status.success());
    assert_eq!(fs::read(destination.join("patina.exe"))?, expected);
    assert!(destination.join("patina.com").is_file());
    assert!(destination.join("patina-installation").is_file());
    uninstall.env_remove("PATINA_TEST_FAIL_REMOVAL");
    run(&mut uninstall)?;
    for filename in [
        "patina.exe",
        "patina.com",
        "patina-ui.exe",
        "patina-probe.exe",
    ] {
        assert!(!destination.join(filename).exists());
    }
    assert_eq!(fs::read_to_string(data)?, "preserve");
    assert!(
        hkcu.open_subkey(format!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{id}"
        ))
        .is_err()
    );
    Ok(())
}

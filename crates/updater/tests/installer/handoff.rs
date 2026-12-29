use super::{Cleanup, Error, run};
use patina_test_support::{polling::wait_observed, process};
#[path = "../../../test-support/login.rs"]
mod login;
use login::TestLoginEntry;
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::{
    env, fs,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};
use winreg::{
    RegKey, RegValue,
    enums::{HKEY_CURRENT_USER, REG_BINARY},
};

fn resident(exe: &Path) -> Result<(HWND, u32), Error> {
    Ok(wait_observed("installed host tray", || {
        let hwnd = unsafe { FindWindowW(None, w!("Patina Tray")) }.map_err(|e| e.to_string())?;
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if process::executable_path(pid).and_then(|p| p.canonicalize().ok())
            == Some(exe.to_path_buf())
        {
            Ok((hwnd, pid))
        } else {
            Err("installed host not ready".into())
        }
    })?)
}
fn sample(path: &Path) -> Result<(i64, i64, String), Error> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async{
        let mut conn=SqliteConnection::connect_with(&SqliteConnectOptions::new().read_only(true).filename(path)).await?;
        let result=sqlx::query_as("SELECT (SELECT MAX(version) FROM _sqlx_migrations), (SELECT duration FROM sessions WHERE exe_name='fixture-released.exe'), (SELECT value FROM settings WHERE key='test_published_handoff')").fetch_one(&mut conn).await?;
        let integrity:String=sqlx::query_scalar("PRAGMA quick_check").fetch_one(&mut conn).await?;
        assert_eq!(integrity,"ok");conn.close().await?; Ok(result)
    })
}

fn verify_installed_cli(install: &Path, parent: &Path, root: &Path) -> Result<(), Error> {
    use serde_json::{Value, json};
    let run = |args: &[&str]| -> Result<Value, Error> {
        let out = Command::new(install.join("patina.com"))
            .env("APPDATA", parent)
            .env_remove("PATINA_PROFILE_PARENT")
            .env_remove("PATINA_GPUI_PROFILE_PARENT")
            .args(["--json", "--profile-parent"])
            .arg(parent)
            .args(args)
            .output()?;
        let mut value: Value = serde_json::from_slice(&out.stdout)?;
        assert!(out.status.success(), "{args:?} {value}");
        Ok(value["data"].take())
    };
    let _ = run(&["activity", "summary", "--range", "yesterday"])?;
    let list = || run(&["classify", "list", "--scope", "all", "--kind", "app"]);
    let snapshot = list()?;
    let item = snapshot["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "app:fixture-released.exe")
        .ok_or("missing released session")?;
    let input = root.join("分类 方案.json");
    let file = input.to_str().unwrap();
    let plan = json!({"profile":snapshot["profile"],"changes":[{
        "id":item["id"],"from":item["from"],"revision":item["revision"],"create":"归档资料"
    }]});
    fs::write(&input, serde_json::to_vec(&plan)?)?;
    let preview = run(&["classify", "preview", "--file", file])?;
    assert_eq!(preview["items"][0]["status"], "pending");
    let applied = run(&[
        "classify",
        "apply",
        "--file",
        file,
        "--preview",
        preview["preview"].as_str().unwrap(),
    ])?;
    assert_eq!(applied["items"][0]["status"], "applied");
    assert!(
        list()?["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == item["id"] && row["from"] == applied["items"][0]["to"])
    );
    let file = root.join("cli check.csv");
    run(&[
        "export",
        "--format",
        "csv",
        "--fields",
        "start_time,duration_ms,app_name",
        "--output",
        file.to_str().unwrap(),
    ])?;
    assert!(file.is_file());
    Ok(())
}

fn login_preference(database: &Path, enabled: bool) -> Result<(), Error> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut conn =
                SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(database))
                    .await?;
            sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES('launch_at_login',?)")
                .bind(if enabled { "1" } else { "0" })
                .execute(&mut conn)
                .await?;
            conn.close().await?;
            Ok(())
        })
}

#[test]
#[ignore = "requires a native Windows application and NSIS"]
fn published_profile_copy_survives_install_upgrade_and_uninstall() -> Result<(), Error> {
    if !patina_test_support::run_case()? {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let fixtures = root.path().canonicalize()?.join("released-production");
    let old_dir = fixtures.join("custom-data");
    fs::create_dir_all(&old_dir)?;
    // Built from the 27 migrations in v1.10.0 (6469dc51) with one synthetic session.
    let mut archived = zip::ZipArchive::new(std::io::Cursor::new(include_bytes!(
        "../../../test-support/fixtures/patina-1.10.0.zip"
    )))?;
    let mut file = fs::File::create(old_dir.join("patina.db"))?;
    std::io::copy(&mut archived.by_name("database/patina.db")?, &mut file)?;
    drop(file);
    let parent = root.path().join("Roaming");
    let local = root.path().join("Local");
    fs::create_dir(&parent)?;
    let profile = parent.join("Patina");
    let previous_db = local.join("Patina.Desktop/patina.db");
    fs::create_dir_all(previous_db.parent().unwrap())?;
    fs::write(&previous_db, b"independent desktop history")?;
    let custom = root.path().join("custom data");
    fs::create_dir_all(custom.join("backups"))?;
    fs::write(custom.join("backups/retained.zip"), b"previous backup")?;
    let old_control = serde_json::to_vec(&serde_json::json!({
        "format":"patina.storage-control.v1","profile":"production",
        "dataRoot":custom,"webviewRoot":null,"pending":null,"maintenance":{},"cleanupFiles":[]
    }))?;
    let bins = PathBuf::from(
        env::var_os("PATINA_TEST_RELEASE_BIN_DIR")
            .ok_or("Set PATINA_TEST_RELEASE_BIN_DIR to the directory containing patina.exe")?,
    )
    .canonicalize()?;
    // Use the same input for packaging and comparison while other Cargo builds run.
    let candidate = root.path().join("candidate.exe");
    fs::copy(bins.join("patina.exe"), &candidate)?;
    let cli = root.path().join("patina.com");
    fs::copy(bins.join("patina-cli.exe"), &cli)?;
    let state: serde_json::Value = serde_json::from_slice(&old_control)?;
    assert_eq!(state["format"], "patina.storage-control.v1");
    assert_eq!(state["profile"], "production");
    let source = old_dir.join("patina.db").canonicalize()?;
    assert!(source.starts_with(&fixtures));
    let old_bytes = fs::read(&source)?;
    assert_eq!(sample(&source)?, (27, 60000, "v1.10.0".into()));
    let current_version = patina_storage::schema::tracker_migrations()
        .iter()
        .map(|migration| migration.version)
        .max()
        .expect("tracker migrations");
    let upgraded_sample = (current_version, 60000, String::from("v1.10.0"));
    let id = format!("Patina.Handoff.Test.{}", std::process::id());
    let _cleanup = Cleanup { id: id.clone() };
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let previous = Cleanup {
        id: format!("{id}.Previous"),
    };
    let storage_key = format!("Software\\{}\\ReleasedProfile", previous.id);
    let (legacy, _) = hkcu.create_subkey(&storage_key)?;
    legacy.set_raw_value(
        "State",
        &RegValue {
            vtype: REG_BINARY,
            bytes: old_control.as_slice().into(),
        },
    )?;
    let database = custom.join("patina.db");
    let control = profile.join("database-location.json");
    let install = local.join("Patina");
    fs::create_dir_all(&install)?;
    fs::write(install.join("Patina.exe"), b"previous Patina")?;
    fs::create_dir_all(&profile)?;
    let target = TestLoginEntry::for_profile(&profile)?;
    let alternate = TestLoginEntry::new(target.name.replacen('.', "-", 1))?;
    let old = TestLoginEntry::new(previous.id.clone())?;
    let old_command = format!("{} --autostart", install.join("Patina.exe").display());
    target.key.set_value(&old.name, &old_command)?;
    let tauri_enabled = RegValue {
        vtype: REG_BINARY,
        bytes: [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0].as_slice().into(),
    };
    old.approval.set_raw_value(&old.name, &tauri_enabled)?;
    fs::write(install.join("uninstall.exe"), b"previous uninstaller")?;
    let old_registration = format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{}",
        previous.id
    );
    let (old_key, _) = hkcu.create_subkey(&old_registration)?;
    old_key.set_value("InstallLocation", &format!("\"{}\"", install.display()))?;
    old_key.set_value("MainBinaryName", &"Patina.exe")?;
    old_key.set_value(
        "UninstallString",
        &format!("\"{}\\uninstall.exe\"", install.display()),
    )?;
    drop(old_key);
    let setup = root.path().join("setup.exe");
    let installer =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/windows/patina.nsi");
    run(Command::new(env::var("PATINA_TEST_MAKENSIS")?)
        .arg("/V2")
        .arg("/DAPP_VERSION=1.10.1")
        .arg("/DRESOURCE_VERSION=1.10.1.0")
        .arg(format!("/DINSTALLATION_ID={id}"))
        .arg(format!("/DDEFAULT_INSTALL_DIR={}", install.display()))
        .arg(format!("/DTAURI_PRODUCT={}", previous.id))
        .arg(format!("/DTAURI_STORAGE_KEY={storage_key}"))
        .arg(format!("/DTAURI_DATA_DIR={}", old_dir.display()))
        .arg(format!("/DOUTPUT_FILE={}", setup.display()))
        .arg(format!("/DAPP_BINARY={}", candidate.display()))
        .arg(format!("/DCLI_BINARY={}", cli.display()))
        .arg(installer))?;
    let tauri_update = |from_updater: bool| {
        let mut cmd = Command::new(&setup);
        cmd.env("APPDATA", &parent)
            .env("LOCALAPPDATA", &local)
            .env_remove("PATINA_PROFILE_PARENT")
            .env_remove("PATINA_GPUI_PROFILE_PARENT")
            .arg("/S");
        if from_updater {
            cmd.args(["/P", "/R", "/UPDATE", "/ARGS", "--autostart"]);
        }
        cmd
    };
    assert!(
        !tauri_update(true).status()?.success(),
        "unavailable custom data must block upgrade"
    );
    assert_eq!(fs::read(install.join("Patina.exe"))?, b"previous Patina");
    assert_eq!(
        fs::read(install.join("uninstall.exe"))?,
        b"previous uninstaller"
    );
    assert!(hkcu.open_subkey(&old_registration).is_ok());
    assert!(!control.exists());
    assert_eq!(target.key.get_value::<String, _>(&old.name)?, old_command);
    assert!(target.key.get_raw_value(&target.name).is_err());
    assert!(!profile.join("instance.lock").exists());
    fs::copy(&source, &database)?;
    let existing = profile.join("patina.db");
    fs::write(&existing, b"independent desktop data")?;
    assert!(!tauri_update(false).status()?.success());
    assert_eq!(fs::read(&existing)?, b"independent desktop data");
    assert_eq!(fs::read(&database)?, old_bytes);
    assert_eq!(fs::read(install.join("Patina.exe"))?, b"previous Patina");
    fs::remove_file(existing)?;
    login_preference(&database, true)?;
    target.key.set_value(&target.name, &"foreign.exe")?;
    target.approval.set_value(&old.name, &"unrecognized")?;
    assert!(!tauri_update(true).status()?.success());
    assert_eq!(target.key.get_value::<String, _>(&old.name)?, old_command);
    assert_eq!(
        target.key.get_value::<String, _>(&target.name)?,
        "foreign.exe"
    );
    assert!(hkcu.open_subkey(&old_registration).is_ok());
    old.approval.set_raw_value(&old.name, &tauri_enabled)?;
    // Only development binaries read this isolated opt-in. Distribution builds
    // use per-install consent and must ignore files in imported profiles.
    let dev_opt_in = env::var_os("PATINA_TEST_CLI_PROFILE_MARKER").is_some();
    let setup_and_exit = |resume_handoff: bool, enabled: bool| -> Result<(), Error> {
        if resume_handoff {
            run(Command::new(&setup)
                .arg("/S")
                .env("APPDATA", &parent)
                .env("LOCALAPPDATA", &local)
                .env_remove("PATINA_PROFILE_PARENT")
                .env_remove("PATINA_GPUI_PROFILE_PARENT"))?;
        } else {
            run(Command::new(&setup)
                .env("APPDATA", &parent)
                .env("LOCALAPPDATA", &local)
                .env_remove("PATINA_PROFILE_PARENT")
                .env_remove("PATINA_GPUI_PROFILE_PARENT")
                .arg("/S")
                .arg(format!("/PROFILEPARENT={}", parent.display()))
                .raw_arg(format!("/D={}", install.display())))?;
        }
        let application = install.join("patina.exe").canonicalize()?;
        assert_eq!(fs::read(install.join("patina.com"))?, fs::read(&cli)?);
        assert!(fs::read(&application)? == fs::read(&candidate)?);
        for retired in ["patina-ui.exe", "patina-probe.exe"] {
            assert!(!install.join(retired).exists());
        }
        let (tray, pid) = match resident(&application) {
            Ok(host) => host,
            Err(problem) => {
                let log = root.path().join("host-startup.log");
                let mut child = Command::new(&application)
                    .arg("--today")
                    .arg("--profile-parent")
                    .arg(&parent)
                    .stderr(fs::File::create(&log)?)
                    .spawn()?;
                std::thread::sleep(std::time::Duration::from_secs(2));
                let status = child.try_wait()?;
                if status.is_none() {
                    child.kill()?;
                    child.wait()?;
                }
                return Err(format!(
                    "{problem}; direct startup {status:?}: {}",
                    fs::read_to_string(log)?
                )
                .into());
            }
        };
        wait_observed("installed UI and sampling probe roles", || {
            let children =
                process::children_with_executable(pid, &application).map_err(|e| e.to_string())?;
            let has = |role: &str| {
                children.iter().any(|c| {
                    c.arguments.get(1).map(String::as_str) == Some("--role")
                        && c.arguments.get(2).map(String::as_str) == Some(role)
                })
            };
            if has("Patina UI") && has("Patina Probe") {
                Ok(())
            } else {
                Err(format!(
                    "observed UI={}, probe={}",
                    has("Patina UI"),
                    has("Patina Probe")
                ))
            }
        })?;
        let paths = env::join_paths(std::iter::once(install.clone()).chain(env::split_paths(
            &env::var_os("PATH").ok_or("missing PATH")?,
        )))?;
        let mut terminal = Command::new("cmd.exe");
        terminal
            .current_dir(root.path())
            .env("PATH", paths)
            .env("APPDATA", &parent)
            .env("LOCALAPPDATA", &local)
            .env_remove("PATINA_PROFILE_PARENT")
            .env_remove("PATINA_GPUI_PROFILE_PARENT")
            .args(["/d", "/c", "patina", "tracking", "status", "--json"]);
        if !resume_handoff {
            terminal.env("PATINA_PROFILE_PARENT", &parent);
        }
        if enabled {
            // CMD searches the working directory before PATH. The packaging
            // input there must not be allowed to control a different install.
            assert_eq!(terminal.output()?.status.code(), Some(3));
        }
        let out = terminal.current_dir(&fixtures).output()?;
        let reply: serde_json::Value = serde_json::from_slice(&out.stdout)?;
        if enabled {
            assert!(profile.join("cli.enabled").is_file());
            assert!(out.status.success(), "{out:?}");
            assert!(reply["data"]["paused"].is_boolean());
            verify_installed_cli(&install, &parent, root.path())?;
        } else {
            assert_eq!(out.status.code(), Some(3));
            assert_eq!(reply["error"], "unavailable");
        }
        let exclusive = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&database);
        assert_eq!(
            exclusive.unwrap_err().raw_os_error(),
            Some(32),
            "the recording host must hold the copied custom database open"
        );
        assert!(!profile.join("patina.db").exists());
        unsafe {
            PostMessageW(Some(tray), WM_COMMAND, WPARAM(2), LPARAM(0))?;
        }
        wait_observed("installed host clean shutdown", || {
            if process::executable_path(pid).is_some() {
                return Err("host is still active".into());
            }
            fs::OpenOptions::new()
                .write(true)
                .share_mode(0)
                .open(&application)
                .map(drop)
                .map_err(|e| format!("installed executable is still in use: {e}"))
        })?;
        assert_eq!(sample(&database)?, upgraded_sample);
        Ok(())
    };
    setup_and_exit(true, false)?;
    let expected = format!("\"{}\" --autostart", install.join("patina.exe").display());
    assert!(
        alternate
            .key
            .get_value::<String, _>(&alternate.name)?
            .eq_ignore_ascii_case(&expected)
    );
    assert_eq!(
        target.key.get_value::<String, _>(&target.name)?,
        "foreign.exe"
    );
    assert!(old.approval.get_raw_value(&old.name).is_err());
    target.key.delete_value(&target.name)?;
    let handoff = || {
        Command::new(install.join("patina.exe"))
            .env("APPDATA", &parent)
            .env("LOCALAPPDATA", &local)
            .env_remove("PATINA_PROFILE_PARENT")
            .env_remove("PATINA_GPUI_PROFILE_PARENT")
            .args(["--handoff-tauri-login", "", &old.name])
            .status()
    };
    assert!(handoff()?.success());
    assert!(target.key.get_raw_value(&target.name).is_err());
    assert!(
        alternate
            .key
            .get_value::<String, _>(&alternate.name)?
            .eq_ignore_ascii_case(&expected)
    );
    alternate.key.delete_value(&alternate.name)?;
    target.key.set_value(&old.name, &old_command)?;
    assert!(handoff()?.success());
    assert!(
        target
            .key
            .get_value::<String, _>(&target.name)?
            .eq_ignore_ascii_case(&expected)
    );
    assert!(target.key.get_raw_value(&old.name).is_err());
    // The installer and a manual launch must agree on an explicitly named default profile.
    let explicit = format!(
        r#""{}" -a "{}""#,
        install.join("patina.exe").display(),
        parent.canonicalize()?.display()
    );
    let zero = RegValue {
        vtype: REG_BINARY,
        bytes: [0; 12].as_slice().into(),
    };
    for duplicate in [&old, &alternate] {
        duplicate.key.set_value(&duplicate.name, &explicit)?;
        duplicate.approval.set_raw_value(&duplicate.name, &zero)?;
        target.approval.set_raw_value(&target.name, &zero)?;
        assert!(handoff()?.success());
        assert!(duplicate.key.get_raw_value(&duplicate.name).is_err());
        assert!(duplicate.approval.get_raw_value(&duplicate.name).is_err());
        assert_eq!(target.approval.get_raw_value(&target.name)?, zero);
        assert!(
            target
                .key
                .get_value::<String, _>(&target.name)?
                .eq_ignore_ascii_case(&expected)
        );
    }
    // A previous attempt wrote the target but exited before deleting the source.
    target.key.set_value(&old.name, &old_command)?;
    target.approval.set_value(&old.name, &"unrecognized")?;
    assert!(!handoff()?.success());
    assert_eq!(target.key.get_value::<String, _>(&old.name)?, old_command);
    let disabled = RegValue {
        vtype: REG_BINARY,
        bytes: [3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0].as_slice().into(),
    };
    target.approval.set_raw_value(&old.name, &disabled)?;
    assert!(handoff()?.success());
    assert!(handoff()?.success());
    assert_eq!(
        target.approval.get_raw_value(&target.name)?.bytes,
        disabled.bytes
    );
    assert!(target.key.get_raw_value(&old.name).is_err());
    assert!(
        target
            .key
            .get_value::<String, _>(&target.name)?
            .eq_ignore_ascii_case(&expected)
    );
    // A 2.0.0 upgrade can leave only the old Windows disable decision.
    assert!(old.approval.get_raw_value(&old.name).is_err());
    old.approval.set_raw_value(&old.name, &disabled)?;
    target.key.delete_value(&target.name)?;
    target.approval.delete_value(&target.name)?;
    assert!(handoff()?.success());
    assert_eq!(
        target.approval.get_raw_value(&target.name)?.bytes,
        disabled.bytes
    );
    assert!(
        target
            .key
            .get_value::<String, _>(&target.name)?
            .eq_ignore_ascii_case(&expected)
    );
    // The adopted database still has autostart enabled after an interrupted upgrade.
    target.key.delete_value(&target.name)?;
    target.approval.delete_value(&target.name)?;
    assert!(old.approval.get_raw_value(&old.name).is_err());
    assert!(handoff()?.success());
    assert!(
        target
            .key
            .get_value::<String, _>(&target.name)?
            .eq_ignore_ascii_case(&expected)
    );
    login_preference(&database, false)?;
    target.key.set_value(&old.name, &old_command)?;
    assert!(handoff()?.success());
    assert!(target.key.get_raw_value(&target.name).is_err());
    assert!(target.key.get_raw_value(&old.name).is_err());
    assert!(hkcu.open_subkey(&old_registration).is_err());
    let location = fs::read(&control)?;
    let selected: serde_json::Value = serde_json::from_slice(&location)?;
    assert_eq!(
        Path::new(selected["active"].as_str().unwrap()),
        custom.canonicalize()?
    );
    assert_eq!(
        Path::new(selected["backups"].as_str().unwrap()),
        custom.canonicalize()?.join("backups")
    );
    assert_eq!(
        fs::read(custom.join("backups/retained.zip"))?,
        b"previous backup"
    );
    // A previous build's real application files can be supplied for a release rehearsal.
    if let Some(previous) = env::var_os("PATINA_TEST_PREVIOUS_BIN_DIR") {
        let previous = PathBuf::from(previous);
        for name in ["patina.exe", "patina-ui.exe", "patina-probe.exe"] {
            fs::copy(previous.join(name), install.join(name))?;
        }
    }
    login_preference(&database, true)?;
    let args = format!(" --autostart --profile-parent \"{}\"", parent.display());
    let retired = format!("\"{}\"{args}", install.join("patina-gpui.exe").display());
    let previous_login = TestLoginEntry::new(format!(
        "Ceceliaee.Patina.{}",
        TestLoginEntry::profile_digest(&profile)?
    ))?;
    previous_login
        .key
        .set_value(&previous_login.name, &retired)?;
    if dev_opt_in {
        fs::write(profile.join("cli.enabled"), "1")?;
    }
    setup_and_exit(false, dev_opt_in)?;
    if dev_opt_in {
        fs::remove_file(profile.join("cli.enabled"))?;
        setup_and_exit(false, false)?;
    }
    assert!(
        previous_login
            .key
            .get_raw_value(&previous_login.name)
            .is_err()
    );
    assert!(
        target
            .key
            .get_value::<String, _>(&target.name)?
            .eq_ignore_ascii_case(&expected)
    );
    // Opting in without opening the application must register a new profile and exit.
    let fresh_parent = root.path().join("first login");
    let fresh_profile = fresh_parent.join("Patina");
    fs::create_dir_all(&fresh_profile)?;
    let fresh_entry = TestLoginEntry::for_profile(&fresh_profile)?;
    let setup_login = || {
        let mut command = Command::new(install.join("patina.exe"));
        command.arg("--setup-login").arg(&fresh_parent);
        command
    };
    run(&mut setup_login())?;
    assert!(fresh_profile.join("patina.db").is_file());
    let login_command: String = fresh_entry.key.get_value(&fresh_entry.name)?;
    assert!(login_command.eq_ignore_ascii_case(&format!(
        r#""{}" -a "{}""#,
        install.join("patina.exe").display(),
        fresh_parent.display()
    )));
    assert!(!setup_login().output()?.status.success());
    // Uninstall removes login commands for every profile of this installation.
    // A matching name for another installation and the Windows disable decision survive.
    let foreign = format!(r#""{}" --autostart"#, candidate.display());
    alternate.key.set_value(&alternate.name, &foreign)?;
    previous_login
        .key
        .set_value(&previous_login.name, &retired)?;
    target.approval.set_raw_value(&target.name, &disabled)?;
    // Uninstall owns the program files, while storage and its location belong to the user.
    assert_eq!(legacy.get_raw_value("State")?.bytes, old_control);
    run(Command::new(install.join("Uninstall.exe"))
        .arg("/S")
        .raw_arg(format!("_?={}", install.display())))?;
    assert!(fresh_profile.join("patina.db").is_file());
    for entry in [&target, &previous_login, &fresh_entry] {
        assert_eq!(
            entry.key.get_raw_value(&entry.name).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    }
    assert_eq!(
        alternate.key.get_value::<String, _>(&alternate.name)?,
        foreign
    );
    assert_eq!(target.approval.get_raw_value(&target.name)?, disabled);
    assert_eq!(legacy.get_raw_value("State")?.bytes, old_control);
    assert_eq!(fs::read(&control)?, location);
    assert!(!parent.join("Patina.Desktop").exists());
    assert!(!parent.join("Patina.GPUI.Experimental").exists());
    assert_eq!(sample(&database)?, upgraded_sample);
    assert_eq!(fs::read(&source)?, old_bytes);
    // An installation without a custom directory uses its roaming database.
    let default_parent = root.path().join("fresh-roaming");
    let roaming = default_parent.join("Patina");
    fs::create_dir_all(&roaming)?;
    fs::copy(&source, roaming.join("patina.db"))?;
    let adopt_default = |parent: &Path| {
        run(Command::new(&candidate)
            .env("APPDATA", parent)
            .env("LOCALAPPDATA", &local)
            .env_remove("PATINA_PROFILE_PARENT")
            .env_remove("PATINA_GPUI_PROFILE_PARENT")
            .arg("--upgrade-tauri-profile")
            .arg("")
            .arg(parent.join("Patina"))
            .arg(format!("{storage_key}\\Absent")))
    };
    adopt_default(&default_parent)?;
    let moved_parent = root.path().join("another-account-path");
    fs::rename(&default_parent, &moved_parent)?;
    adopt_default(&moved_parent)?;
    assert_eq!(fs::read(previous_db)?, b"independent desktop history");
    assert_eq!(
        sample(&moved_parent.join("Patina/patina.db"))?,
        (27, 60000, "v1.10.0".into())
    );
    let untouched_parent = root.path().join("untouched-tauri-settings");
    let untouched_profile = untouched_parent.join("Patina");
    fs::create_dir_all(&untouched_profile)?;
    let untouched_database = untouched_profile.join("patina.db");
    fs::copy(&source, &untouched_database)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut db = SqliteConnection::connect_with(
            &SqliteConnectOptions::new().filename(&untouched_database),
        )
        .await?;
        sqlx::query("DELETE FROM settings WHERE key='launch_at_login'")
            .execute(&mut db)
            .await?;
        db.close().await
    })?;
    adopt_default(&untouched_parent)?;
    for (database, expected) in [
        (untouched_database, "1"),
        (moved_parent.join("Patina/patina.db"), "0"),
    ] {
        let stored: String = runtime.block_on(async {
            let mut db = SqliteConnection::connect_with(
                &SqliteConnectOptions::new()
                    .read_only(true)
                    .filename(database),
            )
            .await?;
            sqlx::query_scalar::<_, String>(
                "SELECT value FROM settings WHERE key='launch_at_login'",
            )
            .fetch_one(&mut db)
            .await
        })?;
        assert_eq!(stored, expected);
    }
    Ok(())
}

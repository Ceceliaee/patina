use super::*;
use std::os::windows::io::AsRawHandle;
use windows::Win32::{
    Foundation::{CloseHandle, FILETIME, HANDLE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{GetProcessHandleCount, GetProcessTimes},
    },
};

fn cpu_ms(handle: HANDLE) -> u64 {
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    unsafe { GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user).unwrap() }
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    (ticks(kernel) + ticks(user)) / 10_000
}

fn measure(host: &Host, phase: &str, action: impl FnOnce()) -> u32 {
    let handle = HANDLE(host.0.as_raw_handle());
    let start = Instant::now();
    let before = cpu_ms(handle);
    action();
    let elapsed = start.elapsed().as_millis();
    let cpu = cpu_ms(handle) - before;
    let mut count = 0;
    let mut memory = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    unsafe {
        GetProcessHandleCount(handle, &mut count).unwrap();
        GetProcessMemoryInfo(handle, &mut memory, memory.cb).unwrap();
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
        let mut row = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut result = Process32FirstW(all, &mut row);
        while result.is_ok() && row.th32ProcessID != host.0.id() {
            result = Process32NextW(all, &mut row)
        }
        CloseHandle(all).unwrap();
        result.unwrap();
        println!(
            "{phase} wall_ms={elapsed} cpu_ms={cpu} working_set_kib={} threads={} handles={count}",
            memory.WorkingSetSize / 1024,
            row.cntThreads
        );
    }
    count
}

fn tray_and_history(host: &Host, root: &Path) {
    use patina_test_support::{polling::wait_observed, process};
    use windows::{
        Win32::{
            Foundation::{LPARAM, WPARAM},
            UI::WindowsAndMessaging::*,
        },
        core::w,
    };
    let tray = unsafe { FindWindowW(None, w!("Patina Tray")).unwrap() };
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(tray, Some(&mut owner));
    }
    assert_eq!(owner, host.0.id());
    let command =
        |id| unsafe { PostMessageW(Some(tray), WM_COMMAND, WPARAM(id), LPARAM(0)).unwrap() };
    let get = |args: &[&str]| {
        let (code, value) = cli(root, args, None);
        assert_eq!(code, 0, "{value}");
        value["data"].clone()
    };
    let status = || get(&["tracking", "status"])["paused"].as_bool().unwrap();
    let timeline = || {
        get(&[
            "activity",
            "timeline",
            "--date",
            "today",
            "--app",
            "editor.exe",
        ])
    };
    assert!(!status());
    command(3);
    wait_observed("CLI observes tray pause", || {
        status().then_some(()).ok_or_else(|| "running".into())
    })
    .unwrap();
    let pause = Local::now().timestamp_millis();
    let before = timeline()["items"].clone();
    assert!(!before.as_array().unwrap().is_empty(), "{before}");
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(timeline()["items"], before);
    let resume = Local::now().timestamp_millis();
    assert_eq!(get(&["tracking", "resume"])["paused"], false);
    wait_observed("resumed history starts at the new sample", || {
        let data = timeline();
        let rows = data["items"].as_array().unwrap();
        if rows
            .iter()
            .any(|r| r["start_ms"].as_i64().unwrap() >= resume)
        {
            assert!(
                rows.iter().all(|r| r["end_ms"].as_i64().unwrap() <= pause
                    || r["start_ms"].as_i64().unwrap() >= resume),
                "{data}"
            );
            Ok(())
        } else {
            Err(data.to_string())
        }
    })
    .unwrap();
    let main = || unsafe { FindWindowW(None, w!("Patina")) }.ok();
    for _ in 0..2 {
        command(4);
        let win = wait_observed("tray opens the main window", || {
            main().ok_or_else(|| "waiting".into())
        })
        .unwrap();
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(win, Some(&mut pid));
        }
        assert_eq!(
            process::executable_path(pid),
            process::executable_path(owner)
        );
        unsafe {
            PostMessageW(Some(win), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        }
        wait_observed("close window, retain host", || {
            main()
                .is_none()
                .then_some(())
                .ok_or_else(|| "window open".into())
        })
        .unwrap();
        assert!(!status());
    }
}

#[test]
#[ignore = "samples a paired CLI and recorder in an isolated test profile"]
fn cli_resident_resources() {
    if !patina_test_support::run_case().unwrap() {
        return;
    }
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let profile = root.join("Patina");
    seed(&profile);
    let marker = profile.join("cli.enabled");
    let idle = || std::thread::sleep(Duration::from_secs(3));
    let status = || cli(root, &["tracking", "status"], None);
    {
        let host = launch(root);
        idle();
        assert_eq!(status().0, 3);
        measure(&host, "disabled", idle);
    }
    fs::write(&marker, "1").unwrap();
    let host = launch(root);
    idle();
    assert_eq!(cli(root, &["tracking", "resume"], None).0, 0);
    idle();
    let first = status().1["data"]["last_sample_ms"].as_i64().unwrap();
    let idle_handles = measure(&host, "idle", idle);
    let mut times = Vec::new();
    measure(&host, "burst", || {
        for _ in 0..70 {
            let start = Instant::now();
            assert_eq!(
                cli(root, &["activity", "summary", "--range", "today"], None).0,
                0
            );
            times.push(start.elapsed().as_millis());
        }
    });
    times.sort_unstable();
    println!(
        "70 client processes p50={} p95={} max={} ms",
        times[34], times[66], times[69]
    );
    measure(&host, "stopped", idle);
    let settled = measure(&host, "settled", || {
        std::thread::sleep(Duration::from_secs(30))
    });
    assert!(settled <= idle_handles + 16);
    measure(&host, "again", || {
        assert!(status().1["data"]["last_sample_ms"].as_i64().unwrap() > first)
    });
    tray_and_history(&host, root);
    drop(host);
    fs::remove_file(marker).unwrap();
    assert_eq!(status().0, 3);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let db = patina_activity::open_database(&profile.join("patina.db"))
            .await
            .unwrap();
        let active: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE end_time IS NULL")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(active, 0);
        db.close().await;
    });
}

#[test]
#[ignore = "checks command resolution and Unicode on Windows using a paired test installation"]
fn shell_entry() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let profile = root.join("Patina");
    seed(&profile);
    fs::write(profile.join("cli.enabled"), "1").unwrap();
    let desktop = Path::new(env!("CARGO_BIN_EXE_patina"));
    let install = root.join("test install");
    fs::create_dir(&install).unwrap();
    fs::copy(desktop, install.join("patina.exe")).unwrap();
    fs::copy(
        desktop.with_file_name("patina-cli.exe"),
        install.join("patina.com"),
    )
    .unwrap();
    let _host = Host(
        Command::new(install.join("patina.exe"))
            .arg("--resume-tray")
            .env("PATINA_PROFILE_PARENT", root)
            .env("PATINA_DEV_SESSION", root)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let inherited = std::env::var_os("PATH").unwrap();
    let paths = std::env::join_paths(
        std::iter::once(install.clone()).chain(std::env::split_paths(&inherited)),
    )
    .unwrap();
    let run = |ps: bool, args: &str| {
        let mut shell = if ps {
            let mut cmd = Command::new("powershell.exe");
            cmd.args(["-NoProfile","-Command"]).arg(format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; if ((Get-Command patina).Source -ne $env:CLI_ENTRY) {{ exit 99 }}; patina {args}; exit $LASTEXITCODE"));
            cmd
        } else {
            let mut cmd = Command::new("cmd.exe");
            cmd.args(["/d", "/c", "patina"])
                .args(args.split_whitespace());
            cmd
        };
        shell
            .current_dir(root)
            .env("PATH", &paths)
            .env("CLI_ENTRY", install.join("patina.com"))
            .env("APPDATA", root)
            .env_remove("PATINA_PROFILE_PARENT")
            .env_remove("PATINA_GPUI_PROFILE_PARENT")
            .output()
            .unwrap()
    };
    // The public help and commands alone must be sufficient for a script.
    for args in ["help", "classify preview --help", "classify apply --help"] {
        let out = run(false, args);
        assert!(out.status.success(), "{out:?}");
        assert!(String::from_utf8(out.stdout).unwrap().contains("patina"));
    }
    let read = |args: &str| {
        let out = run(false, &format!("{args} --json"));
        assert!(out.status.success(), "{args} {out:?}");
        let mut value: Value = serde_json::from_slice(&out.stdout).unwrap();
        value["data"].take()
    };
    read("version");
    // Help and version run locally. Only the first host query can race startup.
    patina_test_support::polling::wait_observed("installed CLI listener", || {
        let out = run(false, "tracking status --json");
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["protocol"], 1);
        if out.status.code() == Some(3) && reply["error"] == "unavailable" {
            return Err(format!("{out:?}"));
        }
        assert!(out.status.success(), "tracking status {out:?}");
        assert!(reply["data"]["paused"].is_boolean(), "{reply}");
        Ok(())
    })
    .unwrap();
    for args in [
        "activity summary --range last-week --by category --interval day",
        "activity summary --range yesterday --by website --limit 10",
        "activity timeline --date yesterday --from 09:00 --to 12:00",
        "activity current",
        "activity search --range this-month --query Chrome",
        "activity titles --range yesterday --app chrome.exe",
        "activity titles --range yesterday --app chrome.exe --title 工程进度",
        "classify list --kind app",
        "classify categories",
    ] {
        read(args);
    }
    let list = read("classify list --scope all --kind website");
    let item = &list["items"][0];
    let plan = json!({"profile":list["profile"],"changes":[{"id":item["id"],"from":item["from"],"revision":item["revision"],"to":"development"}]});
    fs::write(root.join("plan.json"), serde_json::to_vec(&plan).unwrap()).unwrap();
    let preview = read("classify preview --file plan.json");
    assert_eq!(preview["items"][0]["status"], "pending");
    let applied = read(&format!(
        "classify apply --file plan.json --preview {}",
        preview["preview"].as_str().unwrap()
    ));
    assert_eq!(applied["items"][0]["status"], "applied");
    assert_eq!(
        read("classify list --scope all --kind website")["items"][0]["from"],
        "development"
    );
    let out = run(
        true,
        "export --range last-week --format csv --fields start_time,duration_ms,app_name --output (Join-Path $PWD 'patina-week.csv')",
    );
    assert!(
        out.status.success() && root.join("patina-week.csv").is_file(),
        "{out:?}"
    );
    for ps in [true, false] {
        let out = run(ps, "activity titles --range 2025-03-04 --json");
        assert!(out.status.success(), "{out:?}");
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["data"]["items"][0]["title"], "工程进度");
        let out = run(ps, "activity summary --limit 0 --json");
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap()["error"],
            "invalid_input"
        );
    }
}

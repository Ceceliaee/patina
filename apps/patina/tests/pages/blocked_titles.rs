//! PATINA_BLOCKED_TITLES_CASE selects mixed, exact, absent, conflict, single or empty.
//! PATINA_BLOCKED_TITLES_COLD skips ANALYZE and the projection readiness check.
//! For a pre-split binary use PATINA_MEASURE_BINARY and PATINA_BLOCKED_TITLES_BASELINE=1.
use super::*;
use windows::{
    Win32::{
        Foundation::FILETIME,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ},
        },
    },
    core::Owned,
};

async fn seed_titles(path: &Path, case: &str) -> Result<(), Error> {
    let count = match case {
        "empty" => 0,
        "single" => 1,
        "exact" | "mixed" | "absent" | "conflict" => 9,
        _ => return Err(format!("unknown blocked titles case {case}").into()),
    };
    let mut db =
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(path)).await?;
    let mut tx = db.begin().await?;
    // Keep the large history outside the initial report. A single visible title
    // proves the report and its alias read have completed before opening the list.
    sqlx::raw_sql(
        "UPDATE settings SET value='0' WHERE key='tracking_paused';
         UPDATE sessions SET window_title='Warm report' WHERE exe_name='studio.exe';
         INSERT INTO session_title_samples(session_id,start_time,end_time,title)
             SELECT id,start_time,end_time,window_title FROM sessions WHERE exe_name='studio.exe';",
    )
    .execute(&mut *tx)
    .await?;
    let start = Local::now().timestamp_millis() - 30 * 86_400_000_i64;
    // Three of eighteen applications own rules. Repeated, identical title
    // strings in unrelated apps must not make the controls actionable.
    sqlx::query(
        "WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<149999)
         INSERT INTO sessions(exe_name,app_name,start_time,end_time,duration,window_title)
         SELECT printf('desk%02d.exe',i%18),printf('Desk %02d',i%18),
                ?1+i*5000,?1+i*5000+4000,4000,
                CASE WHEN ?3 AND i%18<3 THEN 'Other'
                     WHEN ?2 AND i%18=0 AND i/18%73=0 THEN 'Note 00 - Desk 00'
                     ELSE printf('Note %02d',i/18%73) END FROM n",
    )
    .bind(start)
    .bind(case == "mixed")
    .bind(case == "conflict")
    .execute(&mut *tx)
    .await?;
    sqlx::raw_sql(
        "INSERT INTO session_title_samples(session_id,start_time,end_time,title)
         SELECT id,start_time,end_time-2000*(id%3=0),window_title FROM sessions
         WHERE exe_name LIKE 'desk%' ORDER BY id;
         INSERT INTO session_title_samples(session_id,start_time,end_time,title)
         SELECT id,end_time-2000,end_time,'Other' FROM sessions WHERE exe_name LIKE 'desk%' AND id%3=0;
         INSERT INTO icon_cache(exe_name,icon_base64,last_updated)
         SELECT DISTINCT exe_name,'iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGNQSDjwH4QZYAwASvQI/dnllI8AAAAASUVORK5CYII=',1
         FROM sessions WHERE exe_name LIKE 'desk%';",
    )
    .execute(&mut *tx)
    .await?;
    for i in 0..count {
        let title = if case == "absent" { "Cleared" } else { "Note" };
        sqlx::query("INSERT INTO blocked_window_titles(app,title) VALUES(?,?)")
            .bind(format!("desk{:02}.exe", i / 3))
            .bind(format!("{title} {:02}", i % 3))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if env::var_os("PATINA_BLOCKED_TITLES_COLD").is_none() {
        // Model a populated, previously used database with current planner statistics.
        sqlx::query("ANALYZE").execute(&mut db).await?;
    }
    db.close().await?;
    Ok(())
}

fn resources(stage: &str, pids: [u32; 2], start: Instant) -> Result<(), Error> {
    let snapshot = unsafe { Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    let mut next = unsafe { Process32FirstW(*snapshot, &mut entry) };
    let mut seen = 0;
    while next.is_ok() {
        let pid = entry.th32ProcessID;
        if pids.contains(&pid) {
            let (mut created, mut exit, mut kernel, mut user) = Default::default();
            let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            let mut memory = PROCESS_MEMORY_COUNTERS {
                cb: size,
                ..Default::default()
            };
            unsafe {
                let handle = Owned::new(OpenProcess(
                    PROCESS_QUERY_INFORMATION | PROCESS_VM_READ,
                    false,
                    pid,
                )?);
                GetProcessTimes(*handle, &mut created, &mut exit, &mut kernel, &mut user)?;
                GetProcessMemoryInfo(*handle, &mut memory, size)?;
            }
            let cpu = ticks(kernel) + ticks(user);
            println!(
                "{}",
                json!({
                    "stage":stage, "pid":pid, "host":pid==pids[0], "created":ticks(created),
                    "elapsedMs":start.elapsed().as_millis(), "cpuMs":cpu as f64 / 10_000.,
                    "workingSet":memory.WorkingSetSize,"threads":entry.cntThreads,
                })
            );
            seen += 1;
        }
        next = unsafe { Process32NextW(*snapshot, &mut entry) };
    }
    assert_eq!(seen, 2, "both host and renderer must still be running");
    Ok(())
}

fn observe(d: &Driver, label: &str, mut ready: impl FnMut() -> bool) -> Result<(), Error> {
    let until = Instant::now() + Duration::from_secs(12);
    while !ready() {
        if Instant::now() > until {
            return Err(format!("timeout observing {label}, controls {:?}", names(d.hwnd)).into());
        }
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

fn visit(d: &Driver, case: &str, round: usize, baseline: bool, rapid: bool) -> Result<(), Error> {
    let title = if case == "absent" {
        "Cleared 00"
    } else {
        "Note 00"
    };
    let unblock = format!("Unblock · Desk 00 · {title}");
    let marker = if case == "empty" {
        "No blocked titles"
    } else {
        &unblock
    };
    let by_id = |id| d.find(UIA_AutomationIdPropertyId, id).is_some();
    let button = d.ready(UIA_NamePropertyId, "Blocked titles")?;
    let at = client_center(d.hwnd, &button)?;
    unsafe {
        PostMessageW(Some(d.hwnd), WM_MOUSEMOVE, WPARAM(0), at)?;
        PostMessageW(Some(d.hwnd), WM_LBUTTONDOWN, WPARAM(1), at)?;
    }
    let start = Instant::now();
    unsafe { PostMessageW(Some(d.hwnd), WM_LBUTTONUP, WPARAM(0), at)? };
    let ms = || start.elapsed().as_secs_f64() * 1000.;
    observe(d, marker, || {
        d.find(UIA_NamePropertyId, marker)
            .is_some_and(|row| unsafe {
                case == "empty" || row.CurrentIsEnabled().is_ok_and(|v| v.as_bool())
            })
    })?;
    let list_ms = ms();
    let mut icons_ms = None;
    let mut resolved_ms = None;
    if !rapid && case != "empty" {
        if baseline {
            // Before the split the list reply always includes the final state.
            resolved_ms = Some(list_ms);
        } else {
            observe(d, "blocked history settled", || {
                if by_id("blocked-history-ready") {
                    resolved_ms = Some(ms());
                    return true;
                }
                if icons_ms.is_none() && by_id("blocked-icons-ready") {
                    icons_ms = Some(ms());
                }
                by_id("blocked-history-error")
            })?;
            assert!(resolved_ms.is_some(), "history verification failed");
        }
        if !baseline && icons_ms.is_none() {
            observe(d, "blocked title icons", || by_id("blocked-icons-ready"))?;
            icons_ms = Some(ms());
        }
        let visible = if case == "single" { 1 } else { 7 };
        for i in 0..visible {
            let app = i / 3;
            let prefix = if case == "absent" { "Cleared" } else { "Note" };
            let action = format!("Clear records · Desk {app:02} · {prefix} {:02}", i % 3);
            let clear = d.ready(UIA_NamePropertyId, &action)?;
            assert_eq!(
                unsafe { clear.CurrentIsEnabled()?.as_bool() },
                !matches!(case, "absent" | "conflict"),
                "unexpected cleanup state in row {i}"
            );
        }
    }
    key(d.hwnd, 27)?;
    observe(d, "manager closed", || {
        d.find(UIA_NamePropertyId, marker).is_none()
    })?;
    println!(
        "{}",
        json!({
            "case":case, "baseline":baseline, "round":round, "rapid":rapid,
            "listMs":list_ms, "settledMs":resolved_ms, "additionalMs":resolved_ms.map(|v| v-list_ms),
            "iconsObservedMs":icons_ms,
        })
    );
    Ok(())
}

#[test]
#[ignore = "isolated desktop: blocked title list and history button timing"]
fn blocked_titles_latency() -> Result<(), Error> {
    let Some((_com, root)) = page_workspace()? else {
        return Ok(());
    };
    let case = env::var("PATINA_BLOCKED_TITLES_CASE").unwrap_or_else(|_| "mixed".to_owned());
    let baseline = env::var("PATINA_BLOCKED_TITLES_BASELINE").as_deref() == Ok("1");
    let rounds = env::var("PATINA_BLOCKED_TITLES_ROUNDS")
        .ok()
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(21);
    assert!((1..=51).contains(&rounds));
    let dir = root.path().join(patina::PROFILE_DIRECTORY);
    fs::create_dir(&dir)?;
    let path = dir.join("patina.db");
    seed(&path)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(seed_titles(&path, &case))?;
    write_foreground_fixture(root.path())?;
    let binary =
        env::var_os("PATINA_MEASURE_BINARY").unwrap_or_else(|| env!("CARGO_BIN_EXE_patina").into());
    let mut app = TestChild(
        Command::new(binary)
            .env("PATINA_PROFILE_PARENT", root.path())
            .env_remove("PATINA_DEV_SESSION")
            .env("PATINA_E2E", "1")
            .env("PATINA_E2E_DATA_ROOT", root.path())
            .env("PATINA_E2E_NATIVE_FIXTURE", "1")
            .arg("--today")
            .spawn()?,
    );
    let host = app.0.id();
    let tray = wait("tray", || window(host, w!("Patina Tray")))?;
    let hwnd = wait("main", || {
        children::find(host, |pid| window(pid, w!("Patina")))
    })?;
    let mut ui = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut ui)) };
    let d = Driver {
        ui: unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? },
        hwnd,
        log: tempfile::tempfile()?,
        start: Instant::now(),
        capture_icons: false,
    };
    d.ready(UIA_NamePropertyId, "View details for Studio")?;
    click(hwnd, "Data")?;
    click_visible_control(hwnd, &d.ready(UIA_NamePropertyId, "Titles")?)?;
    d.ready(UIA_NamePropertyId, "Title details ･ Warm report ･ Studio")?;
    let mut db = rt.block_on(SqliteConnection::connect_with(
        &SqliteConnectOptions::new().filename(&path).read_only(true),
    ))?;
    if env::var_os("PATINA_BLOCKED_TITLES_COLD").is_none() {
        wait("initial projections ready", || {
            rt.block_on(
                sqlx::query_scalar::<_, bool>(
                    "SELECT COUNT(*)=2 FROM read_model_state WHERE state='ready'
                 AND model_name IN ('app_catalog','activity_hourly')",
                )
                .fetch_one(&mut db),
            )
            .ok()
            .filter(|ready| *ready)
        })?;
    }
    let mut sample = || {
        let query = sqlx::query_scalar::<_, i64>(
            "SELECT CAST(value AS INTEGER) FROM settings WHERE key='__tracker_last_successful_sample_ms'
             AND EXISTS(SELECT 1 FROM sessions WHERE exe_name='fixture.exe' AND end_time IS NULL)",
        );
        rt.block_on(query.fetch_one(&mut db)).ok()
    };
    let before = wait("recording fixture active", &mut sample)?;
    resources("before", [host, ui], d.start)?;
    for round in 0..rounds {
        visit(&d, &case, round, baseline, false)?;
    }
    if matches!(case.as_str(), "mixed" | "absent") && rounds > 1 {
        for round in 0..3 {
            visit(&d, &case, round, baseline, true)?;
        }
        visit(&d, &case, rounds, baseline, false)?;
    }
    resources("after", [host, ui], d.start)?;
    if let Some(during) = sample() {
        println!(
            "recording advanced during interaction {} ms",
            during - before
        );
    }
    thread::sleep(Duration::from_secs(2));
    let after = wait("recorder advances", || sample().filter(|t| *t > before))?;
    resources("idle", [host, ui], d.start)?;
    if env::var_os("PATINA_BLOCKED_TITLES_LONG_IDLE").is_some() {
        thread::sleep(Duration::from_secs(30));
        resources("extended", [host, ui], d.start)?;
    }
    println!("recording advanced {} ms", after - before);
    command(tray, 2)?;
    assert!(wait("host stopped", || app.0.try_wait().ok().flatten())?.success());
    Ok(())
}

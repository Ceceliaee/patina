//! Set PATINA_MEASURE_DESKTOP, PATINA_MEASURE_HOST_PID and PATINA_MEASURE_OUTPUT to bind
//! both invocations to the same isolated host and evidence directory. Run with
//! PATINA_MEASURE_TRAY_ACTION=arm when closing, then resume when the host is needed again.
//! Use an English synthetic profile on the default subpages. PATINA_MEASURE_RANK_ROW
//! names today's expected app (Studio by default). An empty value selects an empty fixture.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use windows::{
    Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    core::Owned,
};

const PAGES: [&str; 7] = [
    "Today",
    "History",
    "Data",
    "Classification",
    "Plugins",
    "Settings",
    "About",
];

#[derive(Deserialize, Serialize, PartialEq, Eq)]
struct Process {
    pid: u32,
    created: u64,
}

impl Process {
    fn read(pid: u32) -> Result<Self, Error> {
        let handle =
            unsafe { Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?) };
        let (mut created, mut exit, mut kernel, mut user) = Default::default();
        unsafe { GetProcessTimes(*handle, &mut created, &mut exit, &mut kernel, &mut user)? };
        Ok(Self {
            pid,
            created: (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime),
        })
    }
}

#[derive(Deserialize, Serialize)]
struct Residence {
    desktop: String,
    host: Process,
    ui: Process,
    mini: bool,
    image_sha256: String,
    page: String,
    close_utc: chrono::DateTime<Utc>,
    tray_utc: chrono::DateTime<Utc>,
    tray_interrupt_ms: u64,
    tray_sleep_ms: u64,
}

fn main_window(host: u32) -> Option<(u32, HWND)> {
    children::find(host, |pid| {
        window(pid, w!("Patina"))
            .filter(|hwnd| unsafe { IsWindowVisible(*hwnd).as_bool() })
            .map(|hwnd| (pid, hwnd))
    })
}

fn title(d: &Driver) -> Option<String> {
    let el = d.find(UIA_AutomationIdPropertyId, "page-title")?;
    unsafe { el.CurrentName().ok().map(|name| name.to_string()) }
}

fn observe<T>(label: &str, mut read: impl FnMut() -> Option<T>) -> Result<T, Error> {
    let since = Instant::now();
    loop {
        if let Some(found) = read() {
            return Ok(found);
        }
        if since.elapsed() > Duration::from_secs(8) {
            return Err(format!("timed out observing {label}").into());
        }
        thread::sleep(Duration::from_millis(4));
    }
}

fn ready(d: &Driver, page: &str, row: &str, day: &str) -> Result<Instant, Error> {
    let chart = format!("overview-trend-{day}");
    let detail = format!("View details for {row}");
    let (property, marker, action) = match page {
        "Today" if row.is_empty() => (UIA_NamePropertyId, "No records today", None),
        "History" if row.is_empty() => (UIA_NamePropertyId, "No records for this day", None),
        "Today" | "History" => (UIA_NamePropertyId, detail.as_str(), None),
        "Data" => (UIA_AutomationIdPropertyId, chart.as_str(), Some("Details")),
        "Classification" if row.is_empty() => {
            (UIA_NamePropertyId, "No apps match the current filter", None)
        }
        "Classification" => (UIA_NamePropertyId, "Edit app name", None),
        "Plugins" => (
            UIA_NamePropertyId,
            "Plugin management",
            Some("Plugin settings"),
        ),
        "Settings" => (UIA_NamePropertyId, "+ Activity hold time", None),
        "About" => (UIA_NamePropertyId, "Not checked", Some("Feedback")),
        _ => return Err(format!("unknown page: {page}").into()),
    };
    let enabled = |key, name: &str| {
        observe(name, || {
            d.find(key, name)
                .filter(|el| unsafe { el.CurrentIsEnabled().is_ok_and(|value| value.as_bool()) })
        })
    };
    enabled(property, marker)?;
    let content = Instant::now();
    if let Some(action) = action {
        enabled(UIA_NamePropertyId, action)?;
    }
    Ok(content)
}

fn arm(d: &mut Driver, desktop: String, host: Process, state: &Path) -> Result<(), Error> {
    let (pid, hwnd) = main_window(host.pid).ok_or("expected an open test main window")?;
    let ui = Process::read(pid)?;
    d.hwnd = hwnd;
    let page = observe("landing title before close", || {
        title(d).filter(|s| PAGES.contains(&s.as_str()))
    })?;
    let executable =
        patina_test_support::process::executable_path(host.pid).ok_or("host image unavailable")?;
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(executable)?, &mut hash)?;
    let image_sha256 = format!("{:x}", hash.finalize());
    // Reserve the state before closing so a second arm cannot disturb the same sample.
    let output = fs::File::create_new(state)?;
    let close_utc = Utc::now();
    unsafe {
        PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    }
    observe("main closed", || {
        main_window(host.pid).is_none().then_some(())
    })?;
    let tray_utc = Utc::now();
    let tray_interrupt_ms = unsafe { QueryInterruptTimePrecise() } / 10_000;
    let tray_sleep_ms = system_sleep_ms();
    let mini = window(pid, w!("Patina Mini")).is_some();
    if !mini {
        observe("window process retired", || {
            children::children(host.pid)
                .ok()
                .filter(|ids| !ids.contains(&pid))
        })?;
    }
    let residence = Residence {
        desktop,
        host,
        ui,
        mini,
        image_sha256,
        page,
        close_utc,
        tray_utc,
        tray_interrupt_ms,
        tray_sleep_ms,
    };
    serde_json::to_writer_pretty(output, &residence)?;
    d.event("tray", json!(residence))
}

fn resume(d: &mut Driver, tray: HWND, state: Residence, row: &str) -> Result<(), Error> {
    let host = state.host.pid;
    let reopened = Utc::now();
    let residence_ms = (unsafe { QueryInterruptTimePrecise() } / 10_000)
        .checked_sub(state.tray_interrupt_ms)
        .ok_or("interrupt clock reset")?;
    let sleep_ms = system_sleep_ms().saturating_sub(state.tray_sleep_ms);
    let open = Instant::now();
    unsafe {
        PostMessageW(
            Some(tray),
            WM_APP + 1,
            WPARAM(0),
            LPARAM(windows::Win32::UI::Shell::NIN_SELECT as isize),
        )?;
    }
    let (pid, hwnd) = observe("reopened main", || main_window(host))?;
    let visible_ms = open.elapsed().as_secs_f64() * 1000.;
    let ui = Process::read(pid)?;
    d.hwnd = hwnd;
    let day = Local::now().date_naive().to_string();
    let landing = observe("landing title", || {
        title(d).filter(|s| PAGES.contains(&s.as_str()))
    })?;
    let order: Vec<_> = PAGES
        .into_iter()
        .filter(|page| *page != landing)
        .chain(std::iter::once(landing.as_str()))
        .collect();
    // Only locate the first click before the landing body is ready.
    let first = client_center(hwnd, &d.ready(UIA_NamePropertyId, order[0])?)?;
    ready(d, &landing, row, &day)?;
    let landing_ready = Instant::now();
    d.event(
        "reopened",
        json!({
            "ui":ui, "previous":state, "reusedUi":ui==state.ui, "reopenUtc":reopened,
            "trayMs":residence_ms, "sleepMs":sleep_ms, "windowVisibleMs":visible_ms,
            "landingReadyMs":landing_ready.duration_since(open).as_secs_f64()*1000.,
            "landing":landing, "day":day, "fixtureRow":row
        }),
    )?;
    let mut first_lap = Vec::new();
    for lap in 1..=2 {
        for (slot, &page) in order.iter().enumerate() {
            let xy = if lap == 1 && slot == 0 {
                first
            } else {
                client_center(hwnd, &d.ready(UIA_NamePropertyId, page)?)?
            };
            unsafe {
                PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), xy)?;
                PostMessageW(Some(hwnd), WM_LBUTTONDOWN, WPARAM(1), xy)?;
            }
            let release_utc = Utc::now();
            let release = Instant::now();
            unsafe {
                PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), xy)?;
            }
            observe(page, || title(d).filter(|value| value == page))?;
            let title_ms = release.elapsed().as_secs_f64() * 1000.;
            let content = ready(d, page, row, &day)?;
            let ready_ms = release.elapsed().as_secs_f64() * 1000.;
            let delta = if lap == 1 {
                first_lap.push(ready_ms);
                None
            } else {
                Some(first_lap[slot] - ready_ms)
            };
            d.event("visit", json!({
                "lap":lap, "slot":slot+1, "page":page,
                "firstVisit":lap==1 && page!=landing, "returnedToLanding":page==landing,
                "releaseUtc":release_utc, "sinceLandingReadyMs":release.duration_since(landing_ready).as_secs_f64()*1000.,
                "releaseMs":release.duration_since(d.start).as_secs_f64()*1000.,
                "titleMs":title_ms, "uiaContentMs":content.duration_since(release).as_secs_f64()*1000.,
                "uiaReadyMs":ready_ms, "lap1MinusLap2Ms":delta
            }))?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "on-demand measurement of an existing host on a named isolated test desktop"]
fn tray_navigation() -> Result<(), Error> {
    let desktop = env::var("PATINA_MEASURE_DESKTOP")?;
    if !patina_test_support::run_case_on_desktop(&desktop)? {
        return Ok(());
    }
    let action = env::var("PATINA_MEASURE_TRAY_ACTION")?;
    let pid = env::var("PATINA_MEASURE_HOST_PID")?.parse()?;
    let tray =
        window(pid, w!("Patina Tray")).ok_or("no tray for this host on the selected desktop")?;
    let host = Process::read(pid)?;
    let out =
        PathBuf::from(env::var_os("PATINA_MEASURE_OUTPUT").ok_or("missing measurement directory")?);
    let path = out.join("residence.json");
    fs::create_dir_all(&out)?;
    let state = match action.as_str() {
        "arm" => None,
        "resume" => {
            let state: Residence = serde_json::from_reader(fs::File::open(&path)?)?;
            if state.desktop != desktop || state.host != host {
                return Err("desktop or host generation changed".into());
            }
            if main_window(pid).is_some() {
                return Err("host already has a visible main window".into());
            }
            Some(state)
        }
        _ => return Err("expected arm or resume".into()),
    };
    let _com = ComApartment::init()?;
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut d = Driver {
        ui: unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? },
        hwnd: HWND::default(),
        log: fs::File::create_new(out.join(if state.is_some() {
            "visits.jsonl"
        } else {
            "arm.jsonl"
        }))?,
        start: Instant::now(),
        capture_icons: false,
    };
    if let Some(state) = state {
        let row = env::var("PATINA_MEASURE_RANK_ROW").unwrap_or_else(|_| "Studio".to_owned());
        resume(&mut d, tray, state, &row)
    } else {
        arm(&mut d, desktop, host, &path)
    }
}

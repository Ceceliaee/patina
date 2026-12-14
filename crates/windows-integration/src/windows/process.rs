use std::process::{Child, Command};
use std::sync::RwLock;

// A handle list limits what a probe inherits, but its temporarily inheritable
// pipe ends could still escape to a concurrent Command. Only ordinary spawns
// need exclusive access. Never hold this lock while exchanging messages.
static INHERITANCE: RwLock<()> = RwLock::new(());

/// Start a host child without inheriting another child's temporary pipe ends.
pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    with_inherited_handles(|| command.spawn())
}

/// Check the final launch condition inside the same critical section as spawn.
/// The callback must not wait for the child or start another guarded launch.
pub fn with_inherited_handles<T>(launch: impl FnOnce() -> T) -> T {
    let _guard = INHERITANCE.write().unwrap_or_else(|e| e.into_inner());
    launch()
}

#[cfg(feature = "sampling")]
pub(super) fn with_handle_list<T>(launch: impl FnOnce() -> T) -> T {
    let _guard = INHERITANCE.read().unwrap_or_else(|e| e.into_inner());
    launch()
}

#[cfg(all(test, feature = "sampling"))]
#[test]
fn ordinary_spawn_does_not_inherit_probe_pipe_ends() {
    use std::io::{self, Read, Write};
    use std::os::windows::{io::AsRawHandle, process::CommandExt};
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;
    use windows::Win32::{
        Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0},
        System::Threading::{WaitForSingleObject, CREATE_NO_WINDOW},
    };

    const CHILD: &str = "PATINA_TEST_PIPE_INHERITANCE_CHILD";
    const OBSERVED: &str = "probe pipes closed";
    const LIMIT: Duration = Duration::from_secs(5);
    if std::env::var_os(CHILD).is_some() {
        // A leaked writer would keep our own stdin open indefinitely.
        let (done, result) = mpsc::channel();
        thread::spawn(move || {
            let _ = done.send(io::stdin().read(&mut [0]));
        });
        assert_eq!(result.recv_timeout(LIMIT).unwrap().unwrap(), 0);
        assert!(io::stderr().write_all(b"x").is_err(), "leaked reader");
        println!("{OBSERVED}");
        return;
    }

    let (stdin, probe_output) = io::pipe().unwrap();
    let (probe_input, stderr) = io::pipe().unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", thread::current().name().unwrap(), "--nocapture"])
        .env(CHILD, "1")
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(stderr);
    let (starting, started) = mpsc::channel();
    let (created, child) = mpsc::channel();
    let early = with_handle_list(|| {
        // Hold both temporary child ends across a competing ordinary launch.
        for raw in [probe_input.as_raw_handle(), probe_output.as_raw_handle()] {
            unsafe {
                SetHandleInformation(HANDLE(raw), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)
            }
            .unwrap();
        }
        thread::spawn(move || {
            starting.send(()).unwrap();
            let _ = created.send(spawn(&mut command));
        });
        started.recv_timeout(LIMIT).unwrap();
        let early = child.recv_timeout(Duration::from_millis(100));
        drop((probe_input, probe_output));
        early
    });
    let blocked = matches!(early, Err(mpsc::RecvTimeoutError::Timeout));
    let mut child = early
        .or_else(|_| child.recv_timeout(LIMIT))
        .unwrap()
        .unwrap();
    let handle = HANDLE(child.as_raw_handle());
    if unsafe { WaitForSingleObject(handle, 10_000) } != WAIT_OBJECT_0 {
        let _ = child.kill();
        let _ = unsafe { WaitForSingleObject(handle, 1_000) };
        panic!("pipe inheritance child failed to exit");
    }
    assert!(blocked, "ordinary spawn overlapped inheritable handles");
    let report = child.wait_with_output().unwrap();
    assert!(
        report.status.success() && String::from_utf8_lossy(&report.stdout).contains(OBSERVED),
        "child did not observe EOF and a closed reader"
    );
}

use patina_desktop_protocol::PreviewPlacement;
use serde::{Deserialize, Serialize};
use std::{env, fs, io, path::PathBuf};
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        WindowsAndMessaging::*,
    },
};

#[derive(Default, Serialize, Deserialize)]
pub struct PreviewWindows {
    pub main: Option<PreviewPlacement>,
    pub mini: bool,
    pub mini_foreground_input: Option<u32>,
}

fn snapshot_path() -> Option<PathBuf> {
    env::var_os("PATINA_DEV_SESSION").map(|dir| PathBuf::from(dir).join("windows.json"))
}

fn last_input() -> Option<u32> {
    let mut input = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetLastInputInfo(&mut input) }
        .as_bool()
        .then_some(input.dwTime)
}

pub fn still_foreground(input: Option<u32>) -> bool {
    input.is_some() && input == last_input()
}

fn stack_neighbor(hwnd: HWND) -> Option<u32> {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid != 0
            && pid != std::process::id()
            && IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize == 0)
            .then_some(pid)
    }
}

impl PreviewWindows {
    pub fn load() -> io::Result<Option<Self>> {
        let Some(path) = snapshot_path() else {
            return Ok(None);
        };
        match fs::read(path) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        if let Some(path) = snapshot_path() {
            let pending = path.with_extension("tmp");
            fs::write(&pending, serde_json::to_vec(self)?)?;
            fs::rename(pending, path)?;
        }
        Ok(())
    }

    #[cfg(debug_assertions)]
    pub(crate) fn capture(main: Option<HWND>, mini: Option<HWND>) -> Self {
        let foreground = unsafe { GetForegroundWindow() };
        let input = last_input();
        if !foreground.is_invalid()
            && (main == Some(foreground) || mini == Some(foreground))
            && let Some(launcher) = env::var("PATINA_DEV_LAUNCHER_PID")
                .ok()
                .and_then(|s| s.parse::<u32>().ok())
            && launcher != u32::MAX
        {
            let _ = unsafe { AllowSetForegroundWindow(launcher) };
        }
        let main = main.and_then(|hwnd| {
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as _,
                ..Default::default()
            };
            unsafe { GetWindowPlacement(hwnd, &mut placement) }.ok()?;
            let rect = placement.rcNormalPosition;
            let window_above = unsafe { GetWindow(hwnd, GW_HWNDPREV) }
                .ok()
                .and_then(|h| stack_neighbor(h).map(|pid| (h.0 as usize, pid)));
            let mut outer = RECT::default();
            let maximized_bounds = (unsafe { IsZoomed(hwnd) }.as_bool()
                && unsafe { GetWindowRect(hwnd, &mut outer) }.is_ok())
            .then_some([outer.left, outer.top, outer.right, outer.bottom]);
            Some(PreviewPlacement {
                normal: [rect.left, rect.top, rect.right, rect.bottom],
                minimized: unsafe { IsIconic(hwnd) }.as_bool(),
                maximized: unsafe { IsZoomed(hwnd) }.as_bool()
                    || placement.flags.contains(WPF_RESTORETOMAXIMIZED),
                maximized_bounds,
                window_above,
                foreground_input: (hwnd == foreground).then_some(input).flatten(),
            })
        });
        Self {
            main,
            mini: mini.is_some(),
            mini_foreground_input: mini.filter(|h| *h == foreground).and(input),
        }
    }
}

pub(crate) fn present(hwnd: HWND, saved: PreviewPlacement) -> windows::core::Result<()> {
    let [left, top, right, bottom] = saved.normal;
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as _,
        rcNormalPosition: RECT {
            left,
            top,
            right,
            bottom,
        },
        flags: if saved.maximized {
            WPF_RESTORETOMAXIMIZED
        } else {
            Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let focus = !saved.minimized && still_foreground(saved.foreground_input);
        placement.showCmd = if saved.minimized {
            SW_SHOWMINNOACTIVE
        } else if focus && saved.maximized {
            SW_SHOWMAXIMIZED
        } else if focus {
            SW_SHOWNORMAL
        } else {
            SW_HIDE
        }
        .0 as _;
        SetWindowPlacement(hwnd, &placement)?;
        if focus {
            let _ = SetForegroundWindow(hwnd);
        } else if !saved.minimized {
            let passive = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let above = saved
                .window_above
                .and_then(|(raw, pid)| {
                    let hwnd = HWND(raw as _);
                    (stack_neighbor(hwnd) == Some(pid)).then_some(hwnd)
                })
                .unwrap_or(HWND_BOTTOM);
            let (x, y, width, height, flags) =
                if let Some([x, y, right, bottom]) = saved.maximized_bounds {
                    // SW_SHOWMAXIMIZED activates the window. Keep its saved restore rectangle
                    // and show the maximized frame behind other apps in one position change.
                    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                    SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_MAXIMIZE.0 as isize);
                    (
                        x,
                        y,
                        right.saturating_sub(x),
                        bottom.saturating_sub(y),
                        passive | SWP_FRAMECHANGED,
                    )
                } else {
                    (0, 0, 0, 0, passive | SWP_NOMOVE | SWP_NOSIZE)
                };
            let show = |after| SetWindowPos(hwnd, Some(after), x, y, width, height, flags);
            if let Err(error) = show(above) {
                if above == HWND_BOTTOM {
                    return Err(error);
                }
                show(HWND_BOTTOM)?;
            }
        }
    }
    Ok(())
}

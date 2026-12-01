use super::{HWND, icon_data};
use std::{cell::Cell, io::Cursor};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::UI::{Shell::*, WindowsAndMessaging::*};
use windows::core::{Error, Result};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Appearance {
    light_taskbar: Option<bool>,
    paused: bool,
    side: i32,
}

impl Appearance {
    fn bundle(self) -> &'static [u8] {
        match (self.light_taskbar, self.paused) {
            (Some(true), false) => include_bytes!(concat!(
                env!("PATINA_ICON_DIR"),
                "/tray/on-light-active.ico"
            )),
            (Some(true), true) => include_bytes!(concat!(
                env!("PATINA_ICON_DIR"),
                "/tray/on-light-paused.ico"
            )),
            (Some(false), false) => {
                include_bytes!(concat!(env!("PATINA_ICON_DIR"), "/tray/on-dark-active.ico"))
            }
            (Some(false), true) => {
                include_bytes!(concat!(env!("PATINA_ICON_DIR"), "/tray/on-dark-paused.ico"))
            }
            (None, _) => include_bytes!(env!("PATINA_SHELL_ICON")),
        }
    }

    fn load(self) -> Result<HICON> {
        let bundle = ico::IconDir::read(Cursor::new(self.bundle()))
            .map_err(|e| Error::new(E_INVALIDARG, e.to_string()))?;
        let side = self.side as u32;
        let frame = bundle
            .entries()
            .iter()
            .min_by_key(|entry| {
                (
                    entry.width().abs_diff(side),
                    std::cmp::Reverse(entry.width()),
                )
            })
            .ok_or_else(|| Error::new(E_INVALIDARG, "Empty tray icon"))?;
        unsafe {
            CreateIconFromResourceEx(
                frame.data(),
                true,
                0x30000,
                self.side,
                self.side,
                LR_DEFAULTCOLOR,
            )
        }
    }
}

pub(super) fn light_taskbar() -> Option<bool> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .ok()?
        .get_value::<u32, _>("SystemUsesLightTheme")
        .ok()
        .map(|v| v != 0)
}

pub(super) struct TrayIcon {
    appearance: Cell<Appearance>,
    handle: Cell<HICON>,
}

impl TrayIcon {
    pub(super) fn new(paused: bool) -> Result<Self> {
        let appearance = Appearance {
            light_taskbar: light_taskbar(),
            paused,
            side: unsafe { GetSystemMetrics(SM_CXSMICON) }.max(1),
        };
        Ok(Self {
            handle: Cell::new(appearance.load()?),
            appearance: Cell::new(appearance),
        })
    }

    pub(super) fn handle(&self) -> HICON {
        self.handle.get()
    }

    pub(super) fn update(
        &self,
        hwnd: HWND,
        visible: bool,
        light: Option<bool>,
        paused: bool,
    ) -> Result<()> {
        let old = self.appearance.get();
        let next = Appearance {
            light_taskbar: light.or(old.light_taskbar),
            paused,
            side: unsafe { GetSystemMetrics(SM_CXSMICON) }.max(1),
        };
        if next == old {
            return Ok(());
        }
        let handle = next.load()?;
        unsafe {
            if visible {
                let mut entry = icon_data(hwnd, handle);
                entry.uFlags = NIF_ICON;
                if let Err(error) = Shell_NotifyIconW(NIM_MODIFY, &entry).ok() {
                    let _ = DestroyIcon(handle);
                    return Err(error);
                }
            }
            let _ = DestroyIcon(self.handle.replace(handle));
        }
        self.appearance.set(next);
        Ok(())
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.handle.get());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_taskbar_and_recording_state_loads_a_distinct_windows_icon() {
        let mut assets = std::collections::HashSet::new();
        for light_taskbar in [Some(false), Some(true)] {
            for paused in [false, true] {
                let appearance = Appearance {
                    light_taskbar,
                    paused,
                    side: 20,
                };
                assert!(assets.insert(appearance.bundle()));
                let bundle = ico::IconDir::read(Cursor::new(appearance.bundle())).unwrap();
                for side in [16, 20, 24, 28, 32, 36, 40, 48, 56, 64] {
                    let frame = bundle.entries().iter().find(|e| e.width() == side).unwrap();
                    assert_eq!(frame.height(), side);
                    let handle = Appearance {
                        side: side as i32,
                        ..appearance
                    }
                    .load()
                    .unwrap();
                    unsafe { DestroyIcon(handle).unwrap() };
                }
            }
        }
        let icon = TrayIcon::new(false).unwrap();
        icon.update(HWND::default(), false, Some(false), false)
            .unwrap();
        icon.update(HWND::default(), false, None, true).unwrap();
        assert_eq!(icon.appearance.get().light_taskbar, Some(false));
        assert!(icon.appearance.get().paused);
    }
}

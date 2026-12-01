use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        UI::WindowsAndMessaging::{
            ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON,
            SM_CYICON, SM_CYSMICON, SendMessageW, WM_SETICON,
        },
    },
    core::{PCWSTR, Result},
};

pub(super) fn set_window_icons(hwnd: HWND) -> Result<()> {
    // Group 1 is the executable's brand icon. Group 2 identifies this build on the taskbar.
    let taskbar_group = PCWSTR(2 as _);
    let module = unsafe { GetModuleHandleW(None)? };
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    for (kind, width, height) in [
        (ICON_BIG, SM_CXICON, SM_CYICON),
        (ICON_SMALL, SM_CXSMICON, SM_CYSMICON),
    ] {
        unsafe {
            let icon = LoadImageW(
                Some(module.into()),
                taskbar_group,
                IMAGE_ICON,
                GetSystemMetricsForDpi(width, dpi),
                GetSystemMetricsForDpi(height, dpi),
                LR_SHARED,
            )?;
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(kind as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
    }
    Ok(())
}

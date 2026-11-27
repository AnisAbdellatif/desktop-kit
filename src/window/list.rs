use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindowVisible};
use windows::core::BOOL;

use super::{WindowInfo, describe, foreground_hwnd, title};

fn cloaked(h: HWND) -> bool {
    let mut c = 0u32;
    let ok =
        unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut u32 as *mut c_void, 4) };
    ok.is_ok() && c != 0
}

unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> BOOL {
    unsafe { (*(lp.0 as *mut Vec<HWND>)).push(h) };
    true.into()
}

/// Visible, titled, uncloaked top-level windows on this thread's desktop, front first.
pub fn list() -> Vec<WindowInfo> {
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut Vec<HWND> as isize));
    }
    let fg = foreground_hwnd();
    all.into_iter()
        .filter(|&h| unsafe { IsWindowVisible(h).as_bool() } && !cloaked(h))
        .filter(|&h| !title(h).is_empty())
        .map(|h| describe(h, fg))
        .collect()
}

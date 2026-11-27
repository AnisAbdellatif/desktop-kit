//! Top-level windows (Windows): list, inspect, focus, minimize / maximize / restore / close.
//! `hwnd` is an `i64` in the API so consumers need no `windows` import.

use std::ffi::c_void;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsZoomed, PostMessageW, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, ShowWindow,
    WM_CLOSE,
};
use windows::core::PWSTR;

use crate::{Error, Result, error};

mod focus;
mod list;

pub use focus::focus;
pub use list::list;

/// A top-level window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: i64,
    pub title: String,
    pub class: String,
    pub pid: u32,
    /// Executable file name, empty if it cannot be read.
    pub process: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub focused: bool,
    pub minimized: bool,
    pub maximized: bool,
}

/// What `act` does to a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Minimize,
    Maximize,
    Restore,
    Close,
}

pub(crate) fn hwnd(v: i64) -> HWND {
    HWND(v as isize as *mut c_void)
}

pub(crate) fn id(h: HWND) -> i64 {
    h.0 as isize as i64
}

pub(crate) fn foreground_hwnd() -> HWND {
    unsafe { GetForegroundWindow() }
}

fn title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn class(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub(crate) fn class_of_foreground() -> String {
    class(foreground_hwnd())
}

fn pid(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    r
}

/// Executable file name of `pid`; `None` if it can't be opened.
pub fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
                .is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Some(path.rsplit('\\').next().unwrap_or("").to_string())
    }
}

pub(crate) fn describe(h: HWND, fg: HWND) -> WindowInfo {
    let (r, pid) = (rect(h), pid(h));
    WindowInfo {
        hwnd: id(h),
        title: title(h),
        class: class(h),
        pid,
        process: process_name(pid).unwrap_or_default(),
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
        focused: h == fg,
        minimized: unsafe { IsIconic(h).as_bool() },
        maximized: unsafe { IsZoomed(h).as_bool() },
    }
}

fn exists(h: HWND) -> Result<()> {
    if unsafe { IsWindow(Some(h)).as_bool() } {
        Ok(())
    } else {
        Err(Error::NotFound("no such window".into()))
    }
}

/// One window by handle; `NotFound` unless it exists.
pub fn info(hwnd: i64) -> Result<WindowInfo> {
    let h = self::hwnd(hwnd);
    exists(h)?;
    Ok(describe(h, foreground_hwnd()))
}

/// The foreground window, if any.
pub fn foreground() -> Option<WindowInfo> {
    let fg = foreground_hwnd();
    (!fg.0.is_null()).then(|| describe(fg, fg))
}

/// Minimizes, maximizes, restores or closes (posts WM_CLOSE to) a window.
pub fn act(hwnd: i64, a: Action) -> Result<()> {
    let h = self::hwnd(hwnd);
    exists(h)?;
    match a {
        Action::Minimize => unsafe { _ = ShowWindow(h, SW_MINIMIZE) },
        Action::Maximize => unsafe { _ = ShowWindow(h, SW_MAXIMIZE) },
        Action::Restore => unsafe { _ = ShowWindow(h, SW_RESTORE) },
        Action::Close => unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }
            .map_err(|e| error::os("PostMessage", e))?,
    }
    Ok(())
}

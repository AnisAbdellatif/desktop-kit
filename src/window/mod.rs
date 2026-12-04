//! Top-level windows (Windows, X11, macOS): list, inspect, focus, minimize / maximize / restore / close.
//! `hwnd` is an `i64` in the API (an X window id on X11) so consumers need no OS-crate import.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{act, focus, foreground, info, list, process_name};
#[cfg(all(windows, feature = "uia"))]
pub(crate) use windows::{foreground_hwnd, hwnd};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{act, focus, foreground, info, list, process_name};
#[cfg(all(target_os = "macos", feature = "uia"))]
pub(crate) use macos::{ax_window, foreground_hwnd};

#[cfg(target_os = "linux")]
mod x11;
#[cfg(any(target_os = "linux", test))]
mod x11_parse;
#[cfg(target_os = "linux")]
pub use x11::{act, focus, foreground, info, list, process_name};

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

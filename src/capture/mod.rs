//! Screen capture in physical pixels: GDI `BitBlt` on Windows, `GetImage` on X11, CoreGraphics on macOS (needs Screen Recording,
//! see `permitted`; the main display only).
//! No lock check here: callers ask `session::state()` first. Wayland needs the desktop portal
//! (a permission prompt), which is not done.

use crate::Result;
use crate::image::Frame;

/// A rectangle in virtual-screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "macos")]
pub use macos::{permitted, request};
#[cfg(windows)]
mod windows;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11;

/// The pixels of `r`, top-down.
pub fn grab(r: Rect) -> Result<Frame> {
    #[cfg(windows)]
    return windows::grab(r);
    #[cfg(all(unix, not(target_os = "macos")))]
    return x11::grab(r);
    #[cfg(target_os = "macos")]
    return macos::grab(r);
    #[cfg(not(any(windows, unix)))]
    {
        let _ = r;
        Err(crate::Error::Unsupported(
            "screen capture is not implemented on this OS",
        ))
    }
}

/// All monitors together (Windows) or the root window (X11); empty where capture is unsupported.
pub fn virtual_screen() -> Rect {
    #[cfg(windows)]
    return windows::virtual_screen();
    #[cfg(all(unix, not(target_os = "macos")))]
    return x11::virtual_screen();
    #[cfg(target_os = "macos")]
    return macos::virtual_screen();
    #[cfg(not(any(windows, unix)))]
    Rect {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    }
}

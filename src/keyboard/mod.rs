//! Keyboard layouts (Windows) and the X11 layout (Linux).

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{foreground_hkl, layouts, set_layout};

#[cfg(any(target_os = "linux", test))]
mod x11;
#[cfg(target_os = "linux")]
pub use x11::xkb;

//! Synthetic input: `SendInput` on Windows, CGEvent on macOS (needs Accessibility permission),
//! XTEST on Linux X11 (`paste` only).

// Pure, so it is also compiled (and tested) on hosts that never run it.
#[cfg(any(target_os = "macos", test))]
mod combo;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod x11;

#[cfg(windows)]
pub use crate::win_keys::tap;
#[cfg(target_os = "macos")]
pub use macos::{click, key, request_trust, scroll, trusted, type_text};
#[cfg(windows)]
pub use windows::{paste, type_text};
#[cfg(target_os = "linux")]
pub use x11::paste;

/// Cmd+V in the focused window (needs Accessibility permission).
#[cfg(target_os = "macos")]
pub fn paste() -> crate::Result<()> {
    key("cmd-v")
}

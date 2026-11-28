//! Synthetic input: `SendInput` on Windows, CGEvent on macOS (needs Accessibility permission).

// Pure, so it is also compiled (and tested) on hosts that never run it.
#[cfg(any(target_os = "macos", test))]
mod combo;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::{click, key, request_trust, scroll, trusted, type_text};
#[cfg(windows)]
pub use windows::{tap, type_text};

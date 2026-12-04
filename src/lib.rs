//! OS capabilities for remote-desktop helpers, as plain function calls with plain return types.
//! No transport, auth, JSON API, policy or threads. See the README for what runs where.

#[cfg(target_os = "macos")]
pub(crate) mod ax;
mod error;

pub mod capture;
#[cfg(feature = "clipboard")]
pub mod clipboard;
pub mod display;
pub mod image;
#[cfg(any(windows, target_os = "macos"))]
pub mod input;
#[cfg(any(windows, target_os = "linux"))]
pub mod keyboard;
pub mod process;
pub mod session;
#[cfg(feature = "system")]
pub mod system;
#[cfg(feature = "uia")]
pub mod uia;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub mod window;

pub use error::{Error, Result};

/// Whether the `clipboard` feature was enabled at compile time.
pub const HAS_CLIPBOARD: bool = cfg!(feature = "clipboard");

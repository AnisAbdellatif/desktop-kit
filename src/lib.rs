//! OS capabilities for remote-desktop helpers, as plain function calls with plain return types.
//! No transport, auth, JSON API, policy or threads. See the README for what runs where.

mod error;

pub mod capture;
pub mod display;
pub mod image;
#[cfg(windows)]
pub mod input;
#[cfg(any(windows, target_os = "linux"))]
pub mod keyboard;
pub mod process;
pub mod session;
#[cfg(feature = "system")]
pub mod system;
#[cfg(feature = "uia")]
pub mod uia;
#[cfg(any(windows, target_os = "linux"))]
pub mod window;

pub use error::{Error, Result};

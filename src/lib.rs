//! OS capabilities for remote-desktop helpers, as plain function calls with plain return types.
//! No transport, auth, JSON API, policy or threads. See the README for what runs where.

#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(all(target_os = "macos", feature = "window"))]
pub(crate) mod ax;
mod error;
#[cfg(all(
    target_os = "macos",
    any(
        feature = "capture",
        feature = "display",
        feature = "input",
        feature = "window"
    )
))]
mod macos_screen;
#[cfg(all(windows, any(feature = "input", feature = "window")))]
mod win_keys;

#[cfg(feature = "capture")]
pub mod capture;
#[cfg(feature = "clipboard")]
pub mod clipboard;
#[cfg(feature = "display")]
pub mod display;
pub mod image;
#[cfg(all(
    feature = "input",
    any(windows, target_os = "linux", target_os = "macos")
))]
pub mod input;
#[cfg(all(feature = "keyboard", any(windows, target_os = "linux")))]
pub mod keyboard;
#[cfg(feature = "process")]
pub mod process;
#[cfg(feature = "session")]
pub mod session;
#[cfg(feature = "system")]
pub mod system;
#[cfg(feature = "uia")]
pub mod uia;
#[cfg(all(
    feature = "window",
    any(windows, target_os = "linux", target_os = "macos")
))]
pub mod window;

pub use error::{Error, Result};

/// Which capabilities this build contains, for compile-time checks in consumers:
/// `const _: () = assert!(!desktop_kit::HAS_SYSTEM);` fails the build if Cargo's feature
/// unification turned `system` on.
pub const HAS_CAPTURE: bool = cfg!(feature = "capture");
pub const HAS_CLIPBOARD: bool = cfg!(feature = "clipboard");
pub const HAS_DISPLAY: bool = cfg!(feature = "display");
pub const HAS_INPUT: bool = cfg!(feature = "input");
pub const HAS_KEYBOARD: bool = cfg!(feature = "keyboard");
pub const HAS_PROCESS: bool = cfg!(feature = "process");
pub const HAS_SESSION: bool = cfg!(feature = "session");
pub const HAS_WINDOW: bool = cfg!(feature = "window");
pub const HAS_UIA: bool = cfg!(feature = "uia");
pub const HAS_SYSTEM: bool = cfg!(feature = "system");
pub const HAS_UAC: bool = cfg!(feature = "uac");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_implications() {
        const {
            assert!(!HAS_UAC || (HAS_SYSTEM && HAS_UIA));
            assert!(!HAS_UIA || HAS_WINDOW);
            assert!(!HAS_SYSTEM || (HAS_SESSION && HAS_PROCESS));
        }
    }
}

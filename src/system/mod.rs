//! Things only a SYSTEM process running in the user's session can do: attach to the input
//! desktop (lock screen, UAC), take the user's, admin or SYSTEM token, launch processes with
//! it. Never enable the `system` / `uac` features in a product that runs as the user.

pub mod cmdline;
#[cfg(windows)]
pub mod desktop;
#[cfg(windows)]
pub mod spawn;
#[cfg(unix)]
#[path = "spawn_linux.rs"]
pub mod spawn;
#[cfg(windows)]
pub mod token;
#[cfg(target_os = "linux")]
#[path = "token_linux.rs"]
pub mod token;
#[cfg(target_os = "macos")]
#[path = "token_macos.rs"]
pub mod token;
#[cfg(feature = "uac")]
pub mod uac;

/// Whose identity to launch with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// The logged-in user (Windows: their regular, filtered token).
    User,
    /// Windows: the user's elevated token, only for administrators. Linux: root with the
    /// session's environment.
    Admin,
    /// Windows: a copy of our own token (SYSTEM). Linux: root without a desktop environment.
    System,
}

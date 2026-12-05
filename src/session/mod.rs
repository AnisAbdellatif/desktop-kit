//! Whether the interactive session is usable; the Windows session/desktop ids and the Linux
//! graphical login.

/// Lock state of the interactive session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    /// Not known on this OS.
    Unknown,
    Active,
    /// The lock screen or another secure desktop is the input desktop.
    Locked,
}

#[cfg(windows)]
mod windows;
#[cfg(all(windows, feature = "system"))]
pub(crate) use windows::desktop_name;
#[cfg(windows)]
pub use windows::{console_session_id, current_session_id, input_desktop_name, state};

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Graphical, graphical, state};

#[cfg(any(target_os = "linux", all(unix, test)))]
pub(crate) mod display_env;
#[cfg(target_os = "linux")]
pub use display_env::RUN_DIR;

/// Lock state of the interactive session; always `Unknown` off Windows and Linux.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn state() -> SessionState {
    SessionState::Unknown
}

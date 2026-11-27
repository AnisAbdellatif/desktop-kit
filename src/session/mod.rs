//! Whether the interactive session is usable, and the Windows session/desktop ids.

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

/// Lock state of the interactive session; always `Unknown` off Windows.
#[cfg(not(windows))]
pub fn state() -> SessionState {
    SessionState::Unknown
}

//! The UAC consent prompt on the secure desktop: find it, read it, answer it. Works only in a
//! SYSTEM process in the user's session.

mod consent;

pub use consent::{Button, Consent, session_state};

#[cfg(windows)]
mod prompt;
#[cfg(windows)]
pub use prompt::{answer, inspect, pending, wait_for_prompt};

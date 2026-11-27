//! Things only a SYSTEM process running in the user's session can do: attach to the input
//! desktop (lock screen, UAC), take the user's, admin or SYSTEM token, launch processes with
//! it. Never enable the `system` / `uac` features in a product that runs as the user.

pub mod cmdline;
#[cfg(windows)]
pub mod desktop;
#[cfg(windows)]
pub mod spawn;
#[cfg(windows)]
pub mod token;
#[cfg(feature = "uac")]
pub mod uac;

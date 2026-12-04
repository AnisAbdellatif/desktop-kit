//! The identity of the user this process runs as (the helper is a LaunchAgent in the user's GUI
//! session). Running as another user needs root and is not supported.

use std::ffi::CStr;

pub use super::Who;
use crate::{Error, Result};

/// Who to run as, and the environment to run with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub uid: u32,
    pub gid: u32,
    pub user: String,
    pub home: String,
    pub env: Vec<(String, String)>,
}

/// The current user (`User` only: `Admin` and `System` are `Unsupported`).
pub fn for_session(who: Who) -> Result<Identity> {
    if who != Who::User {
        return Err(Error::Unsupported(
            "as=admin and as=system are not supported on macOS: use as=user",
        ));
    }
    let p = unsafe { libc::getpwuid(libc::getuid()) };
    if p.is_null() {
        return Err(Error::Os("no passwd entry for the current user".into()));
    }
    let s = |c| unsafe { CStr::from_ptr(c) }.to_string_lossy().into_owned();
    let (user, home, uid, gid) =
        unsafe { (s((*p).pw_name), s((*p).pw_dir), (*p).pw_uid, (*p).pw_gid) };
    Ok(Identity {
        uid,
        gid,
        user,
        home,
        env: std::env::vars().collect(),
    })
}

/// The user this process runs as.
pub fn session_user() -> Option<String> {
    for_session(Who::User).ok().map(|i| i.user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_user_only() {
        assert!(for_session(Who::User).is_ok());
        assert!(matches!(
            for_session(Who::System),
            Err(Error::Unsupported(_))
        ));
    }
}

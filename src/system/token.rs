//! Access tokens for launching programs: the console user's, the user's elevated one, and our own (SYSTEM).

use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{
    DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, SetTokenInformation,
    TOKEN_ALL_ACCESS, TOKEN_ELEVATION_TYPE, TOKEN_LINKED_TOKEN, TokenElevationType,
    TokenLinkedToken, TokenPrimary, TokenSessionId,
};
use windows::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTSFreeMemory, WTSQuerySessionInformationW, WTSQueryUserToken,
    WTSUserName,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::PWSTR;

use crate::session::current_session_id;
use crate::{Error, Result, error};

/// Whose token to launch with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// The logged-in user's regular (filtered) token.
    User,
    /// The user's elevated token; only for administrators.
    Admin,
    /// A copy of our own token (SYSTEM).
    System,
}

/// A Windows handle that is closed on drop.
#[derive(Debug)]
pub struct OwnedHandle(std::os::windows::io::OwnedHandle);

impl OwnedHandle {
    pub(crate) fn new(h: HANDLE) -> OwnedHandle {
        OwnedHandle(unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(h.0) })
    }

    pub(crate) fn raw(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}

fn primary_copy(t: HANDLE) -> windows::core::Result<OwnedHandle> {
    let mut d = HANDLE::default();
    unsafe {
        DuplicateTokenEx(
            t,
            TOKEN_ALL_ACCESS,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut d,
        )?
    };
    Ok(OwnedHandle::new(d))
}

/// A primary copy of our own token, moved into `session` when given (needs SeTcbPrivilege: SYSTEM).
pub(crate) fn own(session: Option<u32>) -> Result<OwnedHandle> {
    let mut t = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut t)? };
    let own = OwnedHandle::new(t);
    let copy = primary_copy(own.raw())?;
    if let Some(s) = session {
        unsafe {
            SetTokenInformation(
                copy.raw(),
                TokenSessionId,
                &s as *const u32 as *const c_void,
                4,
            )?
        };
    }
    Ok(copy)
}

fn user(session: u32) -> Result<OwnedHandle> {
    let mut t = HANDLE::default();
    unsafe { WTSQueryUserToken(session, &mut t) }
        .map_err(|e| Error::NotFound(format!("nobody is logged in: {e}")))?;
    Ok(OwnedHandle::new(t))
}

/// The user's elevated token: the linked token of their filtered one.
fn admin(session: u32) -> Result<OwnedHandle> {
    const NOT_ADMIN: Error = Error::Unsupported("user is not an administrator");
    let t = user(session)?;
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut len = 0u32;
    unsafe {
        GetTokenInformation(
            t.raw(),
            TokenElevationType,
            Some(&mut kind as *mut _ as *mut c_void),
            4,
            &mut len,
        )
    }
    .map_err(|e| error::os("GetTokenInformation", e))?;
    if kind.0 != 3 {
        return Err(NOT_ADMIN);
    }
    let mut linked = TOKEN_LINKED_TOKEN::default();
    let size = std::mem::size_of::<TOKEN_LINKED_TOKEN>() as u32;
    unsafe {
        GetTokenInformation(
            t.raw(),
            TokenLinkedToken,
            Some(&mut linked as *mut _ as *mut c_void),
            size,
            &mut len,
        )
    }
    .map_err(|_| NOT_ADMIN)?;
    let linked = OwnedHandle::new(linked.LinkedToken);
    primary_copy(linked.raw()).map_err(Error::from)
}

/// A primary token of `who` for `session`. `System` is our own token, moved into `session` only
/// when that differs from ours (needs SeTcbPrivilege).
pub fn for_session(who: Who, session: u32) -> Result<OwnedHandle> {
    match who {
        Who::User => user(session),
        Who::Admin => admin(session),
        Who::System => own((session != current_session_id()).then_some(session)),
    }
}

/// The user name logged in on `session`; `None` if nobody is.
pub fn session_user(session: u32) -> Option<String> {
    let mut buf = PWSTR::null();
    let mut len = 0u32;
    unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            session,
            WTSUserName,
            &mut buf,
            &mut len,
        )
        .ok()?;
        let name = buf.to_string().unwrap_or_default();
        WTSFreeMemory(buf.0 as *mut c_void);
        (!name.is_empty()).then_some(name)
    }
}

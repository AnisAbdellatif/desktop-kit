use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, HDESK,
    OpenInputDesktop, UOI_NAME,
};
use windows::Win32::System::Threading::GetCurrentProcessId;

use super::SessionState;

const GENERIC_ALL: u32 = 0x1000_0000;

/// The secure desktop (lock screen, UAC) is the input desktop, and an unprivileged process may
/// not switch to it: opening it fails.
pub fn state() -> SessionState {
    let desk = unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) };
    match desk {
        Ok(d) => {
            let _ = unsafe { CloseDesktop(d) };
            SessionState::Active
        }
        Err(_) => SessionState::Locked,
    }
}

pub(crate) fn desktop_name(d: HDESK) -> String {
    use windows::Win32::System::StationsAndDesktops::GetUserObjectInformationW;
    let mut buf = [0u16; 128];
    let mut len = 0u32;
    unsafe {
        let _ = GetUserObjectInformationW(
            HANDLE(d.0),
            UOI_NAME,
            Some(buf.as_mut_ptr().cast()),
            std::mem::size_of_val(&buf) as u32,
            Some(&mut len),
        );
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

/// Name of the current input desktop ("Default", "Winlogon", ...) without attaching to it.
/// Needs a privileged process; `None` if it cannot be opened.
pub fn input_desktop_name() -> Option<String> {
    let d = unsafe {
        OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(GENERIC_ALL),
        )
    }
    .ok()?;
    let name = desktop_name(d);
    let _ = unsafe { CloseDesktop(d) };
    Some(name)
}

/// The session on the physical console; `None` while none is attached.
pub fn console_session_id() -> Option<u32> {
    let id = unsafe { WTSGetActiveConsoleSessionId() };
    (id != u32::MAX).then_some(id)
}

/// The session this process runs in (0 if it cannot be read).
pub fn current_session_id() -> u32 {
    let mut s = 0u32;
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut s) };
    s
}

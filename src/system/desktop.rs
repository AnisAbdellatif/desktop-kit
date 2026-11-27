//! Which desktop a thread works on. A SYSTEM process in the user's session can attach to the
//! input desktop, which is "Winlogon" while the lock screen or a UAC prompt is up, "Default" otherwise.

use std::cell::RefCell;

use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, HDESK, OpenDesktopW,
    OpenInputDesktop, SetThreadDesktop,
};
use windows::core::w;

use crate::session::desktop_name;
use crate::{Result, error};

const GENERIC_ALL: u32 = 0x1000_0000;

struct Held(Option<(HDESK, String)>);

impl Drop for Held {
    fn drop(&mut self) {
        if let Some((d, _)) = self.0.take() {
            unsafe {
                let _ = CloseDesktop(d);
            }
        }
    }
}

thread_local! {
    static HELD: RefCell<Held> = const { RefCell::new(Held(None)) };
}

/// Makes `d` this thread's desktop and keeps its handle until the next switch or thread exit.
fn hold(d: HDESK) -> Result<String> {
    let name = desktop_name(d);
    if HELD.with(|h| h.borrow().0.as_ref().is_some_and(|(_, n)| *n == name)) {
        unsafe {
            let _ = CloseDesktop(d);
        }
        return Ok(name);
    }
    unsafe { SetThreadDesktop(d) }
        .map_err(|e| error::os(&format!("cannot switch to the {name} desktop"), e))?;
    HELD.with(|h| *h.borrow_mut() = Held(Some((d, name.clone()))));
    Ok(name)
}

/// Attaches this thread to the current input desktop and returns its name. Call before any
/// window, UIA, GDI or input call on the thread, and again whenever the desktop may have changed.
pub fn attach_input() -> Result<String> {
    let d = unsafe {
        OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(GENERIC_ALL),
        )
    }
    .map_err(|e| error::os("cannot open the input desktop", e))?;
    hold(d)
}

/// The clipboard belongs to the window station but needs the user's desktop, never Winlogon.
pub fn attach_default() -> Result<String> {
    let d = unsafe { OpenDesktopW(w!("Default"), DESKTOP_CONTROL_FLAGS(0), false, GENERIC_ALL) }
        .map_err(|e| error::os("cannot open the Default desktop", e))?;
    hold(d)
}

/// Name of the desktop this thread is attached to ("" if it never attached).
pub fn current() -> String {
    HELD.with(|h| {
        h.borrow()
            .0
            .as_ref()
            .map(|(_, n)| n.clone())
            .unwrap_or_default()
    })
}

use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetWindowThreadProcessId, IsIconic, SW_RESTORE, SetForegroundWindow,
    ShowWindow, SwitchToThisWindow,
};

use super::{class_of_foreground, exists, foreground_hwnd, hwnd};
use crate::win_keys::tap;
use crate::{Error, Result};

/// Borrows the foreground thread's input state so Windows lets us take the foreground.
fn take_foreground(h: HWND) {
    unsafe {
        let me = GetCurrentThreadId();
        let fg_thread = GetWindowThreadProcessId(foreground_hwnd(), None);
        let attached =
            fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = BringWindowToTop(h);
        let _ = SetForegroundWindow(h);
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
    }
}

fn is_foreground_within(h: HWND, ms: u64) -> bool {
    let deadline = Instant::now() + Duration::from_millis(ms);
    while foreground_hwnd() != h && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    foreground_hwnd() == h
}

/// Restores the window and brings it to the front. The retry taps Alt, which counts as user input
/// and lifts the foreground lock. Shell flyouts (Start, Search) keep the foreground even then, so
/// one in front is dismissed with Escape first.
pub fn focus(handle: i64) -> Result<()> {
    let h = hwnd(handle);
    exists(h)?;
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
    }
    take_foreground(h);
    if !is_foreground_within(h, 150) {
        if class_of_foreground() == "Windows.UI.Core.CoreWindow" {
            tap(VK_ESCAPE.0);
            std::thread::sleep(Duration::from_millis(200));
        }
        tap(VK_MENU.0);
        take_foreground(h);
    }
    if !is_foreground_within(h, 150) {
        // Alt-Tab semantics: gets past locks SetForegroundWindow can't
        unsafe { SwitchToThisWindow(h, true) };
    }
    if is_foreground_within(h, 350) {
        Ok(())
    } else {
        Err(Error::Os(
            "the window did not become the foreground window".into(),
        ))
    }
}

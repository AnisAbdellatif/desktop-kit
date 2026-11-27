use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, WM_INPUTLANGCHANGEREQUEST,
};

use crate::{Error, Result};

fn low32(h: HKL) -> u32 {
    (h.0 as usize & 0xffff_ffff) as u32
}

fn installed() -> Vec<HKL> {
    let mut list = vec![HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut list)) }.max(0);
    list.truncate(n as usize);
    list
}

/// The foreground thread's keyboard layout handle (low 32 bits, e.g. `0x04090409`).
pub fn foreground_hkl() -> u32 {
    let tid = unsafe { GetWindowThreadProcessId(GetForegroundWindow(), None) };
    low32(unsafe { GetKeyboardLayout(tid) })
}

/// Handles (low 32 bits) of every installed layout.
pub fn layouts() -> Vec<u32> {
    installed().into_iter().map(low32).collect()
}

/// Asks the foreground window to switch to `win:<langid hex>`, like the language bar does.
pub fn set_layout(layout: &str) -> Result<()> {
    let want = u16::from_str_radix(
        layout
            .strip_prefix("win:")
            .ok_or_else(|| Error::Os("not a Windows layout".into()))?,
        16,
    )
    .map_err(|e| Error::Os(e.to_string()))?;
    let hkl = installed()
        .into_iter()
        .find(|h| h.0 as usize & 0xffff == want as usize)
        .ok_or_else(|| Error::NotFound("layout not installed".into()))?;
    unsafe {
        PostMessageW(
            Some(GetForegroundWindow()),
            WM_INPUTLANGCHANGEREQUEST,
            WPARAM(0),
            LPARAM(hkl.0 as isize),
        )
    }
    .map_err(|_| Error::Os("no window to switch".into()))
}

use std::sync::Once;

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    CDS_NORESET, CDS_SET_PRIMARY, CDS_TYPE, CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODEW,
    DISP_CHANGE_SUCCESSFUL, DM_PELSHEIGHT, DM_PELSWIDTH, DM_POSITION, ENUM_CURRENT_SETTINGS,
    ENUM_DISPLAY_SETTINGS_MODE, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, HDC,
    HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetProcessDpiAwarenessContext,
};
use windows::core::{BOOL, PCWSTR};

use super::{Display, tidy};
use crate::{Error, Result};

pub struct Monitor {
    /// `\\.\DISPLAY1`, NUL-terminated.
    device: Vec<u16>,
    pub display: Display,
}

/// Without this Windows reports scaled-down coordinates. Both products call it at startup.
pub fn set_dpi_aware() {
    static DPI: Once = Once::new();
    DPI.call_once(|| {
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    });
}

pub fn list(_scale: u32) -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<Monitor>) };
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let ok = unsafe { GetMonitorInfoW(m, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO) };
        if ok.as_bool() {
            let (mut dx, mut dy) = (96, 96);
            let _ = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
            let r = mi.monitorInfo.rcMonitor;
            let end = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(0);
            let mut device = mi.szDevice[..end].to_vec();
            device.push(0);
            out.push(Monitor {
                display: Display {
                    x: r.left,
                    y: r.top,
                    width: (r.right - r.left) as u32,
                    height: (r.bottom - r.top) as u32,
                    scale: dx * 100 / 96,
                    primary: mi.monitorInfo.dwFlags & 1 != 0,
                    modes: modes(&device),
                },
                device,
            });
        }
        true.into()
    }
    let mut out: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(each),
            LPARAM(&mut out as *mut Vec<Monitor> as isize),
        );
    }
    out
}

fn blank() -> DEVMODEW {
    DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    }
}

fn modes(device: &[u16]) -> Vec<(u32, u32)> {
    let mut found = Vec::new();
    let mut dm = blank();
    for i in 0.. {
        let more = unsafe {
            EnumDisplaySettingsW(
                PCWSTR(device.as_ptr()),
                ENUM_DISPLAY_SETTINGS_MODE(i),
                &mut dm,
            )
        };
        if !more.as_bool() {
            break;
        }
        if dm.dmBitsPerPel >= 32 {
            found.push((dm.dmPelsWidth, dm.dmPelsHeight));
        }
    }
    tidy(found)
}

fn change(device: &[u16], dm: &DEVMODEW, flags: CDS_TYPE) -> Result<()> {
    let r =
        unsafe { ChangeDisplaySettingsExW(PCWSTR(device.as_ptr()), Some(dm), None, flags, None) };
    if r == DISP_CHANGE_SUCCESSFUL {
        Ok(())
    } else {
        Err(Error::Os(format!(
            "Windows refused the change (code {})",
            r.0
        )))
    }
}

fn current(device: &[u16], dm: &mut DEVMODEW) -> bool {
    unsafe { EnumDisplaySettingsW(PCWSTR(device.as_ptr()), ENUM_CURRENT_SETTINGS, dm) }.as_bool()
}

pub fn set(
    monitors: &[Monitor],
    index: usize,
    mode: Option<(u32, u32)>,
    primary: bool,
) -> Result<()> {
    let target = &monitors[index];
    let mut dm = blank();
    if !current(&target.device, &mut dm) {
        return Err(Error::Os(
            "cannot read the display's current settings".into(),
        ));
    }
    if let Some((w, h)) = mode {
        dm.dmPelsWidth = w;
        dm.dmPelsHeight = h;
        dm.dmFields |= DM_PELSWIDTH | DM_PELSHEIGHT;
    }
    if !primary || target.display.primary {
        return change(&target.device, &dm, CDS_UPDATEREGISTRY);
    }
    // The primary monitor sits at (0, 0): shift every other one by the same amount.
    let (px, py) = (target.display.x, target.display.y);
    for (i, m) in monitors.iter().enumerate().filter(|(i, _)| *i != index) {
        let mut other = blank();
        if !current(&m.device, &mut other) {
            continue;
        }
        unsafe {
            let pos = &mut other.Anonymous1.Anonymous2.dmPosition;
            (pos.x, pos.y) = (m.display.x - px, m.display.y - py);
        }
        other.dmFields |= DM_POSITION;
        change(&m.device, &other, CDS_UPDATEREGISTRY | CDS_NORESET)
            .map_err(|e| Error::Os(format!("monitor {i}: {e}")))?;
    }
    unsafe {
        let pos = &mut dm.Anonymous1.Anonymous2.dmPosition;
        (pos.x, pos.y) = (0, 0);
    }
    dm.dmFields |= DM_POSITION;
    change(
        &target.device,
        &dm,
        CDS_UPDATEREGISTRY | CDS_NORESET | CDS_SET_PRIMARY,
    )?;
    // Apply everything that was queued.
    let r = unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, None, CDS_TYPE(0), None) };
    if r == DISP_CHANGE_SUCCESSFUL {
        Ok(())
    } else {
        Err(Error::Os(format!(
            "Windows refused the change (code {})",
            r.0
        )))
    }
}

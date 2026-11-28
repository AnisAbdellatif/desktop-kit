//! The monitors, and changing a monitor's resolution or making it the primary one. A display
//! is identified by its index in `list`.

use crate::{Error, Result};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as sys;
#[cfg(windows)]
pub use windows::set_dpi_aware;

// The parser is pure, so it is also compiled (and tested) on hosts that never run it.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
mod linux;
#[cfg(all(unix, not(target_os = "macos")))]
use linux as sys;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as sys;

#[cfg(not(any(windows, unix)))]
mod sys {
    use super::*;

    pub struct Monitor {
        pub display: Display,
    }

    pub fn list(_: u32) -> Vec<Monitor> {
        Vec::new()
    }

    pub fn set(_: &[Monitor], _: usize, _: Option<(u32, u32)>, _: bool) -> Result<()> {
        Err(Error::Unsupported(
            "changing displays is not supported on this OS",
        ))
    }
}

/// One monitor. `scale` is a percentage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    pub primary: bool,
    /// Largest first, without repeats.
    pub modes: Vec<(u32, u32)>,
}

/// Modes beyond this many are dropped so the list stays small.
const MAX_MODES: usize = 40;

/// Sorted largest first, without repeats.
#[cfg_attr(
    not(any(windows, all(unix, not(target_os = "macos")), test)),
    allow(dead_code)
)]
fn tidy(mut modes: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    modes.sort_by_key(|&(w, h)| std::cmp::Reverse((u64::from(w) * u64::from(h), w)));
    modes.dedup();
    modes.truncate(MAX_MODES);
    modes
}

/// The monitors in a stable order. `scale` is the desktop's scale in percent where the OS gives
/// no per-monitor value.
pub fn list(scale: u32) -> Vec<Display> {
    sys::list(scale).into_iter().map(|m| m.display).collect()
}

/// Changes the resolution of display `index` to `mode`, and/or makes it the primary one.
pub fn set(index: u32, mode: Option<(u32, u32)>, primary: bool) -> Result<()> {
    let monitors = sys::list(100);
    let m = monitors
        .get(index as usize)
        .ok_or_else(|| Error::NotFound("that display does not exist".into()))?;
    if let Some(mode) = mode
        && !m.display.modes.contains(&mode)
    {
        return Err(Error::Os(format!(
            "the display has no {}x{} mode",
            mode.0, mode.1
        )));
    }
    if mode.is_none() && !primary {
        return Err(Error::Os("nothing to change".into()));
    }
    sys::set(&monitors, index as usize, mode, primary)
}

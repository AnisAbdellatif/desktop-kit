//! macOS windows: CoreGraphics window list for reading, Accessibility (AX) for focus and actions.
//! `hwnd` is the CGWindowID. Coordinates are physical pixels of the main display.

use std::ffi::{CStr, c_void};
use std::time::{Duration, Instant};

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_graphics::display::{CGDisplayBounds, CGMainDisplayID};
use core_graphics::window::{
    copy_window_info, kCGNullWindowID, kCGWindowBounds, kCGWindowIsOnscreen, kCGWindowLayer,
    kCGWindowListExcludeDesktopElements, kCGWindowListOptionAll, kCGWindowListOptionOnScreenOnly,
    kCGWindowName, kCGWindowNumber, kCGWindowOwnerPID,
};

use super::{Action, WindowInfo};
use crate::ax::{self, El};
use crate::{Error, Result};

/// One CoreGraphics window record, geometry in points.
struct Raw {
    id: u32,
    pid: i32,
    title: String,
    layer: i64,
    onscreen: bool,
    rect: (f64, f64, f64, f64),
}

fn get(d: &CFDictionary, key: *const c_void) -> Option<CFType> {
    // SAFETY: values of a CF dictionary are CF objects; we retain our own reference
    d.find(key)
        .map(|v| unsafe { CFType::wrap_under_get_rule(*v) })
}

fn num(d: &CFDictionary, key: *const c_void) -> Option<f64> {
    get(d, key)?.downcast::<CFNumber>()?.to_f64()
}

fn raw_list(opts: u32) -> Result<Vec<Raw>> {
    let arr = copy_window_info(opts, kCGNullWindowID)
        .ok_or_else(|| Error::Os("CGWindowListCopyWindowInfo failed".into()))?;
    let mut out = Vec::new();
    for item in arr.get_all_values() {
        // SAFETY: the array holds CFDictionaries; borrowed while `arr` lives
        let d = unsafe { CFDictionary::wrap_under_get_rule(item as CFDictionaryRef) };
        let (id, pid, layer, bounds, title, onscreen) = unsafe {
            (
                num(&d, kCGWindowNumber as _),
                num(&d, kCGWindowOwnerPID as _),
                num(&d, kCGWindowLayer as _),
                get(&d, kCGWindowBounds as _),
                get(&d, kCGWindowName as _),
                get(&d, kCGWindowIsOnscreen as _),
            )
        };
        let (Some(id), Some(pid), Some(b)) =
            (id, pid, bounds.and_then(|b| b.downcast::<CFDictionary>()))
        else {
            continue;
        };
        let g = |k: &str| num(&b, CFString::new(k).as_CFTypeRef()).unwrap_or(0.0);
        out.push(Raw {
            id: id as u32,
            pid: pid as i32,
            title: title
                .and_then(|v| v.downcast::<CFString>())
                .map(|s| s.to_string())
                .unwrap_or_default(),
            layer: layer.unwrap_or(0.0) as i64,
            onscreen: onscreen
                .and_then(|v| v.downcast::<CFBoolean>())
                .is_some_and(bool::from),
            rect: (g("X"), g("Y"), g("Width"), g("Height")),
        });
    }
    Ok(out)
}

/// Normal-layer, non-empty windows on screen, front to back.
fn visible() -> Result<Vec<Raw>> {
    let mut v = raw_list(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements)?;
    v.retain(|w| w.layer == 0 && w.rect.2 > 0.0 && w.rect.3 > 0.0);
    Ok(v)
}

/// The frontmost window of the frontmost application; falls back to the first window listed.
fn focused_id(v: &[Raw]) -> Option<u32> {
    let pid = ax::focused_pid();
    v.iter()
        .find(|w| Some(w.pid) == pid)
        .or(v.first())
        .map(|w| w.id)
}

/// Whether the frame (pixels) fills `area` within `tol` pixels.
// shortcut: compares with the whole display, not its visible frame (menu bar, Dock), so a
// zoomed window usually reads false; upgrade with NSScreen.visibleFrame if that matters.
fn is_maximized(frame: (i32, i32, i32, i32), area: (i32, i32, i32, i32), tol: i32) -> bool {
    let d = |a: i32, b: i32| (a - b).abs() <= tol;
    d(frame.0, area.0) && d(frame.1, area.1) && d(frame.2, area.2) && d(frame.3, area.3)
}

/// Height reserved for the menu bar when maximizing, in points.
// shortcut: a fixed 28 pt, not NSScreen.visibleFrame; the Dock may be overlapped
const MENU_BAR: f64 = 28.0;

/// Frames (points) windows had before `Maximize`, so `Restore` can put them back.
type Saved = (i64, (f64, f64), (f64, f64));
static SAVED: std::sync::Mutex<Vec<Saved>> = std::sync::Mutex::new(Vec::new());

fn work_px(scale: f64) -> (i32, i32, i32, i32) {
    let d = display_px(scale);
    let bar = ax::px(MENU_BAR, scale);
    (d.0, d.1 + bar, d.2, d.3 - bar)
}

fn display_px(scale: f64) -> (i32, i32, i32, i32) {
    let b = unsafe { CGDisplayBounds(CGMainDisplayID()) };
    (
        ax::px(b.origin.x, scale),
        ax::px(b.origin.y, scale),
        ax::px(b.size.width, scale),
        ax::px(b.size.height, scale),
    )
}

fn describe(w: &Raw, focused: bool, minimized: bool, scale: f64) -> WindowInfo {
    let frame = (
        ax::px(w.rect.0, scale),
        ax::px(w.rect.1, scale),
        ax::px(w.rect.2, scale),
        ax::px(w.rect.3, scale),
    );
    WindowInfo {
        hwnd: i64::from(w.id),
        title: w.title.clone(),
        class: String::new(),
        pid: w.pid as u32,
        process: process_name(w.pid as u32).unwrap_or_default(),
        x: frame.0,
        y: frame.1,
        width: frame.2,
        height: frame.3,
        focused,
        minimized,
        maximized: !minimized
            && (is_maximized(frame, display_px(scale), 2)
                || is_maximized(frame, work_px(scale), 2)),
    }
}

/// Executable file name of `pid`; `None` if it can't be read.
pub fn process_name(pid: u32) -> Option<String> {
    let mut buf = [0u8; 4096];
    let n = unsafe { libc::proc_pidpath(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    let path = CStr::from_bytes_until_nul(&buf).ok()?.to_string_lossy();
    path.rsplit('/').next().map(str::to_string)
}

/// Windows on screen, front to back.
pub fn list() -> Vec<WindowInfo> {
    try_list().unwrap_or_default()
}

fn try_list() -> Result<Vec<WindowInfo>> {
    let v = visible()?;
    let (fid, scale) = (focused_id(&v), ax::backing_scale());
    Ok(v.iter()
        .map(|w| describe(w, Some(w.id) == fid, false, scale))
        .collect())
}

/// The focused window, if any.
pub fn foreground() -> Option<WindowInfo> {
    list().into_iter().find(|w| w.focused)
}

pub(crate) fn foreground_hwnd() -> Option<i64> {
    foreground().map(|w| w.hwnd)
}

fn find(hwnd: i64) -> Result<Raw> {
    raw_list(kCGWindowListOptionAll)?
        .into_iter()
        .find(|w| i64::from(w.id) == hwnd && w.layer == 0)
        .ok_or_else(|| Error::NotFound("no such window".into()))
}

fn ax_of(w: &Raw) -> Option<El> {
    El::app(w.pid)
        .elements("AXWindows")
        .into_iter()
        .find(|e| e.window_id() == Some(w.id))
}

/// The AX element of window `hwnd`.
pub(crate) fn ax_window(hwnd: i64) -> Result<El> {
    ax::trusted()?;
    ax_of(&find(hwnd)?).ok_or_else(|| Error::NotFound("no such window".into()))
}

/// One window by id, minimized ones included.
pub fn info(hwnd: i64) -> Result<WindowInfo> {
    let w = find(hwnd)?;
    let scale = ax::backing_scale();
    let focused = focused_id(&visible()?) == Some(w.id);
    if w.onscreen {
        return Ok(describe(&w, focused, false, scale));
    }
    ax::trusted()?;
    let minimized = ax_of(&w).is_some_and(|e| e.bool("AXMinimized") == Some(true));
    if minimized {
        Ok(describe(&w, false, true, scale))
    } else {
        Err(Error::NotFound("no such window".into()))
    }
}

/// Raises and focuses a window (un-minimizing it), waiting up to 500 ms for it to take focus.
pub fn focus(hwnd: i64) -> Result<()> {
    let w = find(hwnd)?;
    ax::trusted()?;
    let el = ax_of(&w).ok_or_else(|| Error::NotFound("no such window".into()))?;
    if el.bool("AXMinimized") == Some(true) {
        el.set_bool("AXMinimized", false)?;
    }
    El::app(w.pid).set_bool("AXFrontmost", true)?;
    el.perform("AXRaise")?;
    let end = Instant::now() + Duration::from_millis(500);
    loop {
        if foreground_hwnd() == Some(hwnd) {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err(Error::Os("the window did not take focus".into()));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn press(el: &El, button: &str, missing: &'static str) -> Result<()> {
    el.element(button)
        .ok_or(Error::Unsupported(missing))?
        .perform("AXPress")
}

/// Minimizes, maximizes (zoom button), restores or closes a window.
pub fn act(hwnd: i64, a: Action) -> Result<()> {
    let el = ax_window(hwnd)?;
    let maximized = || info(hwnd).is_ok_and(|w| w.maximized);
    let full_screen = || el.bool("AXFullScreen") == Some(true);
    match a {
        Action::Minimize => el.set_bool("AXMinimized", true),
        Action::Maximize if maximized() || full_screen() => Ok(()),
        // the green button means full screen in recent macOS (a separate Space the AX API can't follow): resize instead
        Action::Maximize => {
            let (pos, size) = (el.point("AXPosition"), el.size("AXSize"));
            if let (Some(p), Some(s)) = (pos, size) {
                SAVED
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((hwnd, p, s));
            }
            let b = unsafe { CGDisplayBounds(CGMainDisplayID()) };
            el.set_frame(
                (b.origin.x, b.origin.y + MENU_BAR),
                (b.size.width, b.size.height - MENU_BAR),
            )
        }
        Action::Restore if el.bool("AXMinimized") == Some(true) => {
            el.set_bool("AXMinimized", false)
        }
        Action::Restore if full_screen() => el.set_bool("AXFullScreen", false),
        Action::Restore => {
            let saved = {
                let mut v = SAVED.lock().unwrap_or_else(|e| e.into_inner());
                v.iter().rposition(|s| s.0 == hwnd).map(|i| v.remove(i))
            };
            saved.map_or(Ok(()), |(_, p, s)| el.set_frame(p, s))
        }
        Action::Close => press(&el, "AXCloseButton", "the window has no close button"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximized_heuristic() {
        let disp = (0, 0, 3024, 1964);
        assert!(is_maximized((0, 0, 3024, 1964), disp, 2));
        assert!(is_maximized((1, -1, 3023, 1966), disp, 2));
        assert!(!is_maximized((0, 0, 3024, 1900), disp, 2));
        assert!(!is_maximized((100, 100, 800, 600), disp, 2));
    }

    #[test]
    fn process_name_of_self() {
        assert!(process_name(std::process::id()).is_some_and(|n| !n.is_empty()));
    }

    #[test]
    #[ignore = "needs Screen Recording / Accessibility permission and a session"]
    fn live_list() {
        for w in list() {
            println!("{w:?}");
        }
        println!("{:?}", foreground());
    }
}

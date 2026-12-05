//! The logged-in user's text clipboard, and whether its content is marked secret by a password
//! manager. Text only.

use arboard::{Clipboard, Error as ArboardError};

use crate::Result;
use crate::error::os;

#[cfg(any(windows, test))]
pub(crate) const CONCEALED_FORMATS: [&str; 2] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "Clipboard Viewer Ignore",
];

#[cfg(any(target_os = "macos", test))]
pub(crate) const CONCEALED_TYPES: [&str; 2] = [
    "org.nspasteboard.ConcealedType",
    "org.nspasteboard.TransientType",
];

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(all(unix, not(target_os = "macos")))]
pub use linux::concealed;
#[cfg(target_os = "macos")]
pub use macos::concealed;
#[cfg(windows)]
pub use windows::concealed;

#[cfg(windows)]
fn retry<T>(
    mut f: impl FnMut() -> std::result::Result<T, ArboardError>,
) -> std::result::Result<T, ArboardError> {
    let mut last = f();
    for _ in 0..5 {
        match last {
            Err(ArboardError::ClipboardOccupied) => {
                std::thread::sleep(std::time::Duration::from_millis(40));
                last = f();
            }
            _ => break,
        }
    }
    last
}

#[cfg(not(windows))]
static CLIP: std::sync::Mutex<Option<Clipboard>> = std::sync::Mutex::new(None);

/// One long-lived clipboard: an X11 selection dies with its owner. On an error, recreate it once.
#[cfg(not(windows))]
fn with<T>(
    f: impl Fn(&mut Clipboard) -> std::result::Result<T, ArboardError>,
) -> std::result::Result<T, ArboardError> {
    let mut g = CLIP.lock().unwrap_or_else(|e| e.into_inner());
    let mut last = Err(ArboardError::ContentNotAvailable);
    for _ in 0..2 {
        if g.is_none() {
            *g = Some(Clipboard::new()?);
        }
        last = f(g.as_mut().unwrap());
        match last {
            Err(ArboardError::ContentNotAvailable) | Ok(_) => break,
            Err(_) => *g = None,
        }
    }
    last
}

/// The clipboard's text; `None` when it is empty or holds no text.
pub fn text() -> Result<Option<String>> {
    #[cfg(windows)]
    let res = retry(|| Clipboard::new()?.get_text());
    #[cfg(not(windows))]
    let res = with(|c| c.get_text());

    match res {
        Ok(t) => Ok(Some(t).filter(|t| !t.is_empty())),
        Err(ArboardError::ContentNotAvailable) => Ok(None),
        Err(e) => Err(os("cannot read the clipboard", e)),
    }
}

/// Windows' clipboard sequence number: it changes on every write, so comparing two reads shows
/// whether anyone wrote in between.
#[cfg(windows)]
pub fn sequence() -> u32 {
    unsafe { ::windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

/// Replaces the clipboard with `text`.
pub fn set_text(text: &str) -> Result<()> {
    #[cfg(windows)]
    let res = retry(|| Clipboard::new()?.set_text(text));
    #[cfg(not(windows))]
    let res = with(|c| c.set_text(text));

    res.map_err(|e| os("cannot set the clipboard", e))
}

#[cfg(test)]
mod tests {
    use super::{CONCEALED_FORMATS, CONCEALED_TYPES};

    #[test]
    fn concealed_markers_match_spec() {
        assert_eq!(
            CONCEALED_FORMATS,
            [
                "ExcludeClipboardContentFromMonitorProcessing",
                "Clipboard Viewer Ignore",
            ]
        );
        assert_eq!(
            CONCEALED_TYPES,
            [
                "org.nspasteboard.ConcealedType",
                "org.nspasteboard.TransientType",
            ]
        );
    }
}

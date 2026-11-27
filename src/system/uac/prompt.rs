use std::time::{Duration, Instant};

use super::consent::{self, ALLOW_ID, Consent, DENY_ID};
use crate::system::desktop;
use crate::uia::{self, Act, ActError, Query, Ui};
use crate::{Error, Result, session, window};

const SETTLE: Duration = Duration::from_secs(5);

/// The consent dialog (a titled consent.exe window, not its dimming background) on the desktop
/// this thread is attached to.
fn consent_window() -> Option<i64> {
    window::list()
        .into_iter()
        .find(|w| !w.class.starts_with("$$$") && w.process.eq_ignore_ascii_case("consent.exe"))
        .map(|w| w.hwnd)
}

/// The consent dialog, when this thread's desktop is the secure one and shows it.
pub fn pending() -> Option<i64> {
    (desktop::current() == "Winlogon")
        .then(consent_window)
        .flatten()
}

/// Re-attaches to the input desktop until a consent dialog shows up or `timeout` passes.
pub fn wait_for_prompt(timeout: Duration) -> Option<i64> {
    let end = Instant::now() + timeout;
    loop {
        let _ = desktop::attach_input();
        if let Some(h) = pending() {
            return Some(h);
        }
        if Instant::now() >= end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn wait_for_default() -> String {
    let end = Instant::now() + SETTLE;
    loop {
        let name = session::input_desktop_name().unwrap_or_default();
        if name == "Default" || Instant::now() >= end {
            return name;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The dialog's fields. Its window exists before its XAML content does, so the tree is re-read
/// for up to 5 s until buttons show up.
pub fn inspect(ui: &Ui, hwnd: i64) -> Result<Consent> {
    let end = Instant::now() + SETTLE;
    loop {
        let found = consent::parse(&uia::tree(ui, Some(hwnd), 12, 300)?);
        if !found.buttons.is_empty() || Instant::now() >= end {
            return Ok(found);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Clicks Yes (`allow`) or No by AutomationId, then waits up to 5 s for the Default desktop
/// and returns the input desktop's name ("Default" when the prompt is gone).
/// Allowing a credentials prompt is refused (it needs a password); denying one works.
pub fn answer(ui: &Ui, hwnd: i64, allow: bool) -> Result<String> {
    if allow && inspect(ui, hwnd)?.prompt_kind == "credentials" {
        return Err(Error::Unsupported(
            "UAC asks for credentials; not supported",
        ));
    }
    let id = if allow { ALLOW_ID } else { DENY_ID };
    let q = Query {
        id: Some(id.into()),
        ..Query::default()
    };
    uia::act(ui, Some(hwnd), &q, 0, Act::Invoke).map_err(|e| match e {
        ActError::NoMatch { .. } => Error::NotFound(format!("no element with id {id}")),
        ActError::Unsupported(p) => {
            Error::Os(format!("the element does not support the {p} pattern"))
        }
        ActError::Kit(e) => e,
    })?;
    Ok(wait_for_default())
}

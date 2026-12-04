use windows::Win32::System::DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW};
use windows::core::HSTRING;

use super::CONCEALED_FORMATS;

/// True when the current content carries a password manager's "do not share" marker.
/// Consumers that send clipboard content anywhere must check this first and refuse.
pub fn concealed() -> bool {
    // shortcut: CanIncludeInClipboardHistory = 0 is not read (needs OpenClipboard); add it if a password manager sets only that.
    CONCEALED_FORMATS.iter().any(|name| {
        let fmt = unsafe { RegisterClipboardFormatW(&HSTRING::from(*name)) };
        fmt != 0 && unsafe { IsClipboardFormatAvailable(fmt) }.is_ok()
    })
}

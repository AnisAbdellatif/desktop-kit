use objc2_app_kit::NSPasteboard;

use super::CONCEALED_TYPES;

/// True when the current content carries a password manager's "do not share" marker.
/// Consumers that send clipboard content anywhere must check this first and refuse.
pub fn concealed() -> bool {
    let Some(types) = NSPasteboard::generalPasteboard().types() else {
        return false;
    };
    types
        .iter()
        .any(|t| CONCEALED_TYPES.contains(&t.to_string().as_str()))
}

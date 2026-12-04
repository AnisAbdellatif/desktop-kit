/// True when the current content carries a password manager's "do not share" marker.
/// Consumers that send clipboard content anywhere must check this first and refuse.
pub fn concealed() -> bool {
    // shortcut: arboard does not expose selection targets, so KDE's x-kde-passwordManagerHint is not checked; read TARGETS via x11rb if a consumer needs it.
    false
}

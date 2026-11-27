//! The X keyboard layout from the root window's `_XKB_RULES_NAMES`.

/// `(layout, variant)` as X gives them (possibly comma lists, e.g. `us,de` / `,nodeadkeys`);
/// `None` on Wayland, without an X display, or when the property is unset.
#[cfg(target_os = "linux")]
pub fn xkb() -> Option<(String, String)> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};

    if std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland") {
        return None;
    }
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[screen].root;
    let atom = conn
        .intern_atom(true, b"_XKB_RULES_NAMES")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let r = conn
        .get_property(false, root, atom, AtomEnum::STRING, 0, 1024)
        .ok()?
        .reply()
        .ok()?;
    parse_rules_names(&r.value)
}

/// The property is `rules\0model\0layout\0variant\0options` (the last NUL may be missing).
pub(super) fn parse_rules_names(raw: &[u8]) -> Option<(String, String)> {
    let mut f = raw
        .split(|&b| b == 0)
        .map(|s| String::from_utf8_lossy(s).into_owned());
    let layout = f.nth(2)?;
    let variant = f.next().unwrap_or_default();
    (!layout.is_empty()).then_some((layout, variant))
}

#[cfg(test)]
mod tests {
    use super::parse_rules_names as p;

    #[test]
    fn rules_names() {
        let s = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        assert_eq!(
            p(b"evdev\0pc105\0de\0nodeadkeys\0terminate:ctrl_alt_bksp"),
            s("de", "nodeadkeys")
        );
        assert_eq!(p(b"evdev\0pc105\0us\0\0"), s("us", ""));
        assert_eq!(
            p(b"evdev\0pc105\0us,de\0,nodeadkeys\0"),
            s("us,de", ",nodeadkeys")
        );
        assert_eq!(p(b"evdev\0pc105\0fr"), s("fr", ""));
        assert_eq!(p(b"evdev\0pc105"), None);
        assert_eq!(p(b""), None);
    }
}

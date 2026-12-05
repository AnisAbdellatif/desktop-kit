//! Synthetic keys on X11 through the XTEST extension.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, KEY_PRESS_EVENT, KEY_RELEASE_EVENT};
use x11rb::protocol::xtest;
use x11rb::wrapper::ConnectionExt as _;

use crate::{Error, Result};

const XK_CONTROL_L: u32 = 0xffe3;
const XK_V: u32 = 0x0076;

fn os(what: &str, e: impl std::fmt::Display) -> Error {
    Error::Os(format!("{what}: {e}"))
}

/// The keycode whose first keysym is `sym`, else the first that has it in any column.
pub(crate) fn find_keycode(min: u8, per: u8, keysyms: &[u32], sym: u32) -> Option<u8> {
    let stride = per as usize;
    if stride == 0 {
        return None;
    }
    let rows = || keysyms.chunks_exact(stride).enumerate();
    rows()
        .find(|(_, cols)| cols[0] == sym)
        .or_else(|| rows().find(|(_, cols)| cols.contains(&sym)))
        .and_then(|(i, _)| u8::try_from(i).ok().and_then(|d| min.checked_add(d)))
}

/// Ctrl+V in the focused window. `Unsupported` on Wayland (XTEST would only reach XWayland).
pub fn paste() -> Result<()> {
    if std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland") {
        return Err(Error::Unsupported(
            "paste keys need X11 (Wayland is not supported)",
        ));
    }
    let (conn, screen) = x11rb::connect(None).map_err(|e| os("no X display", e))?;
    let setup = conn.setup();
    let root = setup.roots[screen].root;
    let min = setup.min_keycode;
    let count = setup.max_keycode.saturating_sub(min).saturating_add(1);
    let map = conn
        .get_keyboard_mapping(min, count)
        .map_err(|e| os("keyboard mapping", e))?
        .reply()
        .map_err(|e| os("keyboard mapping", e))?;
    let code = |sym, name| {
        find_keycode(min, map.keysyms_per_keycode, &map.keysyms, sym)
            .ok_or_else(|| Error::Os(format!("no keycode for {name}")))
    };
    let (ctrl, v) = (code(XK_CONTROL_L, "Control_L")?, code(XK_V, "v")?);
    let cookies = [
        xtest::fake_input(&conn, KEY_PRESS_EVENT, ctrl, 0, root, 0, 0, 0),
        xtest::fake_input(&conn, KEY_PRESS_EVENT, v, 0, root, 0, 0, 0),
        xtest::fake_input(&conn, KEY_RELEASE_EVENT, v, 0, root, 0, 0, 0),
        xtest::fake_input(&conn, KEY_RELEASE_EVENT, ctrl, 0, root, 0, 0, 0),
    ];
    conn.flush().map_err(|e| os("X11 flush", e))?;
    for c in cookies {
        c.map_err(|e| os("XTEST", e))?
            .check()
            .map_err(|e| os("XTEST", e))?;
    }
    conn.sync().map_err(|e| os("X11 sync", e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::find_keycode;

    #[test]
    fn keycode_prefers_the_first_column() {
        // keycodes 8.., two keysyms each: 8 = (V, v), 9 = (v, V), 10 = (Control_L, none)
        let syms = [0x56, 0x76, 0x76, 0x56, 0xffe3, 0];
        assert_eq!(find_keycode(8, 2, &syms, 0x76), Some(9));
        assert_eq!(find_keycode(8, 2, &syms, 0xffe3), Some(10));
        assert_eq!(find_keycode(8, 2, &syms[..2], 0x76), Some(8));
        assert_eq!(find_keycode(8, 2, &syms, 0x1234), None);
        assert_eq!(find_keycode(8, 0, &syms, 0x76), None);
        assert_eq!(find_keycode(255, 2, &syms, 0x76), None);
    }
}

//! Key-combo parsing into macOS CGEvent flags and ANSI virtual keycodes.

use crate::{Error, Result};

pub const SHIFT: u64 = 0x0002_0000;
pub const CONTROL: u64 = 0x0004_0000;
pub const OPTION: u64 = 0x0008_0000;
pub const COMMAND: u64 = 0x0010_0000;

const KEYS: &[(&str, u16)] = &[
    ("a", 0),
    ("s", 1),
    ("d", 2),
    ("f", 3),
    ("h", 4),
    ("g", 5),
    ("z", 6),
    ("x", 7),
    ("c", 8),
    ("v", 9),
    ("b", 11),
    ("q", 12),
    ("w", 13),
    ("e", 14),
    ("r", 15),
    ("y", 16),
    ("t", 17),
    ("1", 18),
    ("2", 19),
    ("3", 20),
    ("4", 21),
    ("6", 22),
    ("5", 23),
    ("equal", 24),
    ("9", 25),
    ("7", 26),
    ("minus", 27),
    ("8", 28),
    ("0", 29),
    ("bracket_right", 30),
    ("o", 31),
    ("u", 32),
    ("bracket_left", 33),
    ("i", 34),
    ("p", 35),
    ("ret", 36),
    ("enter", 36),
    ("l", 37),
    ("j", 38),
    ("apostrophe", 39),
    ("k", 40),
    ("semicolon", 41),
    ("backslash", 42),
    ("comma", 43),
    ("slash", 44),
    ("n", 45),
    ("m", 46),
    ("dot", 47),
    ("tab", 48),
    ("spc", 49),
    ("space", 49),
    ("grave", 50),
    ("backspace", 51),
    ("esc", 53),
    ("f1", 122),
    ("f2", 120),
    ("f3", 99),
    ("f4", 118),
    ("f5", 96),
    ("f6", 97),
    ("f7", 98),
    ("f8", 100),
    ("f9", 101),
    ("f10", 109),
    ("f11", 103),
    ("f12", 111),
    ("home", 115),
    ("pgup", 116),
    ("delete", 117),
    ("end", 119),
    ("pgdn", 121),
    ("left", 123),
    ("right", 124),
    ("down", 125),
    ("up", 126),
];

fn modifier(t: &str) -> Option<u64> {
    Some(match t {
        "ctrl" | "ctrl_l" | "ctrl_r" | "control" => CONTROL,
        "alt" | "alt_l" | "alt_r" | "option" => OPTION,
        "shift" | "shift_l" | "shift_r" => SHIFT,
        "meta" | "meta_l" | "meta_r" | "cmd" | "command" | "super" | "win" => COMMAND,
        _ => return None,
    })
}

/// "cmd-shift-4" to (modifier flags, keycode). Modifier names come first, the last token is the key.
pub fn parse_combo(combo: &str) -> Result<(u64, u16)> {
    let lower = combo.trim().to_ascii_lowercase();
    let mut toks: Vec<&str> = lower.split('-').collect();
    // "ctrl--" style: a trailing empty token after a dash means the key is literally "minus"
    let last = toks.pop().filter(|t| !t.is_empty());
    let bad = |t: &str| {
        let names: Vec<&str> = KEYS.iter().map(|k| k.0).collect();
        Error::Os(format!(
            "unknown key '{t}' in '{combo}': use modifiers ctrl/alt/option/shift/meta/cmd/super/win (also _l/_r) joined by '-', then one of: {}",
            names.join(" ")
        ))
    };
    let Some(key) = last else {
        return Err(bad(""));
    };
    let mut flags = 0;
    for t in toks {
        flags |= modifier(t).ok_or_else(|| bad(t))?;
    }
    if let Some(&(_, code)) = KEYS.iter().find(|k| k.0 == key) {
        return Ok((flags, code));
    }
    // A lone modifier name as the key (e.g. "meta_l") is not a keystroke we can post.
    Err(bad(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_and_named_keys() {
        assert_eq!(parse_combo("a").unwrap(), (0, 0));
        assert_eq!(parse_combo("ret").unwrap(), (0, 36));
        assert_eq!(parse_combo("Enter").unwrap(), (0, 36));
        assert_eq!(parse_combo("esc").unwrap(), (0, 53));
        assert_eq!(parse_combo("backspace").unwrap(), (0, 51));
        assert_eq!(parse_combo("delete").unwrap(), (0, 117));
        assert_eq!(parse_combo("spc").unwrap(), (0, 49));
        assert_eq!(parse_combo("up").unwrap(), (0, 126));
        assert_eq!(parse_combo("f12").unwrap(), (0, 111));
        assert_eq!(parse_combo("minus").unwrap(), (0, 27));
        assert_eq!(parse_combo("0").unwrap(), (0, 29));
    }

    #[test]
    fn modifiers_combine() {
        assert_eq!(parse_combo("ctrl-c").unwrap(), (CONTROL, 8));
        assert_eq!(parse_combo("cmd-shift-4").unwrap(), (COMMAND | SHIFT, 21));
        assert_eq!(parse_combo("alt-f4").unwrap(), (OPTION, 118));
        assert_eq!(parse_combo("meta_l-r").unwrap(), (COMMAND, 15));
        assert_eq!(
            parse_combo("CTRL_R-Alt_L-Win-x").unwrap(),
            (CONTROL | OPTION | COMMAND, 7)
        );
        assert_eq!(
            parse_combo("option-super-control-shift_r-z").unwrap(),
            (OPTION | COMMAND | CONTROL | SHIFT, 6)
        );
    }

    #[test]
    fn every_key_code_is_unique_per_name_and_in_range() {
        for (i, (n, c)) in KEYS.iter().enumerate() {
            assert!(*c < 128, "{n}");
            assert!(KEYS[..i].iter().all(|k| k.0 != *n), "dup name {n}");
        }
        for (n, c) in [
            ("s", 1),
            ("d", 2),
            ("left", 123),
            ("right", 124),
            ("down", 125),
            ("tab", 48),
        ] {
            assert_eq!(parse_combo(n).unwrap().1, c);
        }
    }

    #[test]
    fn rejects_unknown_and_empty() {
        for bad in [
            "",
            "ctrl-",
            "foo",
            "ctrl-foo",
            "foo-c",
            "ctrl-ctrl",
            "meta_l",
        ] {
            let e = parse_combo(bad).unwrap_err().to_string();
            assert!(e.contains("bracket_left"), "{bad}: {e}");
        }
    }
}

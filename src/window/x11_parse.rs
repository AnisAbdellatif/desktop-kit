//! Pure pieces of the X11 window code, so they are tested on any host.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

/// The class part of `WM_CLASS` (`instance\0class\0`); the instance if there is no class.
pub(crate) fn wm_class(raw: &[u8]) -> String {
    let mut parts = raw.split(|&b| b == 0).filter(|p| !p.is_empty());
    let instance = parts.next();
    String::from_utf8_lossy(parts.next().or(instance).unwrap_or_default()).into_owned()
}

/// A format-32 property's value as native-endian words; a trailing partial word is dropped.
pub(crate) fn words(raw: &[u8]) -> Vec<u32> {
    let (chunks, _) = raw.as_chunks::<4>();
    chunks.iter().map(|c| u32::from_ne_bytes(*c)).collect()
}

/// `(minimized, maximized)` from the `_NET_WM_STATE` atoms.
pub(crate) fn state_flags(state: &[u32], hidden: u32, max_h: u32, max_v: u32) -> (bool, bool) {
    (
        state.contains(&hidden),
        state.contains(&max_h) && state.contains(&max_v),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_is_the_second_name() {
        assert_eq!(wm_class(b"mousepad\0Mousepad\0"), "Mousepad");
        assert_eq!(wm_class(b"solo\0"), "solo");
        assert_eq!(wm_class(b""), "");
    }

    #[test]
    fn words_drop_a_partial_tail() {
        let mut b = [7u32.to_ne_bytes(), 9u32.to_ne_bytes()].concat();
        b.push(1);
        assert_eq!(words(&b), [7, 9]);
    }

    #[test]
    fn maximized_needs_both_axes() {
        assert_eq!(state_flags(&[1, 2], 1, 2, 3), (true, false));
        assert_eq!(state_flags(&[2, 3], 1, 2, 3), (false, true));
        assert_eq!(state_flags(&[], 1, 2, 3), (false, false));
    }
}

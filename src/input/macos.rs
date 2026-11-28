use std::thread::sleep;
use std::time::Duration;

use core_graphics::display::CGPoint;
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, EventField,
    ScrollEventUnit,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

use super::combo::parse_combo;
use crate::capture::macos::backing_scale;
use crate::{Error, Result};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef) -> u8;
}

/// Whether Accessibility is granted to this program (CGEventPost does nothing without it).
pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Like `trusted`, but when missing makes macOS show its "would like to control this computer" prompt.
pub fn request_trust() -> bool {
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;
    let opts = CFDictionary::from_CFType_pairs(&[(
        CFString::new("AXTrustedCheckOptionPrompt"),
        CFBoolean::true_value(),
    )]);
    unsafe { AXIsProcessTrustedWithOptions(opts.as_concrete_TypeRef()) != 0 }
}

fn check() -> Result<CGEventSource> {
    if !trusted() {
        return Err(Error::Os("Accessibility permission missing: grant it to this program in System Settings > Privacy & Security > Accessibility".into()));
    }
    CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|()| Error::Os("CGEventSourceCreate failed".into()))
}

fn ev<T>(r: std::result::Result<T, ()>) -> Result<T> {
    r.map_err(|()| Error::Os("CoreGraphics refused to create the event".into()))
}

/// Pixels to points. // shortcut: main display only.
fn point(x: i32, y: i32) -> CGPoint {
    let s = backing_scale();
    CGPoint::new(f64::from(x) / s, f64::from(y) / s)
}

const HID: CGEventTapLocation = CGEventTapLocation::HID;
const RETURN: u16 = 36;
const TAB: u16 = 48;

fn tap_key(src: &CGEventSource, code: u16, text: Option<&str>, flags: u64) -> Result<()> {
    for down in [true, false] {
        let e = ev(CGEvent::new_keyboard_event(src.clone(), code, down))?;
        if let Some(t) = text {
            e.set_string(t);
        }
        e.set_flags(CGEventFlags::from_bits_retain(flags));
        e.post(HID);
    }
    Ok(())
}

/// Types `text` as Unicode (`\n` is Return, `\t` is Tab, `\r` is dropped).
pub fn type_text(text: &str) -> Result<()> {
    let src = check()?;
    let mut chunk = String::new();
    let mut units = 0;
    let pause = || sleep(Duration::from_millis(5));
    for ch in text.chars().filter(|&c| c != '\r') {
        let special = match ch {
            '\n' => Some(RETURN),
            '\t' => Some(TAB),
            _ => None,
        };
        if (special.is_some() || units + ch.len_utf16() > 16) && !chunk.is_empty() {
            tap_key(&src, 0, Some(&chunk), 0)?;
            chunk.clear();
            units = 0;
            pause();
        }
        if let Some(code) = special {
            tap_key(&src, code, None, 0)?;
            pause();
        } else {
            chunk.push(ch);
            units += ch.len_utf16();
        }
    }
    if !chunk.is_empty() {
        tap_key(&src, 0, Some(&chunk), 0)?;
    }
    Ok(())
}

/// Presses a combo like "cmd-shift-4" or "ret" (flags ride on the key events).
pub fn key(combo: &str) -> Result<()> {
    let (flags, code) = parse_combo(combo)?;
    let src = check()?;
    tap_key(&src, code, None, flags)
}

fn mouse(src: &CGEventSource, t: CGEventType, p: CGPoint, b: CGMouseButton) -> Result<CGEvent> {
    ev(CGEvent::new_mouse_event(src.clone(), t, p, b))
}

/// Clicks `count` times at pixel (x, y) with "left", "right" or "middle".
pub fn click(x: i32, y: i32, button: &str, count: u32) -> Result<()> {
    let (down, up, b) = match button {
        "left" => (
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
            CGMouseButton::Left,
        ),
        "right" => (
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
            CGMouseButton::Right,
        ),
        "middle" => (
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
            CGMouseButton::Center,
        ),
        other => {
            return Err(Error::Os(format!(
                "unknown mouse button '{other}': use left, right or middle"
            )));
        }
    };
    let src = check()?;
    let p = point(x, y);
    mouse(&src, CGEventType::MouseMoved, p, b)?.post(HID);
    sleep(Duration::from_millis(30));
    for n in 1..=count {
        for t in [down, up] {
            let e = mouse(&src, t, p, b)?;
            e.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(n));
            e.post(HID);
            sleep(Duration::from_millis(30));
        }
        if n < count {
            sleep(Duration::from_millis(30));
        }
    }
    Ok(())
}

/// Scrolls at pixel (x, y); positive `clicks` scroll down.
pub fn scroll(x: i32, y: i32, clicks: i32) -> Result<()> {
    let src = check()?;
    mouse(
        &src,
        CGEventType::MouseMoved,
        point(x, y),
        CGMouseButton::Left,
    )?
    .post(HID);
    let mut left = clicks;
    while left != 0 {
        let step = left.clamp(-10, 10);
        // CoreGraphics: positive wheel delta scrolls up.
        let e = ev(CGEvent::new_scroll_event(
            src.clone(),
            ScrollEventUnit::LINE,
            1,
            -step,
            0,
            0,
        ))?;
        e.post(HID);
        left -= step;
        sleep(Duration::from_millis(5));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs Accessibility permission"]
    fn live_key() {
        key("shift").ok();
        key("ctrl-shift-f12").unwrap();
    }
}

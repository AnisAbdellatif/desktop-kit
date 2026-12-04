use super::*;
use crate::macos_screen::{backing_scale, pixel_size};

pub struct Monitor {
    pub display: Display,
}

// shortcut: main display only, no mode list; extend with CGDisplayCopyAllDisplayModes if needed.
pub fn list(_: u32) -> Vec<Monitor> {
    let (width, height) = pixel_size();
    vec![Monitor {
        display: Display {
            x: 0,
            y: 0,
            width: width as u32,
            height: height as u32,
            scale: (backing_scale() * 100.0).round() as u32,
            primary: true,
            modes: Vec::new(),
        },
    }]
}

pub fn set(_: &[Monitor], _: usize, _: Option<(u32, u32)>, _: bool) -> Result<()> {
    Err(Error::Unsupported(
        "changing displays is not supported on this OS",
    ))
}

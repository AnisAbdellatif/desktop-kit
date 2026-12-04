use core_graphics::display::CGDisplay;

/// The main display's real pixel size. `pixels_wide()` reports points in a scaled (HiDPI) mode,
/// the display mode has the backing store's size.
pub(crate) fn pixel_size() -> (u64, u64) {
    let d = CGDisplay::main();
    d.display_mode()
        .map_or((d.pixels_wide(), d.pixels_high()), |m| {
            (m.pixel_width(), m.pixel_height())
        })
}

/// Pixels per point of the main display (2 on retina). // shortcut: main display only.
pub(crate) fn backing_scale() -> f64 {
    let w = CGDisplay::main().bounds().size.width;
    if w > 0.0 {
        pixel_size().0 as f64 / w
    } else {
        1.0
    }
}

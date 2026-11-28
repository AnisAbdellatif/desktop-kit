use core_graphics::display::{CGDisplay, CGPoint, CGRect, CGSize};

use super::Rect;
use crate::image::Frame;
use crate::{Error, Result};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// Whether Screen Recording is granted to this program (no prompt).
pub fn permitted() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Like `permitted`, but when missing makes macOS show its Screen Recording prompt.
pub fn request() -> bool {
    unsafe { CGRequestScreenCaptureAccess() }
}

/// The main display's real pixel size. `pixels_wide()` reports points in a scaled (HiDPI) mode,
/// the display mode has the backing store's size.
fn pixel_size() -> (u64, u64) {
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

pub fn virtual_screen() -> Rect {
    let (w, h) = pixel_size();
    Rect {
        x: 0,
        y: 0,
        width: w as u32,
        height: h as u32,
    }
}

/// BGRA rows of `bytes_per_row` stride to a tight RGBA frame (alpha forced opaque).
fn bgra_to_frame(width: usize, height: usize, bytes_per_row: usize, data: &[u8]) -> Result<Frame> {
    if bytes_per_row < width * 4
        || data.len() < bytes_per_row * height.saturating_sub(1) + width * 4
    {
        return Err(Error::Os("screen capture returned a short buffer".into()));
    }
    let mut rgba = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        let line = &data[row * bytes_per_row..row * bytes_per_row + width * 4];
        for p in line.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    Ok(Frame {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

pub fn grab(r: Rect) -> Result<Frame> {
    let s = backing_scale();
    let rect = CGRect::new(
        &CGPoint::new(r.x as f64 / s, r.y as f64 / s),
        &CGSize::new(r.width as f64 / s, r.height as f64 / s),
    );
    let img = CGDisplay::main().image_for_rect(rect).ok_or_else(|| {
        Error::Os(
            "screen capture failed: grant Screen Recording to this program in System Settings > Privacy & Security"
                .into(),
        )
    })?;
    let data = img.data();
    bgra_to_frame(img.width(), img.height(), img.bytes_per_row(), data.bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_is_swizzled_and_padding_dropped() {
        // 2x2, stride 12 (4 bytes padding per row)
        let mut d = vec![0u8; 24];
        d[0..4].copy_from_slice(&[1, 2, 3, 0]); // B G R A
        d[4..8].copy_from_slice(&[4, 5, 6, 0]);
        d[12..16].copy_from_slice(&[7, 8, 9, 0]);
        d[16..20].copy_from_slice(&[10, 11, 12, 0]);
        let f = bgra_to_frame(2, 2, 12, &d).unwrap();
        assert_eq!((f.width, f.height), (2, 2));
        assert_eq!(
            f.rgba,
            [3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]
        );
        assert!(bgra_to_frame(2, 2, 12, &d[..10]).is_err());
        assert!(bgra_to_frame(2, 2, 4, &d).is_err());
    }

    #[test]
    #[ignore = "needs Screen Recording permission"]
    fn live_grab() {
        let f = grab(virtual_screen()).unwrap();
        assert!(f.width > 0 && f.rgba.len() == f.width as usize * f.height as usize * 4);
    }
}

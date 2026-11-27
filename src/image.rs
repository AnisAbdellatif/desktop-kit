//! Pixel helpers on RGBA8 frames (row-major, alpha ignored), with no OS types so they test anywhere.

use crate::{Error, Result};

/// A bitmap: `rgba` holds `width * height * 4` bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Box-filter downscale of `f` to `new_width` wide, keeping the aspect ratio (never upscales).
pub fn downscale_box(f: &Frame, new_width: u32) -> Frame {
    let (w, h) = (f.width, f.height);
    let new_w = new_width.clamp(1, w.max(1));
    let new_h = ((h as u64 * new_w as u64 + w as u64 / 2) / w.max(1) as u64).max(1) as u32;
    let mut rgba = Vec::with_capacity(new_w as usize * new_h as usize * 4);
    for dy in 0..new_h {
        let (y0, y1) = span(dy, new_h, h);
        for dx in 0..new_w {
            let (x0, x1) = span(dx, new_w, w);
            let mut sum = [0u64; 3];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y as usize * w as usize + x as usize) * 4;
                    sum[0] += f.rgba[i] as u64;
                    sum[1] += f.rgba[i + 1] as u64;
                    sum[2] += f.rgba[i + 2] as u64;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            rgba.extend(sum.map(|s| (s / n) as u8));
            rgba.push(255);
        }
    }
    Frame {
        width: new_w,
        height: new_h,
        rgba,
    }
}

/// Source pixel range [start, end) that destination pixel `d` of `dst` covers; never empty.
fn span(d: u32, dst: u32, src: u32) -> (u32, u32) {
    let start = (d as u64 * src as u64 / dst as u64) as u32;
    let end = (((d as u64 + 1) * src as u64).div_ceil(dst as u64) as u32).min(src);
    let start = start.min(src - 1);
    (start, end.max(start + 1))
}

/// One gray byte per pixel.
pub fn to_gray(f: &Frame) -> Vec<u8> {
    f.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8)
        .collect()
}

/// Fraction of pixels whose gray value differs by more than a small noise margin.
pub fn change_ratio(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let changed = a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 8).count();
    changed as f64 / a.len() as f64
}

/// A fast-compression RGBA PNG.
pub fn encode_png(f: &Frame) -> Result<Vec<u8>> {
    let png_err = |e: &dyn std::fmt::Display| Error::Os(format!("png: {e}"));
    if f.rgba.len() != f.width as usize * f.height as usize * 4 {
        return Err(Error::Os(
            "png: pixel buffer size does not match dimensions".into(),
        ));
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, f.width, f.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut writer = enc.write_header().map_err(|e| png_err(&e))?;
    writer.write_image_data(&f.rgba).map_err(|e| png_err(&e))?;
    writer.finish().map_err(|e| png_err(&e))?;
    Ok(out)
}

/// Standard base64 with padding.
pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() {
                A[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32, px: impl Fn(u32, u32) -> [u8; 3]) -> Frame {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let [r, g, b] = px(x, y);
                rgba.extend([r, g, b, 255]);
            }
        }
        Frame {
            width: w,
            height: h,
            rgba,
        }
    }

    #[test]
    fn downscale_averages_boxes_and_keeps_aspect() {
        // 4x2 image: left half black, right half white -> 2x1: black, white
        let img = frame(4, 2, |x, _| if x < 2 { [0; 3] } else { [255; 3] });
        let out = downscale_box(&img, 2);
        assert_eq!((out.width, out.height), (2, 1));
        assert_eq!(out.rgba, vec![0, 0, 0, 255, 255, 255, 255, 255]);
        let one = frame(1, 1, |_, _| [10, 20, 30]);
        assert_eq!(downscale_box(&one, 8), frame(1, 1, |_, _| [10, 20, 30]));
    }

    #[test]
    fn downscale_handles_non_divisible_sizes() {
        let out = downscale_box(&frame(7, 5, |_, _| [100; 3]), 3);
        assert_eq!((out.width, out.height), (3, 2));
        assert!(out.rgba.iter().step_by(4).all(|&v| v == 100));
    }

    #[test]
    fn to_gray_weights_the_channels() {
        let g = to_gray(&frame(
            2,
            1,
            |x, _| if x == 0 { [255, 255, 255] } else { [0; 3] },
        ));
        assert_eq!(g, vec![255, 0]);
    }

    #[test]
    fn change_ratio_ignores_noise_and_counts_real_changes() {
        let a = vec![100u8; 1000];
        let mut b = a.clone();
        assert_eq!(change_ratio(&a, &b), 0.0);
        b[0] = 105; // within the noise margin
        assert_eq!(change_ratio(&a, &b), 0.0);
        for v in b.iter_mut().take(10) {
            *v = 200;
        }
        assert!((change_ratio(&a, &b) - 0.01).abs() < 1e-9);
        assert_eq!(change_ratio(&a, &a[..10]), 1.0);
    }

    #[test]
    fn base64_matches_the_rfc_vectors() {
        for (raw, enc) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
        ] {
            assert_eq!(base64(raw.as_bytes()), enc);
        }
    }

    #[test]
    fn png_round_trips_and_rejects_a_short_buffer() {
        let f = Frame {
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 4, 5, 6, 7, 8],
        };
        let png = encode_png(&f).unwrap();
        let mut r = png::Decoder::new(std::io::Cursor::new(&png[..]))
            .read_info()
            .unwrap();
        let mut buf = vec![0; r.output_buffer_size().expect("buffer size")];
        r.next_frame(&mut buf).unwrap();
        assert_eq!(buf, f.rgba);
        let short = Frame {
            rgba: vec![0; 3],
            ..f
        };
        assert!(encode_png(&short).is_err());
    }
}

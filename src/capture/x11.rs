use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};

use super::Rect;
use crate::image::Frame;
use crate::{Error, Result};

fn wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
}

pub fn virtual_screen() -> Rect {
    let empty = Rect {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };
    if wayland() {
        return empty;
    }
    let Ok((conn, screen)) = x11rb::connect(None) else {
        return empty;
    };
    conn.setup().roots.get(screen).map_or(empty, |root| Rect {
        x: 0,
        y: 0,
        width: root.width_in_pixels.into(),
        height: root.height_in_pixels.into(),
    })
}

pub fn grab(r: Rect) -> Result<Frame> {
    if wayland() {
        return Err(Error::Unsupported(
            "screen capture on Wayland needs the desktop portal, which is not supported yet",
        ));
    }
    let (conn, screen) =
        x11rb::connect(None).map_err(|e| Error::Os(format!("no X display: {e}")))?;
    let setup = conn.setup();
    let root = setup
        .roots
        .get(screen)
        .ok_or_else(|| Error::Os("no X screen".into()))?;
    let bpp = setup
        .pixmap_formats
        .iter()
        .find(|f| f.depth == root.root_depth)
        .map(|f| f.bits_per_pixel);
    if bpp != Some(32) {
        return Err(Error::Os(format!(
            "unsupported X pixel format ({bpp:?} bits per pixel)"
        )));
    }
    let reply = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            root.root,
            r.x as i16,
            r.y as i16,
            r.width as u16,
            r.height as u16,
            !0,
        )
        .map_err(|e| Error::Os(e.to_string()))?
        .reply()
        .map_err(|e| Error::Os(e.to_string()))?;
    let mut rgba = reply.data;
    // Little-endian BGRX with the usual masks.
    for p in rgba.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        p[3] = 255;
    }
    Ok(Frame {
        width: r.width,
        height: r.height,
        rgba,
    })
}

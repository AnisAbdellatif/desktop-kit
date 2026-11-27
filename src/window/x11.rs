//! EWMH over x11rb: the window manager's own lists, states and requests. The caller's
//! environment must reach the X server (`DISPLAY`, `XAUTHORITY`).

use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::x11_parse::{state_flags, wm_class, words};
use super::{Action, WindowInfo};
use crate::{Error, Result};

const UNSUPPORTED: Error = Error::Unsupported("windows on Wayland are not supported");

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_CLIENT_LIST_STACKING,
        _NET_ACTIVE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_CLOSE_WINDOW,
        WM_CHANGE_STATE,
        UTF8_STRING,
    }
}

struct X {
    conn: RustConnection,
    root: Window,
    a: Atoms,
}

fn wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
}

fn os(what: &str, e: impl std::fmt::Display) -> Error {
    crate::error::os(what, e)
}

fn connect() -> Result<X> {
    if wayland() {
        return Err(UNSUPPORTED);
    }
    let (conn, screen) = x11rb::connect(None).map_err(|e| os("no X display", e))?;
    let root = conn.setup().roots[screen].root;
    let a = Atoms::new(&conn)
        .map_err(|e| os("intern atoms", e))?
        .reply()
        .map_err(|e| os("intern atoms", e))?;
    Ok(X { conn, root, a })
}

fn window_id(id: i64) -> Result<Window> {
    u32::try_from(id).map_err(|_| Error::NotFound("no such window".into()))
}

impl X {
    /// A property's raw bytes; empty if it is unset or the window is gone.
    fn raw(&self, w: Window, prop: impl Into<Atom>, ty: impl Into<Atom>) -> Vec<u8> {
        self.conn
            .get_property(false, w, prop, ty, 0, 4096)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.value)
            .unwrap_or_default()
    }

    fn words(&self, w: Window, prop: Atom, ty: impl Into<Atom>) -> Vec<u32> {
        words(&self.raw(w, prop, ty))
    }

    fn title(&self, w: Window) -> String {
        let t = self.raw(w, self.a._NET_WM_NAME, self.a.UTF8_STRING);
        let t = if t.is_empty() {
            self.raw(w, AtomEnum::WM_NAME, AtomEnum::ANY)
        } else {
            t
        };
        String::from_utf8_lossy(&t).into_owned()
    }

    fn active(&self) -> Window {
        self.words(self.root, self.a._NET_ACTIVE_WINDOW, AtomEnum::WINDOW)
            .first()
            .copied()
            .unwrap_or(0)
    }

    fn state(&self, w: Window) -> (bool, bool) {
        let s = self.words(w, self.a._NET_WM_STATE, AtomEnum::ATOM);
        let a = &self.a;
        state_flags(
            &s,
            a._NET_WM_STATE_HIDDEN,
            a._NET_WM_STATE_MAXIMIZED_HORZ,
            a._NET_WM_STATE_MAXIMIZED_VERT,
        )
    }

    fn describe(&self, w: Window, active: Window) -> Option<WindowInfo> {
        let g = self.conn.get_geometry(w).ok()?.reply().ok()?;
        let (x, y) = self
            .conn
            .translate_coordinates(w, self.root, 0, 0)
            .ok()?
            .reply()
            .map_or((g.x.into(), g.y.into()), |t| {
                (t.dst_x.into(), t.dst_y.into())
            });
        let pid = self
            .words(w, self.a._NET_WM_PID, AtomEnum::CARDINAL)
            .first()
            .copied()
            .unwrap_or(0);
        let (minimized, maximized) = self.state(w);
        Some(WindowInfo {
            hwnd: w.into(),
            title: self.title(w),
            class: wm_class(&self.raw(w, AtomEnum::WM_CLASS, AtomEnum::STRING)),
            pid,
            process: process_name(pid).unwrap_or_default(),
            x,
            y,
            width: g.width.into(),
            height: g.height.into(),
            focused: w == active,
            minimized,
            maximized,
        })
    }

    fn skipped(&self, w: Window) -> bool {
        let t = self.words(w, self.a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM);
        t.contains(&self.a._NET_WM_WINDOW_TYPE_DOCK)
            || t.contains(&self.a._NET_WM_WINDOW_TYPE_DESKTOP)
    }

    fn exists(&self, w: Window) -> Result<()> {
        match self.conn.get_geometry(w).map(|c| c.reply()) {
            Ok(Ok(_)) => Ok(()),
            _ => Err(Error::NotFound("no such window".into())),
        }
    }

    /// A client message to the root window, which the window manager acts on.
    fn request(&self, w: Window, ty: Atom, data: [u32; 5]) -> Result<()> {
        let ev = ClientMessageEvent::new(32, w, ty, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.conn
            .send_event(false, self.root, mask, ev)
            .map_err(|e| os("send_event", e))?;
        self.conn.sync().map_err(|e| os("sync", e))
    }

    fn activate(&self, w: Window) -> Result<()> {
        self.request(w, self.a._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0])
    }
}

/// The command name (`comm`) of `pid`; `None` if it can't be read.
pub fn process_name(pid: u32) -> Option<String> {
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(comm.trim_end().to_owned())
}

/// Titled, normal windows from the window manager's stacking list, front first. Empty on Wayland
/// or without an X server.
pub fn list() -> Vec<WindowInfo> {
    let Ok(x) = connect() else {
        return Vec::new();
    };
    let active = x.active();
    let mut ws = x.words(x.root, x.a._NET_CLIENT_LIST_STACKING, AtomEnum::WINDOW);
    ws.reverse();
    ws.into_iter()
        .filter(|&w| !x.skipped(w))
        .filter_map(|w| x.describe(w, active))
        .filter(|i| !i.title.is_empty())
        .collect()
}

/// One window by id; `NotFound` unless it exists.
pub fn info(hwnd: i64) -> Result<WindowInfo> {
    let x = connect()?;
    let w = window_id(hwnd)?;
    x.exists(w)?;
    x.describe(w, x.active())
        .ok_or_else(|| Error::NotFound("no such window".into()))
}

/// The active window, if any.
pub fn foreground() -> Option<WindowInfo> {
    let x = connect().ok()?;
    let active = x.active();
    (active != 0).then(|| x.describe(active, active)).flatten()
}

/// Un-minimizes the window and asks the window manager to activate it; waits up to 500 ms for it
/// to become the active window.
pub fn focus(hwnd: i64) -> Result<()> {
    let x = connect()?;
    let w = window_id(hwnd)?;
    x.exists(w)?;
    if x.state(w).0 {
        x.conn.map_window(w).map_err(|e| os("map_window", e))?;
    }
    x.activate(w)?;
    let deadline = Instant::now() + Duration::from_millis(500);
    while x.active() != w {
        if Instant::now() >= deadline {
            return Err(Error::Os(
                "the window did not become the active window".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

/// Minimizes, maximizes, restores or closes (`_NET_CLOSE_WINDOW`) a window.
pub fn act(hwnd: i64, action: Action) -> Result<()> {
    let x = connect()?;
    let w = window_id(hwnd)?;
    x.exists(w)?;
    let (h, v) = (
        x.a._NET_WM_STATE_MAXIMIZED_HORZ,
        x.a._NET_WM_STATE_MAXIMIZED_VERT,
    );
    match action {
        // IconicState = 3
        Action::Minimize => x.request(w, x.a.WM_CHANGE_STATE, [3, 0, 0, 0, 0]),
        Action::Maximize => x.request(w, x.a._NET_WM_STATE, [1, h, v, 1, 0]),
        Action::Restore => {
            x.request(w, x.a._NET_WM_STATE, [0, h, v, 1, 0])?;
            if x.state(w).0 {
                x.conn.map_window(w).map_err(|e| os("map_window", e))?;
                x.activate(w)?;
            }
            Ok(())
        }
        Action::Close => x.request(w, x.a._NET_CLOSE_WINDOW, [0, 2, 0, 0, 0]),
    }
}

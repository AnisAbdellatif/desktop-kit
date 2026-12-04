//! AT-SPI over D-Bus (zbus, blocking) behind the same `Ui` / `tree` / `act` API as the Windows
//! backend. Raw method calls, no generated proxies: AT-SPI references are `(bus name, path)`.

use std::collections::HashMap;
use std::time::Duration;

use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
use zbus::blocking::{Connection, connection::Builder};
use zbus::message::Message;
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Value};

use super::shape::{self, Act, ActError, Node, Props, Query};
use crate::{Error, Result, window};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const PROPS: &str = "org.freedesktop.DBus.Properties";
const MAX_CHILDREN: usize = 2000;
const WINDOW_ROLES: [&str; 4] = ["frame", "dialog", "alert", "window"];
// AT-SPI state numbers
const ACTIVE: u32 = 1;
const ENABLED: u32 = 8;
const EXPANDED: u32 = 10;
const FOCUSED: u32 = 12;
const SENSITIVE: u32 = 24;
const SHOWING: u32 = 25;

/// An accessible object: bus name and object path.
#[derive(Clone, Debug)]
pub struct El {
    bus: String,
    path: String,
}

/// A connection to the accessibility bus.
pub struct Ui {
    conn: Connection,
}

fn os(what: &str, e: impl std::fmt::Display) -> Error {
    crate::error::os(what, e)
}

/// The session user: owner of `XDG_RUNTIME_DIR`, else this process's user.
fn session_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::env::var_os("XDG_RUNTIME_DIR")
        .and_then(|d| std::fs::metadata(d).ok())
        .filter(|m| m.is_dir())
        .or_else(|| std::fs::metadata("/proc/self").ok())
        .map(|m| m.uid())
}

/// `unix:path=<p>[,…]` where `p` is a socket owned by `uid`, as `unix:path=<p>`. Any X client can set
/// `AT_SPI_BUS`, and zbus would run a `unixexec:` address as this process (root in a helper), so
/// nothing else is accepted (`tcp:`, `unixexec:`, ownerless `unix:abstract=`).
fn accept_bus(addr: &str, uid: u32) -> Option<String> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let path = addr.strip_prefix("unix:path=")?.split(',').next()?;
    let m = std::fs::symlink_metadata(path).ok()?;
    (path.starts_with('/') && m.file_type().is_socket() && m.uid() == uid)
        .then(|| format!("unix:path={path}"))
}

/// `AT_SPI_BUS` on the X root window, else `/run/user/<uid>/at-spi/bus_0`; either only if it is a
/// socket of the session user (see `accept_bus`).
fn bus_address() -> Option<String> {
    let uid = session_uid()?;
    property_bus()
        .and_then(|a| accept_bus(&a, uid))
        .or_else(|| accept_bus(&format!("unix:path=/run/user/{uid}/at-spi/bus_0"), uid))
}

fn property_bus() -> Option<String> {
    if let Ok((conn, screen)) = x11rb::connect(None)
        && let Ok(atom) = conn.intern_atom(false, b"AT_SPI_BUS").map(|c| c.reply())
        && let Ok(atom) = atom
        && let Ok(Ok(r)) = conn
            .get_property(
                false,
                conn.setup().roots[screen].root,
                atom.atom,
                AtomEnum::STRING,
                0,
                1024,
            )
            .map(|c| c.reply())
        && !r.value.is_empty()
    {
        return String::from_utf8(r.value).ok();
    }
    None
}

impl Ui {
    pub fn new() -> Result<Ui> {
        let addr = bus_address().ok_or(Error::Unsupported(
            "no AT-SPI accessibility bus for this session",
        ))?;
        let conn = Builder::address(addr.as_str())
            .map_err(|e| os("AT-SPI bus address", e))?
            .method_timeout(Duration::from_secs(5))
            .build()
            .map_err(|e| os("connect to the AT-SPI bus", e))?;
        Ok(Ui { conn })
    }

    fn call<B: serde::Serialize + DynamicType>(
        &self,
        e: &El,
        iface: &str,
        method: &str,
        body: &B,
    ) -> zbus::Result<Message> {
        self.conn.call_method(
            Some(e.bus.as_str()),
            e.path.as_str(),
            Some(iface),
            method,
            body,
        )
    }

    fn get<T: for<'d> zbus::zvariant::DynamicDeserialize<'d>>(
        &self,
        e: &El,
        iface: &str,
        method: &str,
        body: &(impl serde::Serialize + DynamicType),
    ) -> Option<T> {
        self.call(e, iface, method, body)
            .ok()?
            .body()
            .deserialize::<T>()
            .ok()
    }

    fn property(&self, e: &El, iface: &str, name: &str) -> Option<OwnedValue> {
        self.get::<OwnedValue>(e, PROPS, "Get", &(iface, name))
    }

    fn kids(&self, e: &El) -> Vec<El> {
        self.get::<Vec<(String, OwnedObjectPath)>>(e, ACCESSIBLE, "GetChildren", &())
            .unwrap_or_default()
            .into_iter()
            .take(MAX_CHILDREN)
            .map(|(bus, path)| El {
                bus,
                path: path.to_string(),
            })
            .collect()
    }

    fn role_name(&self, e: &El) -> String {
        self.get(e, ACCESSIBLE, "GetRoleName", &())
            .unwrap_or_default()
    }

    fn state(&self, e: &El) -> Vec<u32> {
        self.get(e, ACCESSIBLE, "GetState", &()).unwrap_or_default()
    }

    fn props(&self, e: &El, with_value: bool) -> Props {
        let raw = self.role_name(e);
        let role = shape::atspi_role(&raw);
        let st = self.state(e);
        let attrs: HashMap<String, String> = self
            .get(e, ACCESSIBLE, "GetAttributes", &())
            .unwrap_or_default();
        let (x, y, w, h) = self
            .get::<(i32, i32, i32, i32)>(e, "org.a11y.atspi.Component", "GetExtents", &(0u32,))
            .unwrap_or_default();
        let value = (with_value && raw != "password text" && shape::has_value(&role))
            .then(|| self.value(e))
            .flatten();
        Props {
            name: self
                .property(e, ACCESSIBLE, "Name")
                .and_then(|v| String::try_from(v).ok())
                .unwrap_or_default(),
            id: attrs
                .get("id")
                .or_else(|| attrs.get("accessible-id"))
                .cloned()
                .unwrap_or_default(),
            class: raw,
            role,
            rect: (x, y, w, h),
            enabled: shape::state_bit(&st, ENABLED) || shape::state_bit(&st, SENSITIVE),
            focused: shape::state_bit(&st, FOCUSED),
            offscreen: !shape::state_bit(&st, SHOWING),
            value,
        }
    }

    fn value(&self, e: &El) -> Option<String> {
        self.get::<String>(e, "org.a11y.atspi.Text", "GetText", &(0i32, -1i32))
            .or_else(|| {
                let v = self.property(e, "org.a11y.atspi.Value", "CurrentValue")?;
                f64::try_from(v).ok().map(|f| f.to_string())
            })
    }

    /// The accessible window of the X window `hwnd` (`None` = foreground).
    fn root(&self, hwnd: Option<i64>) -> Result<El> {
        let win = match hwnd {
            Some(h) => window::info(h)?,
            None => window::foreground()
                .ok_or_else(|| Error::NotFound("no foreground window".into()))?,
        };
        if win.pid == 0 {
            return Err(Error::NotFound("the window has no _NET_WM_PID".into()));
        }
        let desktop = El {
            bus: "org.a11y.atspi.Registry".into(),
            path: "/org/a11y/atspi/accessible/root".into(),
        };
        let mut frames = Vec::new();
        for app in self.kids(&desktop) {
            let pid = self
                .conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "GetConnectionUnixProcessID",
                    &(app.bus.as_str(),),
                )
                .ok()
                .and_then(|m| m.body().deserialize::<u32>().ok());
            if pid != Some(win.pid) {
                continue;
            }
            for k in self.kids(&app) {
                if WINDOW_ROLES.contains(&self.role_name(&k).as_str()) {
                    let name = self
                        .property(&k, ACCESSIBLE, "Name")
                        .and_then(|v| String::try_from(v).ok())
                        .unwrap_or_default();
                    let active = shape::state_bit(&self.state(&k), ACTIVE);
                    frames.push((k, (name, active)));
                }
            }
        }
        let meta: Vec<_> = frames.iter().map(|f| f.1.clone()).collect();
        let i = shape::pick_frame(&win.title, &meta)
            .ok_or_else(|| Error::NotFound("no AT-SPI window for that X window".into()))?;
        Ok(frames.swap_remove(i).0)
    }
}

/// The element tree of a window (`None` = foreground), at most `max_depth` levels and
/// `max_nodes` nodes deep-first; the root's `truncated` says whether the budget cut it short.
pub fn tree(ui: &Ui, hwnd: Option<i64>, max_depth: u32, max_nodes: usize) -> Result<Node> {
    let root = ui.root(hwnd)?;
    Ok(shape::build_tree(
        &root,
        &|e| ui.props(e, true),
        &|e| ui.kids(e),
        max_depth,
        max_nodes,
    ))
}

/// Maps a D-Bus failure: a missing interface / method is `Unsupported(what)`.
fn fail(e: zbus::Error, what: &'static str) -> ActError {
    match &e {
        zbus::Error::MethodError(n, ..)
            if n.ends_with("UnknownInterface")
                || n.ends_with("UnknownMethod")
                || n.ends_with("UnknownProperty") =>
        {
            ActError::Unsupported(what)
        }
        _ => ActError::Kit(os("AT-SPI call", e)),
    }
}

fn truthy(m: Message, what: &str) -> std::result::Result<(), ActError> {
    match m.body().deserialize::<bool>() {
        Ok(false) => Err(ActError::Kit(Error::Os(format!("{what} was refused")))),
        _ => Ok(()),
    }
}

impl Ui {
    fn actions(&self, e: &El) -> Vec<String> {
        self.get::<Vec<(String, String, String)>>(e, "org.a11y.atspi.Action", "GetActions", &())
            .unwrap_or_default()
            .into_iter()
            .map(|a| a.0.to_lowercase())
            .collect()
    }

    /// Runs the first action whose name is in `names` (else action 0 if `any`).
    fn do_action(
        &self,
        e: &El,
        names: &[&str],
        any: bool,
        what: &'static str,
    ) -> std::result::Result<(), ActError> {
        let acts = self.actions(e);
        let i = names
            .iter()
            .find_map(|n| acts.iter().position(|a| a == n))
            .or((any && !acts.is_empty()).then_some(0))
            .ok_or(ActError::Unsupported(what))?;
        let m = self
            .call(e, "org.a11y.atspi.Action", "DoAction", &(i as i32,))
            .map_err(|x| fail(x, what))?;
        truthy(m, "DoAction")
    }

    fn perform(&self, e: &El, a: &Act) -> std::result::Result<(), ActError> {
        match a {
            Act::Invoke => self.do_action(e, &["click", "press", "activate"], true, "Invoke"),
            Act::Toggle => self.do_action(e, &["toggle", "click"], false, "Toggle"),
            Act::Expand | Act::Collapse => {
                let want = matches!(a, Act::Expand);
                if shape::state_bit(&self.state(e), EXPANDED) == want {
                    return Ok(());
                }
                let n = if want { "expand" } else { "collapse" };
                self.do_action(e, &["expand or contract", n], false, "ExpandCollapse")
            }
            Act::Select => {
                let parent = self
                    .property(e, ACCESSIBLE, "Parent")
                    .and_then(|v| <(String, OwnedObjectPath)>::try_from(v).ok())
                    .ok_or(ActError::Unsupported("SelectionItem"))?;
                let parent = El {
                    bus: parent.0,
                    path: parent.1.to_string(),
                };
                let idx: i32 = self
                    .get(e, ACCESSIBLE, "GetIndexInParent", &())
                    .ok_or(ActError::Unsupported("SelectionItem"))?;
                let m = self
                    .call(&parent, "org.a11y.atspi.Selection", "SelectChild", &(idx,))
                    .map_err(|x| fail(x, "SelectionItem"))?;
                truthy(m, "SelectChild")
            }
            Act::SetValue(v) => {
                match self.call(
                    e,
                    "org.a11y.atspi.EditableText",
                    "SetTextContents",
                    &(v.as_str(),),
                ) {
                    Ok(m) => truthy(m, "SetTextContents"),
                    Err(x) => match fail(x, "Value") {
                        ActError::Unsupported(_) => {
                            let f: f64 = v
                                .trim()
                                .parse()
                                .map_err(|_| ActError::Unsupported("Value"))?;
                            self.call(
                                e,
                                PROPS,
                                "Set",
                                &("org.a11y.atspi.Value", "CurrentValue", Value::F64(f)),
                            )
                            .map(drop)
                            .map_err(|x| fail(x, "Value"))
                        }
                        other => Err(other),
                    },
                }
            }
            Act::Focus => {
                let m = self
                    .call(e, "org.a11y.atspi.Component", "GrabFocus", &())
                    .map_err(|x| fail(x, "Focus"))?;
                truthy(m, "GrabFocus")
            }
        }
    }
}

/// Finds the `nth` element (depth-first, 0-based) of the window (`None` = foreground) that
/// matches `q`, performs `a` on it, and returns its properties.
pub fn act(
    ui: &Ui,
    hwnd: Option<i64>,
    q: &Query,
    nth: usize,
    a: Act,
) -> std::result::Result<Props, ActError> {
    let root = ui.root(hwnd)?;
    let (el, props) = shape::find_nth(&root, &|e| ui.props(e, false), &|e| ui.kids(e), q, nth)
        .map_err(|candidates| ActError::NoMatch { candidates })?;
    ui.perform(&el, &a)?;
    Ok(props)
}

#[cfg(test)]
mod tests {
    use super::accept_bus;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn only_session_owned_unix_path_sockets() {
        let dir = std::env::temp_dir().join(format!("dk-atspi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("bus_0");
        let _l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let file = dir.join("file");
        std::fs::write(&file, b"x").unwrap();
        let uid = std::fs::metadata(&sock).unwrap().uid();
        let s = sock.display();
        assert_eq!(
            accept_bus(&format!("unix:path={s},guid=00ff"), uid),
            Some(format!("unix:path={s}"))
        );
        assert_eq!(accept_bus(&format!("unix:path={s}"), uid + 1), None);
        assert_eq!(
            accept_bus(&format!("unix:path={}", file.display()), uid),
            None
        );
        for bad in [
            "unixexec:path=/bin/sh,argv1=-c",
            "tcp:host=127.0.0.1,port=1",
            "unix:abstract=/tmp/dbus-x",
            "unix:path=relative/bus_0",
            "",
        ] {
            assert_eq!(accept_bus(bad, uid), None, "{bad}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

//! The graphical login, found through `loginctl` and the environment of its processes.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::collections::HashMap;

#[cfg(target_os = "linux")]
use std::{fs, process::Command};

#[cfg(target_os = "linux")]
use super::SessionState;

/// The active local graphical session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graphical {
    /// The logind session id.
    pub id: String,
    pub uid: u32,
    pub user: String,
    /// `x11` or `wayland`.
    pub kind: String,
    pub locked: bool,
    /// The full environment of one of the session's processes (has `DISPLAY` or `WAYLAND_DISPLAY`).
    pub env: Vec<(String, String)>,
}

/// `loginctl show-session` output (`Key=Value` per line).
pub(crate) fn parse_show(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

/// Session ids from `loginctl list-sessions --no-legend`, skipping `manager` and other
/// non-`user` classes (the class is the sixth column).
pub(crate) fn parse_sessions(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.get(5) == Some(&"user")).then(|| f[0].to_owned())
        })
        .collect()
}

/// The properties of a session that make it the one to serve: local, active, x11 or wayland.
pub(crate) fn usable(p: &HashMap<String, String>) -> Option<(String, String, bool)> {
    let get = |k: &str| p.get(k).map(String::as_str);
    let kind = get("Type").filter(|t| matches!(*t, "x11" | "wayland"))?;
    (get("Active") == Some("yes") && get("Remote") == Some("no") && get("Class") == Some("user"))
        .then(|| {
            (
                get("Id").unwrap_or_default().to_owned(),
                kind.to_owned(),
                get("LockedHint") == Some("yes"),
            )
        })
}

/// `/proc/<pid>/environ` (NUL separated `K=V`).
pub(crate) fn parse_environ(raw: &[u8]) -> Vec<(String, String)> {
    raw.split(|&b| b == 0)
        .filter_map(|kv| {
            let kv = String::from_utf8_lossy(kv);
            let (k, v) = kv.split_once('=')?;
            Some((k.to_owned(), v.to_owned()))
        })
        .collect()
}

/// The first environment with a display, preferring one that also has `XAUTHORITY`.
pub(crate) fn pick_env(envs: Vec<Vec<(String, String)>>) -> Option<Vec<(String, String)>> {
    let has = |e: &[(String, String)], k: &str| e.iter().any(|(n, _)| n == k);
    let shown = |e: &&Vec<(String, String)>| has(e, "DISPLAY") || has(e, "WAYLAND_DISPLAY");
    let i = envs
        .iter()
        .position(|e| shown(&e) && has(e, "XAUTHORITY"))
        .or_else(|| envs.iter().position(|e| shown(&e)))?;
    envs.into_iter().nth(i)
}

#[cfg(target_os = "linux")]
fn loginctl(args: &[&str]) -> Option<String> {
    let out = Command::new("loginctl").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Environments of the processes of `uid`, in pid order.
#[cfg(target_os = "linux")]
fn user_envs(uid: u32) -> Vec<Vec<(String, String)>> {
    use std::os::unix::fs::MetadataExt;
    let mut pids: Vec<u32> = fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .collect();
    pids.sort_unstable();
    pids.into_iter()
        .filter(|p| fs::metadata(format!("/proc/{p}")).is_ok_and(|m| m.uid() == uid))
        .filter_map(|p| fs::read(format!("/proc/{p}/environ")).ok())
        .map(|raw| parse_environ(&raw))
        .collect()
}

/// The active local graphical user session, with the environment its processes run in; `None`
/// at a greeter, on a text console, or when no session process exposes a display.
#[cfg(target_os = "linux")]
pub fn graphical() -> Option<Graphical> {
    const PROPS: [&str; 10] = [
        "-pId",
        "-pName",
        "-pUser",
        "-pType",
        "-pState",
        "-pActive",
        "-pRemote",
        "-pLockedHint",
        "-pSeat",
        "-pClass",
    ];
    for id in parse_sessions(&loginctl(&["list-sessions", "--no-legend"])?) {
        let mut args = vec!["show-session", id.as_str()];
        args.extend(PROPS);
        let Some(p) = loginctl(&args).map(|t| parse_show(&t)) else {
            continue;
        };
        let Some((id, kind, locked)) = usable(&p) else {
            continue;
        };
        let Some(uid) = p.get("User").and_then(|u| u.parse().ok()) else {
            continue;
        };
        let Some(env) = pick_env(user_envs(uid)) else {
            continue;
        };
        return Some(Graphical {
            id,
            uid,
            user: p.get("Name").cloned().unwrap_or_default(),
            kind,
            locked,
            env,
        });
    }
    None
}

/// `Active` or `Locked` from logind's `LockedHint`; `Unknown` without a graphical session.
#[cfg(target_os = "linux")]
pub fn state() -> SessionState {
    match graphical() {
        Some(g) if g.locked => SessionState::Locked,
        Some(_) => SessionState::Active,
        None => SessionState::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str =
        "1 1000 xubuntu seat0 1340 user    - no -\n2 1000 xubuntu -     1353 manager - no -\n";
    const SHOW: &str = "Id=1\nName=xubuntu\nSeat=seat0\nRemote=no\nType=x11\nClass=user\nActive=yes\nState=active\nLockedHint=no\n";

    #[test]
    fn manager_sessions_are_skipped() {
        assert_eq!(parse_sessions(LIST), vec!["1"]);
        assert!(parse_sessions("").is_empty());
    }

    #[test]
    fn show_is_key_value() {
        let p = parse_show(SHOW);
        assert_eq!(p["Name"], "xubuntu");
        assert_eq!(usable(&p), Some(("1".into(), "x11".into(), false)));
    }

    #[test]
    fn only_active_local_graphical_user_sessions_are_usable() {
        for (k, v) in [
            ("Active", "no"),
            ("Remote", "yes"),
            ("Type", "tty"),
            ("Class", "greeter"),
        ] {
            let mut p = parse_show(SHOW);
            p.insert(k.into(), v.into());
            assert_eq!(usable(&p), None, "{k}={v}");
        }
        let mut p = parse_show(SHOW);
        p.insert("LockedHint".into(), "yes".into());
        assert_eq!(usable(&p).map(|u| u.2), Some(true));
    }

    #[test]
    fn xfce_session_environ_yields_display_and_xauthority() {
        let raw = b"HOME=/home/xubuntu\0DISPLAY=:0\0XAUTHORITY=/home/xubuntu/.Xauthority\0";
        let env = pick_env(vec![parse_environ(raw)]).unwrap();
        assert!(env.contains(&("DISPLAY".into(), ":0".into())));
        assert!(env.contains(&("XAUTHORITY".into(), "/home/xubuntu/.Xauthority".into())));
    }

    #[test]
    fn environ_is_split_on_nul() {
        let e = parse_environ(b"DISPLAY=:0\0XAUTHORITY=/home/x/.Xauthority\0BAD\0A=b=c\0");
        assert_eq!(e.len(), 3);
        assert_eq!(e[2], ("A".into(), "b=c".into()));
    }

    #[test]
    fn env_prefers_a_display_with_xauthority() {
        let v = |s: &[&str]| {
            s.iter()
                .map(|k| (k.to_string(), "1".to_string()))
                .collect::<Vec<_>>()
        };
        let (none, disp, both) = (v(&["A"]), v(&["DISPLAY"]), v(&["DISPLAY", "XAUTHORITY"]));
        assert_eq!(
            pick_env(vec![none.clone(), disp.clone(), both.clone()]),
            Some(both)
        );
        assert_eq!(pick_env(vec![none.clone(), disp.clone()]), Some(disp));
        assert_eq!(pick_env(vec![none]), None);
    }
}

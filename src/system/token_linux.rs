//! Identities for launching programs: the session user's, root with the session's environment,
//! and plain root. Needs root.

use std::fs;

pub use super::Who;
use crate::process::parse_passwd;
use crate::session::graphical;
use crate::{Error, Result};

const SYSTEM_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Who to run as, and the environment to run with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub uid: u32,
    pub gid: u32,
    pub user: String,
    pub home: String,
    pub env: Vec<(String, String)>,
}

fn no_session() -> Error {
    Error::NotFound("no graphical session".into())
}

fn root(env: Vec<(String, String)>) -> Identity {
    Identity {
        uid: 0,
        gid: 0,
        user: "root".into(),
        home: "/root".into(),
        env,
    }
}

/// `env` with these names set to the given values.
fn with(mut env: Vec<(String, String)>, set: &[(&str, &str)]) -> Vec<(String, String)> {
    env.retain(|(k, _)| !set.iter().any(|(n, _)| n == k));
    env.extend(set.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    env
}

/// Root's environment for `Who::Admin`. The session user wrote `env`, so only its checked display
/// variables and plain locale names reach root (no `LD_PRELOAD`, `PATH`, `SHELL`, ...), plus root's
/// own `PATH`, `HOME`, `USER` and `LOGNAME`.
fn admin_env(
    uid: u32,
    env: &[(String, String)],
    run_dir: &std::path::Path,
) -> Vec<(String, String)> {
    const LOCALE: [&str; 5] = ["LANG", "LANGUAGE", "LC_ALL", "LC_CTYPE", "LC_MESSAGES"];
    // a locale name with a `/` is a path glibc loads locale data from
    let plain = |v: &str| {
        !v.is_empty()
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'@' | b'-' | b':'))
    };
    let mut out: Vec<(String, String)> = env
        .iter()
        .filter(|(k, v)| LOCALE.contains(&k.as_str()) && plain(v))
        .cloned()
        .collect();
    out.extend(crate::session::display_env::display_env(uid, env, run_dir));
    let set = [
        ("PATH", SYSTEM_PATH),
        ("HOME", "/root"),
        ("USER", "root"),
        ("LOGNAME", "root"),
    ];
    with(out, &set)
}

/// The identity of `who`. `User` and `Admin` need a graphical session (`NotFound` otherwise).
pub fn for_session(who: Who) -> Result<Identity> {
    match who {
        Who::System => Ok(root(
            [
                ("PATH", SYSTEM_PATH),
                ("HOME", "/root"),
                ("USER", "root"),
                ("LOGNAME", "root"),
            ]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into(),
        )),
        Who::Admin => {
            let g = graphical().ok_or_else(no_session)?;
            Ok(root(admin_env(
                g.uid,
                &g.env,
                std::path::Path::new(crate::session::RUN_DIR),
            )))
        }
        Who::User => {
            let g = graphical().ok_or_else(no_session)?;
            let passwd = fs::read_to_string("/etc/passwd")
                .ok()
                .and_then(|t| parse_passwd(&t, g.uid))
                .ok_or_else(|| Error::Os(format!("no passwd entry for uid {}", g.uid)))?;
            Ok(Identity {
                uid: g.uid,
                gid: passwd.gid,
                user: g.user,
                home: passwd.home,
                env: g.env,
            })
        }
    }
}

/// The user logged in on the graphical session; `None` if nobody is.
pub fn session_user() -> Option<String> {
    graphical().map(|g| g.user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_replaces_and_adds() {
        let env = vec![
            ("HOME".to_owned(), "/home/x".to_owned()),
            ("A".into(), "b".into()),
        ];
        let out = with(env, &[("HOME", "/root"), ("USER", "root")]);
        assert_eq!(out.iter().filter(|(k, _)| k == "HOME").count(), 1);
        assert!(out.contains(&("HOME".into(), "/root".into())));
        assert!(out.contains(&("USER".into(), "root".into())));
        assert!(out.contains(&("A".into(), "b".into())));
    }

    #[test]
    fn admin_env_keeps_only_checked_session_vars() {
        let uid = unsafe { libc::geteuid() };
        let dir = std::env::temp_dir().join(format!("dk-admin-env-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let xauth = dir.join("xauth");
        fs::write(&xauth, b"cookie").unwrap();
        let bus = format!("unix:path=/run/user/{uid}/bus");
        let pairs = |v: &[(&str, &str)]| -> Vec<(String, String)> {
            v.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let env = pairs(&[
            ("DISPLAY", ":0"),
            ("XAUTHORITY", xauth.to_str().unwrap()),
            ("DBUS_SESSION_BUS_ADDRESS", &bus),
            ("LANG", "en_US.UTF-8"),
            ("LANGUAGE", "en_US:en"),
            ("LC_ALL", "/home/u/evil"),
            ("LD_PRELOAD", "/home/u/evil.so"),
            ("PATH", "/home/u/bin"),
            ("SHELL", "/home/u/sh"),
            ("HOME", "/home/u"),
        ]);
        let run = dir.join("run");
        let out = admin_env(uid, &env, &run);
        let get = |k: &str| out.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("DISPLAY"), Some(":0"));
        assert_eq!(get("DBUS_SESSION_BUS_ADDRESS"), Some(bus.as_str()));
        let copy = run.join(format!("xauth-{uid}"));
        assert_eq!(get("XAUTHORITY"), copy.to_str());
        assert_eq!(get("LANG"), Some("en_US.UTF-8"));
        assert_eq!(get("LANGUAGE"), Some("en_US:en"));
        assert_eq!(get("PATH"), Some(SYSTEM_PATH));
        assert_eq!(get("HOME"), Some("/root"));
        for k in ["LC_ALL", "LD_PRELOAD", "SHELL"] {
            assert_eq!(get(k), None, "{k}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn system_has_no_desktop_env() {
        let id = for_session(Who::System).unwrap();
        assert_eq!((id.uid, id.gid, id.home.as_str()), (0, 0, "/root"));
        assert!(!id.env.iter().any(|(k, _)| k == "DISPLAY"));
    }
}

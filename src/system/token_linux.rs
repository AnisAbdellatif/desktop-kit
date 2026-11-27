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
            let set = [("HOME", "/root"), ("USER", "root"), ("LOGNAME", "root")];
            Ok(root(with(g.env, &set)))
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
    fn system_has_no_desktop_env() {
        let id = for_session(Who::System).unwrap();
        assert_eq!((id.uid, id.gid, id.home.as_str()), (0, 0, "/root"));
        assert!(!id.env.iter().any(|(k, _)| k == "DISPLAY"));
    }
}

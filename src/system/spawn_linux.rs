//! Launch a program as an `Identity`, in its own session.

use std::ffi::CString;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::token::Identity;
use crate::{Error, Result, error};

/// What to start. `show` is ignored on Linux.
pub struct Spawn<'a> {
    pub token: &'a Identity,
    pub argv: &'a [String],
    pub cwd: Option<&'a str>,
    pub show: bool,
    pub capture: bool,
}

/// A started process. The caller reads `stdout` / `stderr` (on threads, to avoid deadlock).
pub struct Child {
    pub pid: u32,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
    process: Mutex<std::process::Child>,
}

fn code(s: ExitStatus) -> u32 {
    s.code()
        .map_or_else(|| 128 + s.signal().unwrap_or(0) as u32, |c| c as u32)
}

impl Child {
    /// The exit code (128 + signal if killed) once the process ends; `None` if it is still
    /// running after `timeout`.
    pub fn wait(&self, timeout: Duration) -> Option<u32> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(Some(s)) = self.process.lock().ok()?.try_wait() {
                return Some(code(s));
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn alive(&self) -> bool {
        self.process
            .lock()
            .is_ok_and(|mut p| matches!(p.try_wait(), Ok(None)))
    }

    /// SIGKILLs the process and waits up to 3 s for it to go.
    pub fn kill(&self) {
        if let Ok(mut p) = self.process.lock() {
            let _ = p.kill();
        }
        self.wait(Duration::from_secs(3));
    }
}

fn file(fd: impl Into<OwnedFd>) -> File {
    File::from(fd.into())
}

/// Starts `argv` as `s.token`. A program that cannot be started is `Os("cannot start ...")`.
pub fn spawn(s: Spawn) -> Result<Child> {
    let Some(program) = s.argv.first() else {
        return Err(Error::Os("argv must name an executable".into()));
    };
    let id = s.token;
    let user = CString::new(id.user.as_str()).map_err(|e| error::os("user name", e))?;
    let (uid, gid) = (id.uid, id.gid);
    let pipe = || {
        if s.capture {
            Stdio::piped()
        } else {
            Stdio::null()
        }
    };
    let mut cmd = Command::new(program);
    cmd.args(&s.argv[1..])
        .env_clear()
        .envs(id.env.iter().map(|(k, v)| (k, v)))
        .current_dir(s.cwd.unwrap_or(&id.home))
        .stdin(Stdio::null())
        .stdout(pipe())
        .stderr(pipe());
    // SAFETY: only async-signal-safe libc calls between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if uid != 0
                && libc::geteuid() == 0
                && (libc::initgroups(user.as_ptr(), gid as _) != 0
                    || libc::setgid(gid) != 0
                    || libc::setuid(uid) != 0)
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| error::os(&format!("cannot start {program:?}"), e))?;
    Ok(Child {
        pid: child.id(),
        stdout: child.stdout.take().map(file),
        stderr: child.stderr.take().map(file),
        process: Mutex::new(child),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::token::{Who, for_session};

    fn sh(script: &str) -> Vec<String> {
        ["/bin/sh", "-c", script].map(String::from).into()
    }

    #[test]
    fn exit_code_is_code_or_128_plus_signal() {
        assert_eq!(code(ExitStatus::from_raw(3 << 8)), 3);
        assert_eq!(code(ExitStatus::from_raw(9)), 137);
    }

    #[test]
    fn runs_captures_and_reports_the_exit_code() {
        let id = for_session(if cfg!(target_os = "macos") {
            Who::User
        } else {
            Who::System
        })
        .unwrap();
        let argv = sh("echo hi; exit 3");
        let mut c = spawn(Spawn {
            token: &id,
            argv: &argv,
            cwd: Some("/"),
            show: true,
            capture: true,
        })
        .unwrap();
        assert_eq!(c.wait(Duration::from_secs(5)), Some(3));
        let mut out = String::new();
        std::io::Read::read_to_string(&mut c.stdout.take().unwrap(), &mut out).unwrap();
        assert_eq!(out, "hi\n");
    }

    #[test]
    fn kill_and_missing_program() {
        let id = for_session(if cfg!(target_os = "macos") {
            Who::User
        } else {
            Who::System
        })
        .unwrap();
        let argv = sh("sleep 30");
        let c = spawn(Spawn {
            token: &id,
            argv: &argv,
            cwd: Some("/"),
            show: true,
            capture: false,
        })
        .unwrap();
        assert!(c.alive());
        assert_eq!(c.wait(Duration::from_millis(50)), None);
        c.kill();
        assert!(!c.alive());
        let nope = vec!["/nonexistent/x".to_string()];
        let e = spawn(Spawn {
            token: &id,
            argv: &nope,
            cwd: None,
            show: true,
            capture: false,
        });
        assert!(matches!(e, Err(Error::Os(m)) if m.starts_with("cannot start")));
    }
}

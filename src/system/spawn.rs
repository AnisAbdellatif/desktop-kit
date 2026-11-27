//! Starting a program (no shell) with a given token on the user's interactive desktop.

use std::ffi::c_void;
use std::fs::File;
use std::os::windows::io::FromRawHandle;
use std::time::Duration;

use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, GetExitCodeProcess,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW,
    TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::GetUserProfileDirectoryW;
use windows::core::{PCWSTR, PWSTR};

use super::cmdline;
use super::token::{self, OwnedHandle};
use crate::{Error, Result, error};

/// What to start. `capture` pipes stdout and stderr back (stdin reads nothing); `show: false`
/// gives the program no console window.
pub struct Spawn<'a> {
    pub token: &'a OwnedHandle,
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
    process: OwnedHandle,
}

impl Child {
    /// The exit code once the process ends; `None` if it is still running after `timeout`.
    pub fn wait(&self, timeout: Duration) -> Option<u32> {
        let ms = timeout.as_millis().min(u32::MAX as u128 - 1) as u32;
        if unsafe { WaitForSingleObject(self.process.raw(), ms) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0u32;
        unsafe { GetExitCodeProcess(self.process.raw(), &mut code) }
            .ok()
            .map(|_| code)
    }

    pub fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.process.raw(), 0) != WAIT_OBJECT_0 }
    }

    /// Terminates the process and waits up to 3 s for it to go.
    pub fn kill(&self) {
        unsafe {
            let _ = TerminateProcess(self.process.raw(), 1);
            WaitForSingleObject(self.process.raw(), 3000);
        }
    }
}

/// An anonymous pipe: our read end, and a write end the child may inherit.
fn pipe() -> Result<(File, OwnedHandle)> {
    let (mut r, mut w) = (HANDLE::default(), HANDLE::default());
    unsafe {
        CreatePipe(&mut r, &mut w, None, 0).map_err(|e| error::os("CreatePipe", e))?;
        let _ = SetHandleInformation(w, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT);
        Ok((File::from_raw_handle(r.0), OwnedHandle::new(w)))
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

struct EnvBlock(*mut c_void);

impl Drop for EnvBlock {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyEnvironmentBlock(self.0);
        }
    }
}

fn profile_dir(tok: HANDLE) -> Option<String> {
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    unsafe { GetUserProfileDirectoryW(tok, Some(PWSTR(buf.as_mut_ptr())), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(
        &buf[..len.saturating_sub(1) as usize],
    ))
}

struct Launch<'a> {
    token: HANDLE,
    argv: &'a [String],
    cwd: Option<&'a [u16]>,
    env: Option<*const c_void>,
    flags: PROCESS_CREATION_FLAGS,
    stdio: Option<[HANDLE; 3]>,
}

/// CreateProcessAsUser on `winsta0\default`; returns the process handle and pid.
fn create(l: Launch) -> Result<(OwnedHandle, u32)> {
    let mut line = wide(&cmdline::join(l.argv));
    let mut desktop = wide("winsta0\\default");
    let mut si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        ..Default::default()
    };
    if let Some([i, o, e]) = l.stdio {
        si.dwFlags = STARTF_USESTDHANDLES;
        (si.hStdInput, si.hStdOutput, si.hStdError) = (i, o, e);
    }
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessAsUserW(
            Some(l.token),
            None,
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            l.stdio.is_some(),
            l.flags,
            l.env,
            l.cwd.map_or(PCWSTR::null(), |c| PCWSTR(c.as_ptr())),
            &si,
            &mut pi,
        )
    }
    .map_err(|e| error::os(&format!("cannot start {:?}", l.argv[0]), e))?;
    unsafe {
        let _ = CloseHandle(pi.hThread);
    }
    Ok((OwnedHandle::new(pi.hProcess), pi.dwProcessId))
}

/// Starts `s.argv` with `s.token`, the token's environment, in `s.cwd` or the user's profile
/// directory (or `C:\`).
pub fn spawn(s: Spawn) -> Result<Child> {
    if s.argv.is_empty() {
        return Err(Error::Os("argv must name an executable".into()));
    }
    let tok = s.token.raw();
    let mut env = std::ptr::null_mut();
    unsafe { CreateEnvironmentBlock(&mut env, Some(tok), false) }
        .map_err(|e| error::os("CreateEnvironmentBlock", e))?;
    let env = EnvBlock(env);
    let cwd = wide(
        &s.cwd
            .map(str::to_owned)
            .or_else(|| profile_dir(tok))
            .unwrap_or_else(|| "C:\\".into()),
    );
    let mut flags = CREATE_UNICODE_ENVIRONMENT;
    if !s.show {
        flags |= CREATE_NO_WINDOW;
    }
    let mut launch = Launch {
        token: tok,
        argv: s.argv,
        cwd: Some(&cwd),
        env: Some(env.0),
        flags,
        stdio: None,
    };
    if !s.capture {
        let (process, pid) = create(launch)?;
        return Ok(Child {
            pid,
            stdout: None,
            stderr: None,
            process,
        });
    }
    // shortcut: inheritable handles of concurrent spawns can leak into each other's child; callers cap the wait for EOF
    let (out_r, out_w) = pipe()?;
    let (err_r, err_w) = pipe()?;
    let (_in_r, in_w) = pipe()?;
    launch.stdio = Some([in_w.raw(), out_w.raw(), err_w.raw()]);
    let (process, pid) = create(launch)?;
    // our write ends must close, or the readers never see EOF
    drop((out_w, err_w, in_w));
    Ok(Child {
        pid,
        stdout: Some(out_r),
        stderr: Some(err_r),
        process,
    })
}

/// Starts `argv` as a copy of our own (SYSTEM) token moved into `session`, hidden, with our
/// environment. This is how a service in session 0 starts its helper in the user's session.
pub fn into_session(session: u32, argv: &[String]) -> Result<Child> {
    if argv.is_empty() {
        return Err(Error::Os("argv must name an executable".into()));
    }
    let tok = token::own(Some(session))?;
    let (process, pid) = create(Launch {
        token: tok.raw(),
        argv,
        cwd: None,
        env: None,
        flags: CREATE_NO_WINDOW,
        stdio: None,
    })?;
    Ok(Child {
        pid,
        stdout: None,
        stderr: None,
        process,
    })
}

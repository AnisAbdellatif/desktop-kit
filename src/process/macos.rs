//! libproc. Unreadable fields are `None`; a process that vanishes mid-read is skipped.

use std::ffi::CStr;
use std::mem::{size_of, zeroed};

use super::{ProcessInfo, tree};
use crate::{Error, Result};

fn info<T>(pid: i32, flavor: i32) -> Option<T> {
    let mut v: T = unsafe { zeroed() };
    let size = size_of::<T>() as i32;
    let n = unsafe { libc::proc_pidinfo(pid, flavor, 0, (&mut v as *mut T).cast(), size) };
    (n == size).then_some(v)
}

fn user(uid: u32) -> String {
    let p = unsafe { libc::getpwuid(uid) };
    if p.is_null() {
        return uid.to_string();
    }
    unsafe { CStr::from_ptr((*p).pw_name) }
        .to_string_lossy()
        .into_owned()
}

// shortcut: libc marks mach_timebase_info deprecated; avoids a mach2 dependency
#[allow(deprecated)]
fn nanos(ticks: u64) -> u64 {
    let mut t = libc::mach_timebase_info { numer: 0, denom: 0 };
    unsafe { libc::mach_timebase_info(&mut t) };
    ticks * u64::from(t.numer) / u64::from(t.denom.max(1))
}

pub(super) fn list() -> Result<Vec<ProcessInfo>> {
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if n <= 0 {
        return Err(Error::Os("proc_listallpids failed".into()));
    }
    let mut pids = vec![0i32; n as usize + 64];
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) };
    let mut out = Vec::new();
    for &pid in pids.iter().take(n.max(0) as usize).filter(|&&p| p > 0) {
        let Some(b) = info::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO) else {
            continue;
        };
        let task = info::<libc::proc_taskinfo>(pid, libc::PROC_PIDTASKINFO);
        let raw = if b.pbi_name[0] != 0 {
            b.pbi_name.as_ptr()
        } else {
            b.pbi_comm.as_ptr()
        };
        let name = unsafe { CStr::from_ptr(raw) }
            .to_string_lossy()
            .into_owned();
        out.push(ProcessInfo {
            pid: pid as u32,
            ppid: b.pbi_ppid,
            name,
            cmdline: None,
            session: None,
            user: Some(user(b.pbi_uid)),
            cpu_ms: task.map(|t| nanos(t.pti_total_user + t.pti_total_system) / 1_000_000),
            memory: task.map(|t| t.pti_resident_size),
            started: Some(b.pbi_start_tvsec),
        });
    }
    Ok(out)
}

fn sigkill(pid: u32) -> Result<()> {
    if unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) } == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    Err(if e.raw_os_error() == Some(libc::ESRCH) {
        Error::NotFound(format!("no process {pid}"))
    } else {
        crate::error::os(&format!("kill {pid}"), e)
    })
}

pub(super) fn kill(pid: u32, with_tree: bool) -> Result<()> {
    if !with_tree {
        return sigkill(pid);
    }
    let rows: Vec<tree::Row> = list()?.iter().map(|p| (p.pid, p.ppid, p.started)).collect();
    let victims = tree::descendants(&rows, pid);
    // a child that already exited is not a failure; the root's result is the answer
    for &child in &victims[..victims.len() - 1] {
        let _ = sigkill(child);
    }
    sigkill(pid)
}

//! Reading one process's details; every read can fail on a protected process and then yields `None`.

use std::collections::HashMap;
use std::ffi::c_void;

use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, UNICODE_STRING};
use windows::Win32::Security::{
    GetLengthSid, GetTokenInformation, LookupAccountSidW, PSID, SID_NAME_USE, TOKEN_QUERY,
    TOKEN_USER, TokenUser,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};
use windows::core::{PCWSTR, PWSTR};

use super::unix_secs;

/// Closes the handle on drop.
pub(super) struct Handle(pub HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(super) fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Handle> {
    unsafe { OpenProcess(access, false, pid) }.ok().map(Handle)
}

/// SID bytes → `DOMAIN\user`, so each account is looked up once per listing.
pub(super) type Names = HashMap<Vec<u8>, Option<String>>;

#[derive(Default)]
pub(super) struct Details {
    pub cmdline: Option<String>,
    pub session: Option<u32>,
    pub user: Option<String>,
    pub cpu_ms: Option<u64>,
    pub memory: Option<u64>,
    pub started: Option<u64>,
}

pub(super) fn details(pid: u32, names: &mut Names) -> Details {
    let mut d = Details::default();
    let mut sid = 0u32;
    if unsafe { ProcessIdToSessionId(pid, &mut sid) }.is_ok() {
        d.session = Some(sid);
    }
    let Some(h) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ)
        .or_else(|| open(pid, PROCESS_QUERY_LIMITED_INFORMATION))
    else {
        return d;
    };
    (d.cpu_ms, d.started) = times(h.0);
    d.memory = memory(h.0);
    d.user = user(h.0, names);
    d.cmdline = cmdline(h.0);
    d
}

fn ticks(t: FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}

fn times(h: HANDLE) -> (Option<u64>, Option<u64>) {
    let (mut c, mut e, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    if unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) }.is_err() {
        return (None, None);
    }
    (Some((ticks(k) + ticks(u)) / 10_000), unix_secs(ticks(c)))
}

fn memory(h: HANDLE) -> Option<u64> {
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    unsafe { K32GetProcessMemoryInfo(h, &mut m, cb) }
        .as_bool()
        .then_some(m.WorkingSetSize as u64)
}

fn user(h: HANDLE, names: &mut Names) -> Option<String> {
    let mut tok = HANDLE::default();
    unsafe { OpenProcessToken(h, TOKEN_QUERY, &mut tok) }.ok()?;
    let tok = Handle(tok);
    let mut len = 0u32;
    let _ = unsafe { GetTokenInformation(tok.0, TokenUser, None, 0, &mut len) };
    if len == 0 {
        return None;
    }
    // u64 elements keep the buffer aligned for the TOKEN_USER the kernel writes into it
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    unsafe {
        GetTokenInformation(
            tok.0,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            len,
            &mut len,
        )
    }
    .ok()?;
    let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let key = unsafe { std::slice::from_raw_parts(sid.0.cast::<u8>(), GetLengthSid(sid) as usize) }
        .to_vec();
    names.entry(key).or_insert_with(|| account(sid)).clone()
}

fn account(sid: PSID) -> Option<String> {
    let (mut name, mut dom) = ([0u16; 256], [0u16; 256]);
    let (mut nl, mut dl) = (name.len() as u32, dom.len() as u32);
    let mut kind = SID_NAME_USE::default();
    unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            sid,
            Some(PWSTR(name.as_mut_ptr())),
            &mut nl,
            Some(PWSTR(dom.as_mut_ptr())),
            &mut dl,
            &mut kind,
        )
    }
    .ok()?;
    let (n, d) = (
        String::from_utf16_lossy(&name[..nl as usize]),
        String::from_utf16_lossy(&dom[..dl as usize]),
    );
    Some(if d.is_empty() { n } else { format!("{d}\\{n}") })
}

/// `ProcessCommandLineInformation`: a UNICODE_STRING followed by its text, in one buffer.
fn cmdline(h: HANDLE) -> Option<String> {
    const CLASS: PROCESSINFOCLASS = PROCESSINFOCLASS(60);
    const MAX: usize = 1 << 20;
    let mut bytes = 2048usize;
    loop {
        let mut buf = vec![0u64; bytes.div_ceil(8)];
        let mut need = 0u32;
        let status = unsafe {
            NtQueryInformationProcess(
                h,
                CLASS,
                buf.as_mut_ptr().cast::<c_void>(),
                bytes as u32,
                &mut need,
            )
        };
        if status.0 == 0 {
            let us = unsafe { &*buf.as_ptr().cast::<UNICODE_STRING>() };
            let base = buf.as_ptr() as usize;
            let at = us.Buffer.0 as usize;
            let len = usize::from(us.Length);
            if len == 0 || at < base || at + len > base + bytes {
                return None;
            }
            let text = unsafe { std::slice::from_raw_parts(us.Buffer.0, len / 2) };
            return Some(String::from_utf16_lossy(text));
        }
        // STATUS_INFO_LENGTH_MISMATCH / STATUS_BUFFER_OVERFLOW / STATUS_BUFFER_TOO_SMALL
        let short = matches!(status.0 as u32, 0xC000_0004 | 0x8000_0005 | 0xC000_0023);
        if !short || need as usize <= bytes || need as usize > MAX {
            return None;
        }
        bytes = need as usize;
    }
}

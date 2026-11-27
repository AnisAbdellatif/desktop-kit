use windows::Win32::Foundation::ERROR_INVALID_PARAMETER;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

use super::ProcessInfo;
use super::query::{self, Handle};
use super::tree;
use crate::{Error, Result, error};

pub(super) fn list() -> Result<Vec<ProcessInfo>> {
    let snap = Handle(
        unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
            .map_err(|e| error::os("CreateToolhelp32Snapshot", e))?,
    );
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut names = query::Names::new();
    let mut out = Vec::new();
    let mut more = unsafe { Process32FirstW(snap.0, &mut entry) }.is_ok();
    while more {
        let end = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let d = query::details(entry.th32ProcessID, &mut names);
        out.push(ProcessInfo {
            pid: entry.th32ProcessID,
            ppid: entry.th32ParentProcessID,
            name: String::from_utf16_lossy(&entry.szExeFile[..end]),
            cmdline: d.cmdline,
            session: d.session,
            user: d.user,
            cpu_ms: d.cpu_ms,
            memory: d.memory,
            started: d.started,
        });
        more = unsafe { Process32NextW(snap.0, &mut entry) }.is_ok();
    }
    Ok(out)
}

fn terminate(pid: u32) -> Result<()> {
    let h = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }.map_err(|e| {
        if e.code() == ERROR_INVALID_PARAMETER.to_hresult() {
            Error::NotFound(format!("no process {pid}"))
        } else {
            error::os(&format!("OpenProcess {pid}"), e)
        }
    })?;
    let h = Handle(h);
    unsafe { TerminateProcess(h.0, 1) }
        .map_err(|e| error::os(&format!("TerminateProcess {pid}"), e))
}

pub(super) fn kill(pid: u32, with_tree: bool) -> Result<()> {
    if !with_tree {
        return terminate(pid);
    }
    let rows: Vec<tree::Row> = list()?.iter().map(|p| (p.pid, p.ppid, p.started)).collect();
    let victims = tree::descendants(&rows, pid);
    // a child that already exited is not a failure; the root's result is the answer
    for &child in &victims[..victims.len() - 1] {
        let _ = terminate(child);
    }
    terminate(pid)
}

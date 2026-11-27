//! `/proc`. Unreadable fields are `None`; a process that vanishes mid-read is skipped.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

#[cfg(target_os = "linux")]
use std::fs;

#[cfg(target_os = "linux")]
use super::{ProcessInfo, tree};
#[cfg(target_os = "linux")]
use crate::{Error, Result};

/// The fields of `/proc/<pid>/stat` we use.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Stat {
    pub state: char,
    pub ppid: u32,
    pub session: u32,
    pub utime: u64,
    pub stime: u64,
    pub starttime: u64,
}

/// Fields are counted after the last `)`: the command name may contain spaces and parentheses.
pub(crate) fn parse_stat(text: &str) -> Option<Stat> {
    let rest = &text[text.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    Some(Stat {
        state: f.first()?.chars().next()?,
        ppid: f.get(1)?.parse().ok()?,
        session: f.get(3)?.parse().ok()?,
        utime: f.get(11)?.parse().ok()?,
        stime: f.get(12)?.parse().ok()?,
        starttime: f.get(19)?.parse().ok()?,
    })
}

/// The real uid from `/proc/<pid>/status`.
pub(crate) fn parse_status_uid(text: &str) -> Option<u32> {
    text.lines()
        .find_map(|l| l.strip_prefix("Uid:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// `VmRSS` in bytes (absent for kernel threads).
pub(crate) fn parse_status_rss(text: &str) -> Option<u64> {
    let kb: u64 = text
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    Some(kb * 1024)
}

/// An `/etc/passwd` account.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Passwd {
    pub name: String,
    pub gid: u32,
    pub home: String,
}

pub(crate) fn parse_passwd(text: &str, uid: u32) -> Option<Passwd> {
    text.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() >= 6 && f[2].parse() == Ok(uid)).then(|| Passwd {
            name: f[0].to_owned(),
            gid: f[3].parse().unwrap_or(uid),
            home: f[5].to_owned(),
        })
    })
}

/// `btime` (boot time, unix seconds) from `/proc/stat`.
pub(crate) fn parse_btime(text: &str) -> Option<u64> {
    text.lines()
        .find_map(|l| l.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()
}

/// `/proc/<pid>/cmdline` with NULs as spaces; `None` if empty (kernel threads).
pub(crate) fn parse_cmdline(raw: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(raw);
    let s = s.trim_end_matches('\0').replace('\0', " ");
    (!s.is_empty()).then_some(s)
}

#[cfg(target_os = "linux")]
pub(super) fn list() -> Result<Vec<ProcessInfo>> {
    let passwd = fs::read_to_string("/etc/passwd").unwrap_or_default();
    let btime = fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|t| parse_btime(&t));
    let dir = fs::read_dir("/proc").map_err(|e| crate::error::os("read /proc", e))?;
    let mut out = Vec::new();
    for e in dir.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let base = format!("/proc/{pid}");
        let Some(stat) = fs::read_to_string(format!("{base}/stat"))
            .ok()
            .and_then(|t| parse_stat(&t))
        else {
            continue;
        };
        let Ok(name) = fs::read_to_string(format!("{base}/comm")) else {
            continue;
        };
        let status = fs::read_to_string(format!("{base}/status")).ok();
        out.push(ProcessInfo {
            pid,
            ppid: stat.ppid,
            name: name.trim_end().to_owned(),
            cmdline: fs::read(format!("{base}/cmdline"))
                .ok()
                .and_then(|r| parse_cmdline(&r)),
            session: Some(stat.session),
            user: status
                .as_deref()
                .and_then(parse_status_uid)
                .map(|uid| parse_passwd(&passwd, uid).map_or_else(|| uid.to_string(), |p| p.name)),
            // shortcut: assumes CLK_TCK=100, true on every mainstream distro
            cpu_ms: Some((stat.utime + stat.stime) * 1000 / 100),
            memory: status.as_deref().and_then(parse_status_rss),
            started: btime.map(|b| b + stat.starttime / 100),
        });
    }
    Ok(out)
}

#[cfg(target_os = "linux")]
fn sigkill(pid: u32) -> Result<()> {
    if !std::path::Path::new(&format!("/proc/{pid}")).exists() {
        return Err(Error::NotFound(format!("no process {pid}")));
    }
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

#[cfg(target_os = "linux")]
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

#[cfg(test)]
mod tests {
    use super::*;

    // pid (comm) state ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt utime stime ...
    const STAT: &str = "1340 (xfce4 (sess) ion) S 1 1340 1340 0 -1 4194560 100 0 0 0 250 50 0 0 20 0 3 0 4242 1000 500 0";

    #[test]
    fn stat_is_read_after_the_last_paren() {
        assert_eq!(
            parse_stat(STAT),
            Some(Stat {
                state: 'S',
                ppid: 1,
                session: 1340,
                utime: 250,
                stime: 50,
                starttime: 4242
            })
        );
        assert_eq!(parse_stat("1 (x) S 1"), None);
        assert_eq!(parse_stat("garbage"), None);
    }

    #[test]
    fn status_gives_real_uid_and_rss() {
        let t = "Name:\tbash\nUid:\t1000\t0\t0\t0\nVmRSS:\t    2048 kB\n";
        assert_eq!(parse_status_uid(t), Some(1000));
        assert_eq!(parse_status_rss(t), Some(2048 * 1024));
        assert_eq!(
            parse_status_rss("Name:\tkthreadd\nUid:\t0\t0\t0\t0\n"),
            None
        );
        assert_eq!(parse_status_uid("Name:\tx\n"), None);
    }

    #[test]
    fn passwd_finds_the_account() {
        let t = "root:x:0:0:root:/root:/bin/bash\nxubuntu:x:1000:1001:X:/home/xubuntu:/bin/bash\n";
        let p = parse_passwd(t, 1000).unwrap();
        assert_eq!(
            (p.name.as_str(), p.gid, p.home.as_str()),
            ("xubuntu", 1001, "/home/xubuntu")
        );
        assert!(parse_passwd(t, 5).is_none());
    }

    #[test]
    fn btime_and_cmdline() {
        assert_eq!(
            parse_btime("cpu 1 2\nbtime 1700000000\nprocs 3\n"),
            Some(1_700_000_000)
        );
        assert_eq!(parse_cmdline(b"sh\0-c\0id\0"), Some("sh -c id".into()));
        assert_eq!(parse_cmdline(b""), None);
    }
}

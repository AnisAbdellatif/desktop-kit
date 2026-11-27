//! Running processes (Windows): list with details, kill with or without children. Other
//! systems get `Unsupported`; the pure parts (`cpu_percent`, tree walking) work everywhere.

#[cfg(windows)]
mod query;
mod tree;
#[cfg(windows)]
mod windows;

use crate::Result;

/// One process. A field that can't be read (protected processes) is `None`, never an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: u32,
    /// Executable file name.
    pub name: String,
    pub cmdline: Option<String>,
    pub session: Option<u32>,
    /// `DOMAIN\user`.
    pub user: Option<String>,
    /// Kernel + user time in milliseconds.
    pub cpu_ms: Option<u64>,
    /// Working set in bytes.
    pub memory: Option<u64>,
    /// Start time, unix seconds.
    pub started: Option<u64>,
}

/// All running processes.
#[cfg(windows)]
pub fn list() -> Result<Vec<ProcessInfo>> {
    windows::list()
}

/// All running processes.
#[cfg(not(windows))]
pub fn list() -> Result<Vec<ProcessInfo>> {
    Err(crate::Error::Unsupported("listing processes needs Windows"))
}

/// Terminates `pid` (exit code 1); with `tree`, its descendants first. `NotFound` if it is gone.
#[cfg(windows)]
pub fn kill(pid: u32, tree: bool) -> Result<()> {
    windows::kill(pid, tree)
}

/// Terminates `pid` (exit code 1); with `tree`, its descendants first. `NotFound` if it is gone.
#[cfg(not(windows))]
pub fn kill(_pid: u32, _tree: bool) -> Result<()> {
    Err(crate::Error::Unsupported("killing processes needs Windows"))
}

/// CPU use between two `cpu_ms` readings `wall_ms` apart, as a percentage of all `cpus` (100 = every
/// cpu busy).
pub fn cpu_percent(a_ms: u64, b_ms: u64, wall_ms: u64, cpus: u32) -> f64 {
    if wall_ms == 0 || cpus == 0 {
        return 0.0;
    }
    b_ms.saturating_sub(a_ms) as f64 * 100.0 / (wall_ms as f64 * f64::from(cpus))
}

/// Unix seconds of a FILETIME (100 ns ticks since 1601); `None` for zero or pre-1970 values.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn unix_secs(filetime: u64) -> Option<u64> {
    const EPOCH_DIFF: u64 = 116_444_736_000_000_000;
    filetime
        .checked_sub(EPOCH_DIFF)
        .map(|t| t / 10_000_000)
        .filter(|&s| s > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_percent_is_a_share_of_all_cpus() {
        assert_eq!(cpu_percent(0, 500, 1000, 1), 50.0);
        assert_eq!(cpu_percent(100, 2100, 1000, 4), 50.0);
        assert_eq!(cpu_percent(0, 4000, 1000, 4), 100.0);
    }

    #[test]
    fn cpu_percent_guards_degenerate_input() {
        assert_eq!(cpu_percent(0, 10, 0, 4), 0.0);
        assert_eq!(cpu_percent(0, 10, 100, 0), 0.0);
        assert_eq!(cpu_percent(500, 400, 1000, 2), 0.0);
    }

    #[test]
    fn filetime_converts_to_unix_seconds() {
        assert_eq!(unix_secs(116_444_736_000_000_000 + 10_000_000), Some(1));
        assert_eq!(unix_secs(133_000_000_000_000_000), Some(1_655_526_400));
        assert_eq!(unix_secs(0), None);
        assert_eq!(unix_secs(116_444_736_000_000_000), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn other_systems_are_unsupported() {
        assert!(matches!(list(), Err(crate::Error::Unsupported(_))));
        assert!(matches!(kill(1, false), Err(crate::Error::Unsupported(_))));
    }
}

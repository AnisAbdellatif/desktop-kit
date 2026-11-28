//! Which processes belong under a root, children before parents.

use std::collections::HashSet;

/// `(pid, ppid, started)` of every process.
pub(crate) type Row = (u32, u32, Option<u64>);

/// `root` and its descendants, deepest first, `root` last. A child must not have started before
/// its parent (a recycled parent pid would otherwise adopt strangers); unknown times pass.
#[cfg_attr(
    not(any(windows, target_os = "linux", target_os = "macos")),
    allow(dead_code)
)]
pub(crate) fn descendants(rows: &[Row], root: u32) -> Vec<u32> {
    let mut seen = HashSet::from([root]);
    let mut out = Vec::new();
    let started = rows.iter().find(|r| r.0 == root).and_then(|r| r.2);
    walk(rows, root, started, &mut seen, &mut out);
    out.push(root);
    out
}

fn walk(
    rows: &[Row],
    parent: u32,
    parent_start: Option<u64>,
    seen: &mut HashSet<u32>,
    out: &mut Vec<u32>,
) {
    for &(pid, ppid, started) in rows {
        let younger = match (parent_start, started) {
            (Some(p), Some(c)) => c >= p,
            _ => true,
        };
        if ppid == parent && younger && seen.insert(pid) {
            walk(rows, pid, started, seen, out);
            out.push(pid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn children_come_before_parents() {
        let rows = [
            (1, 0, Some(10)),
            (2, 1, Some(11)),
            (3, 2, Some(12)),
            (4, 1, Some(11)),
            (9, 8, Some(5)),
        ];
        assert_eq!(descendants(&rows, 1), vec![3, 2, 4, 1]);
    }

    #[test]
    fn a_child_older_than_its_parent_is_a_recycled_pid() {
        let rows = [(2, 1, Some(5)), (1, 0, Some(10))];
        assert_eq!(descendants(&rows, 1), vec![1]);
    }

    #[test]
    fn unknown_start_times_and_cycles_are_tolerated() {
        let rows = [(1, 2, None), (2, 1, None)];
        assert_eq!(descendants(&rows, 1), vec![2, 1]);
    }

    #[test]
    fn a_missing_root_is_returned_alone() {
        assert_eq!(descendants(&[(2, 1, None)], 7), vec![7]);
    }
}

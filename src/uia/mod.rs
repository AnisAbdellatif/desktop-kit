//! UI Automation (control view): read an element tree, find an element, drive it through its
//! pattern. The COM parts are Windows only; `shape` is pure and host-tested. The caller has
//! already done `CoInitializeEx` on the thread.

mod shape;

pub use shape::{Candidate, Node, Props, Query};

#[cfg(windows)]
mod act;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
pub use act::{Act, ActError, act};
#[cfg(windows)]
pub use ui::{Ui, tree};

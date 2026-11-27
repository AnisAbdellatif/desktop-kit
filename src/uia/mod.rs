//! UI Automation (control view): read an element tree, find an element, drive it through its
//! pattern. Windows uses COM (the caller has already done `CoInitializeEx` on the thread);
//! Linux uses AT-SPI over D-Bus. `shape` is pure and host-tested.

mod shape;

pub use shape::{Act, ActError, Candidate, Node, Props, Query};

#[cfg(windows)]
mod act;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
pub use act::act;
#[cfg(windows)]
pub use ui::{Ui, tree};

#[cfg(target_os = "linux")]
mod atspi;
#[cfg(target_os = "linux")]
pub use atspi::{Ui, act, tree};

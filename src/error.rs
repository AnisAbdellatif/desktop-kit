use std::fmt;

/// What an OS call can fail with. Consumers map these to their own replies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The session is locked or on the secure desktop.
    Locked,
    /// A window, element or process is gone.
    NotFound(String),
    /// Not available on this OS or desktop.
    Unsupported(&'static str),
    /// The failing call and its error text.
    Os(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Locked => f.write_str("the session is locked"),
            Error::NotFound(s) | Error::Os(s) => f.write_str(s),
            Error::Unsupported(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(windows)]
impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Error {
        Error::Os(e.message())
    }
}

/// `Os("<what>: <error text>")`.
#[cfg(all(
    any(windows, unix),
    any(feature = "clipboard", feature = "process", feature = "window")
))]
pub(crate) fn os(what: &str, e: impl fmt::Display) -> Error {
    Error::Os(format!("{what}: {e}"))
}

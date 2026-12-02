//! The one error a command returns, and the lines it prints as.

use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::io::PathError;
use crate::store::StoreError;

/// Why a command failed.
#[derive(Debug)]
pub enum CliError {
    /// An I/O error on a path: `<path>: <error>`.
    Path(PathError),
    /// A call the change store refused or could not finish.
    Store(StoreError),
    /// A command that will not act on what it found.
    Refused(String),
    /// A file or folder that cannot be read: `<path>: cannot be read: <error>`.
    Io { path: PathBuf, source: io::Error },
    /// A one-line error.
    Message(String),
    /// Several error lines, then the lines that explain them.
    Lines {
        errors: Vec<String>,
        details: Vec<String>,
    },
}

impl CliError {
    /// The lines the error prints as on stderr, each without its newline: one `theway: <line>` per error line, then
    /// each detail line as it is.
    pub fn lines(&self) -> Vec<String> {
        match self {
            CliError::Lines { errors, details } => errors
                .iter()
                .map(|e| format!("theway: {e}"))
                .chain(details.iter().cloned())
                .collect(),
            other => vec![format!("theway: {other}")],
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::Path(e) => e.fmt(f),
            CliError::Store(e) => e.fmt(f),
            CliError::Refused(message) | CliError::Message(message) => f.write_str(message),
            CliError::Io { path, source } => {
                write!(f, "{}: cannot be read: {source}", path.display())
            }
            CliError::Lines { errors, details } => {
                let all: Vec<&str> = errors.iter().chain(details).map(String::as_str).collect();
                f.write_str(&all.join("\n"))
            }
        }
    }
}

impl std::error::Error for CliError {}

impl From<PathError> for CliError {
    fn from(e: PathError) -> Self {
        CliError::Path(e)
    }
}

impl From<StoreError> for CliError {
    fn from(e: StoreError) -> Self {
        CliError::Store(e)
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

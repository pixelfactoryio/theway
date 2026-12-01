//! The only writer to stdout and stderr in the library. Helpers return their results, errors and warnings; only the
//! command functions print them, through these functions. A closed stream is ignored, as a write that cannot reach
//! its reader has no one to tell.

use std::io::Write;

use crate::error::CliError;

/// Writes `text` to stdout as given.
pub fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

fn stderr(text: &str) {
    let mut err = std::io::stderr().lock();
    let _ = err.write_all(text.as_bytes());
    let _ = err.flush();
}

/// Writes the lines of a command's error to stderr.
pub fn error(e: &CliError) {
    stderr(
        &e.lines()
            .iter()
            .map(|l| format!("{l}\n"))
            .collect::<String>(),
    );
}

/// Writes `theway: warning: <message>` to stderr.
pub fn warning(message: &str) {
    stderr(&format!("theway: warning: {message}\n"));
}

/// Writes `line` to stderr without a prefix: a line that follows an `error` or `warning` message and belongs to it.
pub fn detail(line: &str) {
    stderr(&format!("{line}\n"));
}

/// Writes `theway: <message>` to stderr: an information line that is neither an error nor a warning.
pub fn info(message: &str) {
    stderr(&format!("theway: {message}\n"));
}

/// Writes a warning line, `theway: warning: <file>: <text>; ignored`.
pub fn warn_loud(file: &str, text: &str) {
    warning(&format!("{file}: {text}; ignored"));
}

/// Drops every warning.
pub fn warn_quiet(_file: &str, _text: &str) {}

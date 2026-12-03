//! The disk checks and removals install and uninstall share: write access, path identities, recursive removal.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::install::WINDOWS;
use crate::io::{PathError, remove_dir_all, remove_file, resolve_path, shown};

/// The parent of `path`, `path` itself for a root.
pub(super) fn dirname(path: &Path) -> PathBuf {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => path.to_path_buf(),
    }
}

/// `path` when it exists, else its closest existing ancestor: the folder a recursive mkdir under `path` writes into.
pub(super) fn nearest_existing(path: &Path) -> PathBuf {
    let mut dir = path.to_path_buf();
    while !dir.exists() && dirname(&dir) != dir {
        dir = dirname(&dir);
    }
    dir
}

/// `dir` and every folder below it, without following links, none when `dir` is not a folder: removing or moving
/// `dir` writes into each.
pub(super) fn folders_in(dir: &Path) -> Vec<PathBuf> {
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    let mut found = vec![dir.to_path_buf()];
    // An unreadable folder: the write check on it reports it.
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                found.extend(folders_in(&entry.path()));
            }
        }
    }
    found
}

/// Whether this process may write `path`, as `access(path, W_OK)` answers.
#[cfg(unix)]
pub(super) fn access_write(path: &Path) -> std::io::Result<()> {
    rustix::fs::access(path, rustix::fs::Access::WRITE_OK).map_err(std::io::Error::from)
}

/// Whether this process may write `path` on Windows: only a file whose read-only attribute is set cannot be written;
/// a folder always can.
#[cfg(not(unix))]
pub(super) fn access_write(path: &Path) -> std::io::Result<()> {
    let meta = fs::metadata(path)?;
    if meta.is_file() && meta.permissions().readonly() {
        return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    }
    Ok(())
}

/// Whether this process may run `path`, as `access(path, X_OK)` answers; always on Windows.
#[cfg(unix)]
pub(super) fn access_exec(path: &Path) -> std::io::Result<()> {
    rustix::fs::access(path, rustix::fs::Access::EXEC_OK).map_err(std::io::Error::from)
}

#[cfg(not(unix))]
pub(super) fn access_exec(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// The first of `paths` that cannot be written, with the reason, or `None` when every one can.
pub(super) fn write_check(paths: &[PathBuf]) -> Option<(PathBuf, String)> {
    let mut seen = HashSet::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        if let Err(e) = access_write(path) {
            return Some((path.clone(), e.to_string()));
        }
    }
    None
}

pub(super) fn cannot_write(path: &Path, reason: &str) -> String {
    format!(
        "cannot write {}: {reason}; nothing was changed",
        shown(path)
    )
}

/// Removes whatever is at `path`, a folder with its contents; nothing there is not an error.
pub(super) fn remove_all(path: &Path) -> Result<(), PathError> {
    let removed = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => Err(PathError::new(path, e)),
        Ok(m) if m.is_dir() => remove_dir_all(path),
        Ok(_) => remove_file(path),
    };
    match removed {
        Err(e) if e.error.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// True when something (a file, a folder, a link, even a broken one) is at `path`.
pub(super) fn occupied(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

#[cfg(test)]
thread_local! {
    /// How many times `identity` ran on this thread.
    pub(super) static IDENTITY_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a path is compared by: its physical path, else its path resolved against `cwd`; on Windows lowercased, since
/// paths there are case-insensitive.
pub(super) fn identity(path: &Path, cwd: Option<&Path>) -> PathBuf {
    #[cfg(test)]
    IDENTITY_CALLS.with(|calls| calls.set(calls.get() + 1));
    let found = dunce::canonicalize(path).unwrap_or_else(|_| resolve_path(path, cwd));
    if WINDOWS {
        PathBuf::from(shown(&found).to_lowercase())
    } else {
        found
    }
}

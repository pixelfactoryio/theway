//! The lock of the home: one exclusive file lock on `<home>/cache/.lock`, taken by every command that fetches or
//! writes `lock.yaml` before it reads `lock.yaml`, and released when the guard is dropped. The file is empty, made
//! with `<home>/cache` when missing and never deleted. A second process waits for the first, with one warning passed
//! to the sink its caller gives. On a file system with no locking, and on Linux on NFS, no lock is taken and the
//! command goes on.

use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use super::cache::cache_root;
use crate::error::CliError;
use crate::io::{create_dir_all, open_lock_file, shown};

/// `<home>/cache/.lock`, the file the lock of the home is taken on.
pub fn lock_file(home: &Path) -> PathBuf {
    cache_root(home).join(".lock")
}

/// The lock of the home, held until it is dropped. The functions that change the home take one, so none of them runs
/// without it.
#[derive(Debug)]
pub struct HomeLock {
    /// The open lock file: closing it releases the lock.
    _file: File,
    /// Whether a lock is held: false when it was skipped on a file system with no locking or on NFS.
    locked: bool,
}

impl HomeLock {
    /// Takes the lock of `home`, creating `<home>/cache` and its lock file when missing. When another process holds
    /// it, passes `waiting for the file lock on <path>` once to `warn`, then waits. The error `cannot lock <path>:
    /// <error>` when the file cannot be opened or locked.
    pub fn acquire(home: &Path, warn: &mut dyn FnMut(&str)) -> Result<HomeLock, CliError> {
        let path = lock_file(home);
        let cannot = |e: io::Error| CliError::Message(format!("cannot lock {}: {e}", shown(&path)));
        create_dir_all(&cache_root(home)).map_err(|e| cannot(e.error))?;
        let file = open_lock_file(&path).map_err(|e| cannot(e.error))?;
        // flock is known to block forever on NFS, even when asked not to: no locking call is made there.
        if on_nfs(&path) {
            return Ok(HomeLock {
                _file: file,
                locked: false,
            });
        }
        let locked = match file.try_lock() {
            Ok(()) => true,
            Err(TryLockError::WouldBlock) => {
                warn(&format!("waiting for the file lock on {}", shown(&path)));
                match file.lock() {
                    Ok(()) => true,
                    Err(e) if no_locking(&e) => false,
                    Err(e) => return Err(cannot(e)),
                }
            }
            Err(TryLockError::Error(e)) if no_locking(&e) => false,
            Err(TryLockError::Error(e)) => return Err(cannot(e)),
        };
        Ok(HomeLock {
            _file: file,
            locked,
        })
    }

    /// Whether a lock is held: false when the file system has no locking or, on Linux, is NFS. Without it, another
    /// process may be fetching or removing in the cache.
    pub fn is_locked(&self) -> bool {
        self.locked
    }
}

/// Whether a locking call failed because the file system has no locking: `Unsupported` everywhere, `ENOTSUP`,
/// `EOPNOTSUPP` or `ENOSYS` on Unix, `ERROR_INVALID_FUNCTION` on Windows.
fn no_locking(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::Unsupported || os_no_locking(e)
}

#[cfg(unix)]
fn os_no_locking(e: &io::Error) -> bool {
    use rustix::io::Errno;
    Errno::from_io_error(e)
        .is_some_and(|n| n == Errno::NOTSUP || n == Errno::OPNOTSUPP || n == Errno::NOSYS)
}

#[cfg(windows)]
fn os_no_locking(e: &io::Error) -> bool {
    // ERROR_INVALID_FUNCTION.
    e.raw_os_error() == Some(1)
}

#[cfg(not(any(unix, windows)))]
fn os_no_locking(_e: &io::Error) -> bool {
    false
}

/// Whether `path` is on NFS: its `statfs` succeeds with the NFS magic number. A failed `statfs` means not NFS.
#[cfg(target_os = "linux")]
fn on_nfs(path: &Path) -> bool {
    rustix::fs::statfs(path).is_ok_and(|s| s.f_type == rustix::fs::NFS_SUPER_MAGIC)
}

/// No check outside Linux.
#[cfg(not(target_os = "linux"))]
fn on_nfs(_path: &Path) -> bool {
    false
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

//! Locking one ref with no option, as `theway lock <owner>/<repo>@<ref>` does and as the check of `theway workflow`
//! does for a ref on its first use: a ref the lock does not hold is locked to the commit it names, and a locked
//! commit the cache lost is fetched again. An entry is never moved to another commit.

use std::path::{Path, PathBuf};

use super::cache::is_cached;
use super::fetch::Scratch;
use super::file::{Lock, Pin, write_lock};
use super::guard::HomeLock;
use super::refs::RepoRef;
use crate::error::CliError;
use crate::io::shown;

/// What locking a ref with no option did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plain {
    /// The ref was not locked: it is now, to this commit, and the commit is in the cache.
    Locked(String),
    /// The ref was locked to this commit and the cache had lost it: the commit is in the cache again.
    Restored(String),
    /// The ref was locked to this commit and the cache held it.
    Already(String),
    /// The entry holds this folder: nothing was done.
    Folder(PathBuf),
}

impl Plain {
    /// The line of `key`, without its newline: `{key}: locked to {sha}`, `{key}: restored {sha}`,
    /// `{key}: already locked to {sha}` or `{key}: uses {dir}`.
    pub fn line(&self, key: &str) -> String {
        match self {
            Plain::Locked(sha) => format!("{key}: locked to {sha}"),
            Plain::Restored(sha) => format!("{key}: restored {sha}"),
            Plain::Already(sha) => format!("{key}: already locked to {sha}"),
            Plain::Folder(dir) => format!("{key}: uses {}", shown(dir)),
        }
    }
}

/// The commit a ref names: the ref itself when it is a SHA, else what it resolves to.
pub fn commit_of(scratch: &Scratch, repo: &RepoRef) -> Result<String, CliError> {
    match repo.sha() {
        Some(sha) => Ok(sha.to_string()),
        None => scratch.resolve(repo),
    }
}

/// Writes the commit into the cache unless its folder exists.
pub fn ensure_cached(
    scratch: &Scratch,
    home: &Path,
    repo: &RepoRef,
    sha: &str,
) -> Result<(), CliError> {
    if is_cached(home, repo, sha) {
        return Ok(());
    }
    scratch.write_commit(home, repo, sha)
}

/// The commit the ref names, written into the cache unless its folder exists; the `git` folder is removed before it
/// returns.
pub fn fetch(home: &Path, held: &HomeLock, repo: &RepoRef) -> Result<String, CliError> {
    let scratch = Scratch::new(home, held)?;
    let sha = commit_of(&scratch, repo)?;
    ensure_cached(&scratch, home, repo, &sha)?;
    Ok(sha)
}

/// Locks `repo` with no option, `lock` read under `held`; the lock file is written when the entry is new. `git` runs
/// only for a ref that is not locked and for a locked commit the cache lost.
pub fn lock_plain(
    home: &Path,
    held: &HomeLock,
    lock: &mut Lock,
    repo: &RepoRef,
) -> Result<Plain, CliError> {
    match lock.get(&repo.key()).map(|e| e.pin.clone()) {
        None => {
            let sha = fetch(home, held, repo)?;
            lock.insert(repo.clone(), Pin::Sha(sha.clone()));
            write_lock(home, held, lock)?;
            Ok(Plain::Locked(sha))
        }
        Some(Pin::Path(dir)) => Ok(Plain::Folder(dir)),
        Some(Pin::Sha(sha)) if is_cached(home, repo, &sha) => Ok(Plain::Already(sha)),
        Some(Pin::Sha(sha)) => {
            Scratch::new(home, held)?.write_commit(home, repo, &sha)?;
            Ok(Plain::Restored(sha))
        }
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

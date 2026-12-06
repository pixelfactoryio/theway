//! The cache of locked commits: `<home>/cache/<owner>/<repo>/<sha>/` holds the files of a commit and no `.git`,
//! `<owner>` and `<repo>` in ASCII lower case whatever case the ref was written in, as GitHub names are. A commit is in
//! the cache when its folder exists; a folder is whole or gone: it is written under a `.tmp-` name and moved into
//! place with one rename, and moved out with one rename before it is deleted. A folder once written is never changed.
//! Two cached commits compare file by file.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::file::Lock;
use super::guard::HomeLock;
use super::refs::RepoRef;
use crate::error::CliError;
use crate::io::{PathError, is_dir, remove_dir_all, remove_if_empty, rename};

/// `<home>/cache`.
pub fn cache_root(home: &Path) -> PathBuf {
    home.join("cache")
}

/// `n` random bytes as lowercase hex.
fn random_hex(n: usize) -> Result<String, CliError> {
    let mut bytes = vec![0u8; n];
    getrandom::fill(&mut bytes)
        .map_err(|e| CliError::Message(format!("cannot make a temporary folder name: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A new path `<home>/cache/.tmp-<pid>-<random>`, for a folder being written or removed; nothing is made.
pub fn temp_dir(home: &Path) -> Result<PathBuf, CliError> {
    let name = format!(".tmp-{}-{}", std::process::id(), random_hex(8)?);
    Ok(cache_root(home).join(name))
}

/// `<home>/cache/<owner>/<repo>`, both in ASCII lower case.
fn repo_dir(home: &Path, repo: &RepoRef) -> PathBuf {
    cache_root(home)
        .join(repo.owner().to_ascii_lowercase())
        .join(repo.repo().to_ascii_lowercase())
}

/// `<home>/cache/<owner>/<repo>/<sha>`, the folder of a commit.
pub fn commit_dir(home: &Path, repo: &RepoRef, sha: &str) -> PathBuf {
    repo_dir(home, repo).join(sha)
}

/// Whether the commit `sha` of `repo` is in the cache.
pub fn is_cached(home: &Path, repo: &RepoRef, sha: &str) -> bool {
    is_dir(&commit_dir(home, repo, sha))
}

/// Removes the folder of the commit `sha` of `repo`, then `<home>/cache/<owner>/<repo>` and `<home>/cache/<owner>`
/// when they are left empty. The folder is first moved to a `.tmp-` name under `<home>/cache` with one rename, then
/// deleted: a removal that stops part-way leaves the commit whole, or out of the cache.
fn remove_commit(home: &Path, _held: &HomeLock, repo: &RepoRef, sha: &str) -> Result<(), CliError> {
    let dir = commit_dir(home, repo, sha);
    if is_dir(&dir) {
        let gone = temp_dir(home)?;
        rename(&dir, &gone)?;
        remove_dir_all(&gone)?;
    }
    let parent = repo_dir(home, repo);
    if remove_if_empty(&parent)
        && let Some(owner) = parent.parent()
    {
        remove_if_empty(owner);
    }
    Ok(())
}

/// Removes the folder of the commit `sha` of `repo`, as `remove_commit` does, unless an entry of `lock` still names
/// it (owner and repository compared ignoring ASCII case). Called once `lock` is written.
pub fn drop_unnamed(
    home: &Path,
    held: &HomeLock,
    lock: &Lock,
    repo: &RepoRef,
    sha: &str,
) -> Result<(), CliError> {
    if lock.names_commit(repo, sha) {
        return Ok(());
    }
    remove_commit(home, held, repo, sha)
}

/// How a file differs between two commits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileChange {
    Added,
    Changed,
    Removed,
}

impl FileChange {
    pub fn word(self) -> &'static str {
        match self {
            FileChange::Added => "added",
            FileChange::Changed => "changed",
            FileChange::Removed => "removed",
        }
    }
}

/// Removes every `.tmp-` folder under `<home>/cache`, the ones an interrupted fetch or removal left. Only under a lock
/// held: no other process can be fetching or removing then. A folder that cannot be removed is left.
pub fn sweep(home: &Path, held: &HomeLock) {
    if !held.is_locked() {
        return;
    }
    let root = cache_root(home);
    for name in crate::io::read_names(&root).unwrap_or_default() {
        let path = root.join(&name);
        if name.starts_with(".tmp-") && is_dir(&path) {
            let _ = remove_dir_all(&path);
        }
    }
}

/// The files under `dir`, by their path relative to the folder `prefix` names with `/` between segments; a symlink is taken as a file.
fn walk(dir: &Path, prefix: &str, out: &mut BTreeMap<String, PathBuf>) -> Result<(), PathError> {
    let entries = fs::read_dir(dir).map_err(|e| PathError::new(dir, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| PathError::new(dir, e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let kind = entry.file_type().map_err(|e| PathError::new(&path, e))?;
        if kind.is_dir() {
            walk(&path, &rel, out)?;
        } else {
            out.insert(rel, path);
        }
    }
    Ok(())
}

fn files(dir: &Path) -> Result<BTreeMap<String, PathBuf>, PathError> {
    let mut out = BTreeMap::new();
    walk(dir, "", &mut out)?;
    Ok(out)
}

fn same_content(a: &Path, b: &Path) -> Result<bool, PathError> {
    let a = fs::read(a).map_err(|e| PathError::new(a, e))?;
    let b = fs::read(b).map_err(|e| PathError::new(b, e))?;
    Ok(a == b)
}

/// The files that differ from the folder `old` to the folder `new`, by content: the added, then the changed, then
/// the removed ones, each group sorted by path.
pub fn compare(old: &Path, new: &Path) -> Result<Vec<(FileChange, String)>, PathError> {
    let before = files(old)?;
    let after = files(new)?;
    let mut out = Vec::new();
    for (rel, path) in &after {
        match before.get(rel) {
            None => out.push((FileChange::Added, rel.clone())),
            Some(was) if !same_content(was, path)? => out.push((FileChange::Changed, rel.clone())),
            Some(_) => {}
        }
    }
    for rel in before.keys().filter(|r| !after.contains_key(*r)) {
        out.push((FileChange::Removed, rel.clone()));
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

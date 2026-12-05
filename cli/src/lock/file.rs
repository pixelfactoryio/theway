//! `<home>/lock.yaml`: each `<owner>/<repo>@<ref>` locked to one commit SHA. Read and checked whole, every error line
//! collected; written whole, entries sorted by key.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::refs::{RepoRef, is_sha};
use crate::error::CliError;
use crate::io::{PathError, read_text, write_atomic};
use crate::yaml::text::{Value, key_text, parse_yaml, stringify};

/// The lock file's name in the home.
pub const LOCK_FILE: &str = "lock.yaml";

/// The `version` of the lock file.
pub const LOCK_VERSION: &str = "theway.lock/v1beta1";

/// One entry: a repository at a ref and the commit it is locked to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub repo: RepoRef,
    pub sha: String,
}

/// The entries of the lock, by key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lock {
    entries: BTreeMap<String, Entry>,
}

impl Lock {
    /// The entry of the key `<owner>/<repo>@<ref>`, compared as written.
    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.entries.get(key)
    }

    /// The entries, sorted by key.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Adds or replaces the entry of `repo`.
    pub fn insert(&mut self, repo: RepoRef, sha: String) {
        self.entries.insert(repo.key(), Entry { repo, sha });
    }

    /// Removes the entry of the key, and returns it.
    pub fn remove(&mut self, key: &str) -> Option<Entry> {
        self.entries.remove(key)
    }

    /// The still-used check: whether an entry names the commit `sha` of `repo`'s repository, owner and repository
    /// compared ignoring ASCII case.
    pub fn names_commit(&self, repo: &RepoRef, sha: &str) -> bool {
        self.entries
            .values()
            .any(|e| e.sha == sha && e.repo.same_repo_any_case(repo))
    }
}

/// `<home>/lock.yaml`.
pub fn lock_path(home: &Path) -> PathBuf {
    home.join(LOCK_FILE)
}

/// The error lines of one entry `repositories.<k>`, none when it is a map of one valid `sha`.
fn entry_lines(k: &str, v: &Value) -> Vec<String> {
    let Some(fields) = v.entries().filter(|_| v.has("sha")) else {
        return vec![format!("repositories.{k}: needs sha")];
    };
    let mut lines: Vec<String> = fields
        .iter()
        .map(|(x, _)| key_text(x))
        .filter(|x| x != "sha")
        .map(|x| format!("repositories.{k}: unknown key {x}"))
        .collect();
    if !v.get("sha").and_then(Value::as_str).is_some_and(is_sha) {
        lines.push(format!(
            "repositories.{k}.sha: must be a full commit SHA (40 lowercase hexadecimal digits)"
        ));
    }
    lines
}

/// The lock of a lock file's text, or its error lines, each prefixed `lock.yaml: `.
pub fn check_lock(text: &str) -> Result<Lock, Vec<String>> {
    let root = parse_yaml(text).map_err(|e| vec![format!("{LOCK_FILE}: {}", e.reason)])?;
    let mut lines = Vec::new();
    if root.get("version").and_then(Value::as_str) != Some(LOCK_VERSION) {
        lines.push(format!("version: must be {LOCK_VERSION}"));
    }
    for (k, _) in root.entries().unwrap_or_default() {
        let k = key_text(k);
        if k != "version" && k != "repositories" {
            lines.push(format!("{k}: unknown key"));
        }
    }
    let mut lock = Lock::default();
    match root.get("repositories").and_then(Value::entries) {
        None => lines
            .push("repositories: must be a map of <owner>/<repo>@<ref> to its commit".to_string()),
        Some(repositories) => {
            for (k, v) in repositories {
                let k = key_text(k);
                let repo = RepoRef::parse(&k);
                if repo.is_none() {
                    lines.push(format!("repositories.{k}: must be <owner>/<repo>@<ref>"));
                }
                let entry = entry_lines(&k, v);
                match (repo, v.get("sha").and_then(Value::as_str)) {
                    (Some(repo), Some(sha)) if entry.is_empty() => {
                        lock.insert(repo, sha.to_string())
                    }
                    _ => lines.extend(entry),
                }
            }
        }
    }
    if lines.is_empty() {
        Ok(lock)
    } else {
        Err(lines
            .into_iter()
            .map(|l| format!("{LOCK_FILE}: {l}"))
            .collect())
    }
}

/// The lock of `<home>/lock.yaml`, empty when the file does not exist; the error with every line of the file
/// otherwise.
pub fn read_lock(home: &Path) -> Result<Lock, CliError> {
    let text = match read_text(&lock_path(home)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Lock::default()),
        Err(e) => {
            return Err(CliError::Message(format!(
                "{LOCK_FILE}: cannot be read: {e}"
            )));
        }
    };
    check_lock(&text).map_err(|errors| CliError::Lines {
        errors,
        details: Vec::new(),
    })
}

/// The text of the lock file: `version`, then `repositories` sorted by key, each with its `sha`.
pub fn lock_text(lock: &Lock) -> String {
    let s = |t: &str| Value::Str(t.to_string());
    let repositories = lock
        .entries
        .iter()
        .map(|(k, e)| (s(k), Value::Map(vec![(s("sha"), s(&e.sha))])))
        .collect();
    stringify(&Value::Map(vec![
        (s("version"), s(LOCK_VERSION)),
        (s("repositories"), Value::Map(repositories)),
    ]))
}

/// Writes `<home>/lock.yaml` whole, through a temp file.
pub fn write_lock(home: &Path, lock: &Lock) -> Result<(), PathError> {
    write_atomic(&lock_path(home), lock_text(lock).as_bytes(), None)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

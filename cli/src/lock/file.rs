//! `<home>/lock.yaml`: each `<owner>/<repo>@<ref>` locked to one commit SHA, or to a local folder read in place. Read
//! and checked whole, every error line collected; written whole, entries sorted by key.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::guard::HomeLock;
use super::refs::{RepoRef, is_sha};
use crate::error::CliError;
use crate::io::{PathError, read_text, shown, write_atomic};
use crate::yaml::text::{Value, key_text, parse_yaml, stringify};

/// The lock file's name in the home.
pub const LOCK_FILE: &str = "lock.yaml";

/// The `version` of the lock file.
pub const LOCK_VERSION: &str = "theway.lock/v1beta1";

/// What an entry holds: a commit, its files in the cache, or a folder, read in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pin {
    /// `sha`: the full commit SHA.
    Sha(String),
    /// `path`: an absolute path.
    Path(PathBuf),
}

/// One entry: a repository at a ref and the commit or the folder it is locked to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub repo: RepoRef,
    pub pin: Pin,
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
    pub fn insert(&mut self, repo: RepoRef, pin: Pin) {
        self.entries.insert(repo.key(), Entry { repo, pin });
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
            .any(|e| matches!(&e.pin, Pin::Sha(s) if s == sha) && e.repo.same_repo_any_case(repo))
    }
}

/// `<home>/lock.yaml`.
pub fn lock_path(home: &Path) -> PathBuf {
    home.join(LOCK_FILE)
}

/// The error lines of one entry `repositories.<k>`, none when it is a map of one valid `sha` or one valid `path`.
fn entry_lines(k: &str, v: &Value) -> Vec<String> {
    let (has_sha, has_path) = (v.has("sha"), v.has("path"));
    let Some(fields) = v.entries().filter(|_| has_sha || has_path) else {
        return vec![format!("repositories.{k}: needs sha or path")];
    };
    let mut lines: Vec<String> = fields
        .iter()
        .map(|(x, _)| key_text(x))
        .filter(|x| x != "sha" && x != "path")
        .map(|x| format!("repositories.{k}: unknown key {x}"))
        .collect();
    if has_sha && has_path {
        lines.push(format!(
            "repositories.{k}: sha and path are refused together"
        ));
    }
    if has_sha && !v.get("sha").and_then(Value::as_str).is_some_and(is_sha) {
        lines.push(format!(
            "repositories.{k}.sha: must be a full commit SHA (40 lowercase hexadecimal digits)"
        ));
    }
    if has_path
        && !v
            .get("path")
            .and_then(Value::as_str)
            .is_some_and(|p| Path::new(p).is_absolute())
    {
        lines.push(format!("repositories.{k}.path: must be an absolute path"));
    }
    lines
}

/// The pin of a valid entry: its `sha` or its `path`.
fn pin_of(v: &Value) -> Option<Pin> {
    match (
        v.get("sha").and_then(Value::as_str),
        v.get("path").and_then(Value::as_str),
    ) {
        (Some(sha), None) => Some(Pin::Sha(sha.to_string())),
        (None, Some(path)) => Some(Pin::Path(PathBuf::from(path))),
        _ => None,
    }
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
                match (repo, pin_of(v)) {
                    (Some(repo), Some(pin)) if entry.is_empty() => {
                        // A ref that is a commit SHA names its commit: an entry locked to another is refused.
                        let named = repo.sha().map(str::to_string);
                        match (named, &pin) {
                            (Some(named), Pin::Sha(sha)) if named != *sha => lines.push(format!(
                                "repositories.{k}.sha: must be {named}, the commit its ref names"
                            )),
                            _ => lock.insert(repo, pin),
                        }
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

/// The text of the lock file: `version`, then `repositories` sorted by key, each with its `sha` or its `path`.
pub fn lock_text(lock: &Lock) -> String {
    let s = |t: &str| Value::Str(t.to_string());
    let repositories = lock
        .entries
        .iter()
        .map(|(k, e)| {
            let field = match &e.pin {
                Pin::Sha(sha) => (s("sha"), s(sha)),
                Pin::Path(path) => (s("path"), s(&shown(path))),
            };
            (s(k), Value::Map(vec![field]))
        })
        .collect();
    stringify(&Value::Map(vec![
        (s("version"), s(LOCK_VERSION)),
        (s("repositories"), Value::Map(repositories)),
    ]))
}

/// Writes `<home>/lock.yaml` whole, through a temp file, under the lock of the home.
pub fn write_lock(home: &Path, _held: &HomeLock, lock: &Lock) -> Result<(), PathError> {
    write_atomic(&lock_path(home), lock_text(lock).as_bytes(), None)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

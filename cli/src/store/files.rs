//! The `ChangeStore` backed by the folders of a home: `<home>/projects/<key>/changes/<id>` for an active change and
//! `<home>/projects/<key>/changes/archive/<ref>` for an archived one, `<ref>` being `<date>-<id>` for a dated archive.

use regex::Regex;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::change_names::CHANGE_FILE;
use crate::ids::project_reason;
use crate::io::{PathError, is_dir, is_file, names_or_none, shown, write_atomic};
use crate::project::project_dir;
use crate::store::{
    ArchiveEntry, ChangeRef, ChangeStore, FileRead, StoreCode, StoreError, WriteResult,
};

/// The SHA-256 of `data`, as hex: a file's version.
pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// An archive folder with a date: a date, `-`, then the change's ID.
static DATED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}-.+").expect("DATED"));

/// The Markdown files that come first, in this order.
const FIRST: [&str; 3] = ["spec.md", "design.md", "notes.md"];

/// The non-hidden entries of `dir`, none when it does not exist; the error naming it when it cannot be read.
fn visible_names(dir: &Path) -> Result<Vec<String>, PathError> {
    Ok(names_or_none(dir)
        .map_err(|e| PathError::new(dir, e))?
        .into_iter()
        .filter(|n| !n.starts_with('.'))
        .collect())
}

/// The non-hidden folders directly in `dir`, symlinks followed, sorted.
fn subdirs(dir: &Path) -> Result<Vec<String>, PathError> {
    let mut names: Vec<String> = visible_names(dir)?
        .into_iter()
        .filter(|n| is_dir(&dir.join(n)))
        .collect();
    names.sort();
    Ok(names)
}

/// The active change IDs of the project folder `dir`, sorted (archive excluded).
fn active_ids(dir: &Path) -> Result<Vec<String>, PathError> {
    Ok(subdirs(&dir.join("changes"))?
        .into_iter()
        .filter(|n| n != "archive")
        .collect())
}

/// The archive folder names of the project folder `dir`, sorted.
fn archive_dirs(dir: &Path) -> Result<Vec<String>, PathError> {
    subdirs(&dir.join("changes").join("archive"))
}

/// The names of the Markdown files directly in `dir`: `spec.md`, `design.md`, `notes.md` when present, then the
/// others by name, case ignored first.
fn markdown_names(dir: &Path) -> Vec<String> {
    let names: Vec<String> = visible_names(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.ends_with(".md") && is_file(&dir.join(n)))
        .collect();
    let mut out: Vec<String> = FIRST
        .iter()
        .filter(|f| names.iter().any(|n| n == *f))
        .map(|f| f.to_string())
        .collect();
    let mut rest: Vec<String> = names
        .into_iter()
        .filter(|n| !FIRST.contains(&n.as_str()))
        .collect();
    rest.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    out.extend(rest);
    out
}

/// `name` when it can be one path segment; else the `Invalid` refusal.
fn segment(name: &str) -> Result<&str, StoreError> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\\') {
        return Err(StoreError::Refused(
            StoreCode::Invalid,
            format!("invalid change reference '{name}'"),
        ));
    }
    Ok(name)
}

fn entry_of(reference: String) -> ArchiveEntry {
    if DATED.is_match(&reference) {
        let id = reference[11..].to_string();
        let date = reference[..10].to_string();
        ArchiveEntry {
            reference,
            id: Some(id),
            date: Some(date),
        }
    } else {
        ArchiveEntry {
            reference,
            id: None,
            date: None,
        }
    }
}

/// The `ChangeStore` of a home.
pub struct FileStore {
    home: PathBuf,
}

/// The `ChangeStore` of the home `home`.
pub fn file_store(home: &Path) -> FileStore {
    FileStore {
        home: home.to_path_buf(),
    }
}

impl FileStore {
    fn project(&self, key: &str) -> PathBuf {
        project_dir(&self.home, key)
    }

    fn changes_dir(&self, key: &str) -> PathBuf {
        self.project(key).join("changes")
    }

    /// The folder of a change the store lists, `None` for any other.
    fn listed(&self, key: &str, change: &ChangeRef) -> Option<PathBuf> {
        let listed = match change {
            ChangeRef::Active(_) => active_ids(&self.project(key)),
            ChangeRef::Archived(_) => archive_dirs(&self.project(key)),
        };
        let known = match change {
            ChangeRef::Active(name) | ChangeRef::Archived(name) => {
                listed.is_ok_and(|names| names.contains(name))
            }
        };
        if known {
            self.dir_of(key, change).ok()
        } else {
            None
        }
    }
}

impl ChangeStore for FileStore {
    fn project_keys(&self) -> Vec<String> {
        let dir = self.home.join("projects");
        let mut keys: Vec<String> = visible_names(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| project_reason(n).is_ok() && is_dir(&dir.join(n)))
            .collect();
        keys.sort();
        keys
    }

    fn active_ids(&self, key: &str) -> Result<Vec<String>, StoreError> {
        Ok(active_ids(&self.project(key))?)
    }

    fn archived(&self, key: &str) -> Result<Vec<ArchiveEntry>, StoreError> {
        Ok(archive_dirs(&self.project(key))?
            .into_iter()
            .map(entry_of)
            .collect())
    }

    fn exists(&self, key: &str, change: &ChangeRef) -> bool {
        self.listed(key, change).is_some()
    }

    fn file_names(&self, key: &str, change: &ChangeRef) -> Vec<String> {
        let Some(dir) = self.listed(key, change) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if is_file(&dir.join(CHANGE_FILE)) {
            out.push(CHANGE_FILE.to_string());
        }
        out.extend(markdown_names(&dir));
        out
    }

    fn file_count(&self, key: &str, change: &ChangeRef) -> usize {
        let Some(dir) = self.listed(key, change) else {
            return 0;
        };
        visible_names(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| is_file(&dir.join(n)))
            .count()
    }

    fn read_file(&self, key: &str, change: &ChangeRef, name: &str) -> Option<FileRead> {
        if !self.file_names(key, change).iter().any(|n| n == name) {
            return None;
        }
        let bytes = fs::read(self.dir_of(key, change).ok()?.join(name)).ok()?;
        let version = sha256(&bytes);
        Some(FileRead { bytes, version })
    }

    fn write_file(
        &self,
        key: &str,
        id: &str,
        name: &str,
        bytes: &[u8],
        base: &str,
    ) -> Result<WriteResult, StoreError> {
        let change = ChangeRef::Active(id.to_string());
        if !self.file_names(key, &change).iter().any(|n| n == name) {
            return Err(StoreError::Refused(
                StoreCode::Missing,
                format!("{name} of {id} not found"),
            ));
        }
        let path = self.dir_of(key, &change)?.join(name);
        let Ok(current) = fs::read(&path) else {
            return Ok(WriteResult::Conflict(None));
        };
        let version = sha256(&current);
        if version != base {
            return Ok(WriteResult::Conflict(Some(version)));
        }
        if current == bytes {
            return Ok(WriteResult::Unchanged(version));
        }
        // A read-only file is never replaced through its writable folder.
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .map_err(|e| PathError::new(&path, e))?;
        write_atomic(&path, bytes, mode_of(&path))?;
        Ok(WriteResult::Written(sha256(bytes)))
    }

    fn archive_ref(&self, id: &str, date: &str) -> String {
        format!("{date}-{id}")
    }

    fn archive(&self, key: &str, id: &str, date: &str) -> Result<String, StoreError> {
        let Some(src) = self.listed(key, &ChangeRef::Active(id.to_string())) else {
            let path = self
                .dir_of(key, &ChangeRef::Active(id.to_string()))
                .map(|p| shown(&p));
            return Err(StoreError::Refused(
                StoreCode::Missing,
                format!("{} not found", path.unwrap_or_else(|_| id.to_string())),
            ));
        };
        let reference = self.archive_ref(id, date);
        let dst = self.dir_of(key, &ChangeRef::Archived(reference.clone()))?;
        if fs::symlink_metadata(&dst).is_ok() {
            return Err(StoreError::Refused(
                StoreCode::Exists,
                format!("{} already exists", shown(&dst)),
            ));
        }
        let archive = self.changes_dir(key).join("archive");
        fs::create_dir_all(&archive).map_err(|e| PathError::new(&archive, e))?;
        fs::rename(&src, &dst).map_err(|e| PathError::new(&src, e))?;
        Ok(reference)
    }

    fn updated(&self, key: &str, change: &ChangeRef) -> Result<String, StoreError> {
        let Some(dir) = self.listed(key, change) else {
            return Err(StoreError::Refused(
                StoreCode::Missing,
                "change not found".to_string(),
            ));
        };
        let file = dir.join(CHANGE_FILE);
        let target = if is_file(&file) { file } else { dir };
        let time = fs::metadata(&target)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| jiff::Timestamp::try_from(t).ok())
            .and_then(|t| jiff::Timestamp::from_second(t.as_second()).ok())
            .unwrap_or(jiff::Timestamp::UNIX_EPOCH);
        Ok(time.to_string())
    }

    fn dir_of(&self, key: &str, change: &ChangeRef) -> Result<PathBuf, StoreError> {
        Ok(match change {
            ChangeRef::Active(id) => self.changes_dir(key).join(segment(id)?),
            ChangeRef::Archived(r) => self.changes_dir(key).join("archive").join(segment(r)?),
        })
    }
}

/// The permission bits of a file, which a replace keeps (Unix only).
fn mode_of(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .ok()
            .map(|m| m.permissions().mode() & 0o777)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

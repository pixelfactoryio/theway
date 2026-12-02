//! The port in front of theway's change data: the projects of a home, their active and archived changes and those
//! changes' files. Callers address a project by key, a change by `ChangeRef` and a file by name, never by path;
//! `dir_of` is the one exit from a key to a folder.

pub mod files;

use std::fmt;
use std::path::PathBuf;

use crate::io::PathError;

/// An active change by ID, or an archived one by its opaque reference (never parsed by a caller).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeRef {
    Active(String),
    Archived(String),
}

/// One archived change. It is dated when its reference names a date and the change's ID; otherwise `id` and `date`
/// are both `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub reference: String,
    pub id: Option<String>,
    pub date: Option<String>,
}

/// A file's bytes and its version: the SHA-256 of the bytes, as hex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRead {
    pub bytes: Vec<u8>,
    pub version: String,
}

/// What a compare-and-swap write did: `Conflict` carries the current version, `None` when the file cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteResult {
    Written(String),
    Unchanged(String),
    Conflict(Option<String>),
}

/// Why the store refused a call: an unknown change or file, something at the destination, an invalid ID or
/// reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreCode {
    Missing,
    Exists,
    Invalid,
}

/// A call the store refused, or the I/O error that stopped it.
#[derive(Debug)]
pub enum StoreError {
    Refused(StoreCode, String),
    Io(PathError),
}

impl StoreError {
    /// The refusal's code, `None` for an I/O error.
    pub fn code(&self) -> Option<StoreCode> {
        match self {
            StoreError::Refused(code, _) => Some(*code),
            StoreError::Io(_) => None,
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Refused(_, message) => f.write_str(message),
            StoreError::Io(e) => e.fmt(f),
        }
    }
}

impl From<PathError> for StoreError {
    fn from(e: PathError) -> Self {
        StoreError::Io(e)
    }
}

/// Synchronous access to the change data of a home. An `id`, `ref` or file `name` is accepted only when the store
/// lists it itself (`active_ids`, `archived`, `file_names`); any other is treated as absent.
pub trait ChangeStore {
    /// The project keys, sorted.
    fn project_keys(&self) -> Vec<String>;
    /// The active change IDs of the project, sorted; none when it has no `changes` folder, the error when that folder
    /// cannot be read.
    fn active_ids(&self, key: &str) -> Result<Vec<String>, StoreError>;
    /// Every archived change of the project, dated or not, sorted by reference; none when it has no archive folder,
    /// the error when that folder cannot be read.
    fn archived(&self, key: &str) -> Result<Vec<ArchiveEntry>, StoreError>;
    fn exists(&self, key: &str, change: &ChangeRef) -> bool;
    /// `change.yaml` when present, then the Markdown files: `spec.md`, `design.md`, `notes.md` first, the others by
    /// name.
    fn file_names(&self, key: &str, change: &ChangeRef) -> Vec<String>;
    /// The number of regular, non-hidden files directly in the change; `0` when it cannot be read.
    fn file_count(&self, key: &str, change: &ChangeRef) -> usize;
    /// A listed file's bytes and version, `None` when it is absent or cannot be read.
    fn read_file(&self, key: &str, change: &ChangeRef, name: &str) -> Option<FileRead>;
    /// Replaces the file `name` of the active change `id` with `bytes` when its current version is `base`, keeping
    /// its mode; equal bytes write nothing. Refuses a read-only file with its I/O error.
    fn write_file(
        &self,
        key: &str,
        id: &str,
        name: &str,
        bytes: &[u8],
        base: &str,
    ) -> Result<WriteResult, StoreError>;
    /// The reference the archive of the change `id` on `date` (`YYYY-MM-DD`) gets.
    fn archive_ref(&self, id: &str, date: &str) -> String;
    /// Moves the active change `id` to the archive and returns its reference.
    fn archive(&self, key: &str, id: &str, date: &str) -> Result<String, StoreError>;
    /// The modification time of `change.yaml`, or of the change when it has none, in UTC.
    fn updated(&self, key: &str, change: &ChangeRef) -> Result<String, StoreError>;
    /// The absolute folder of the change, whether or not it exists; agents work in it.
    fn dir_of(&self, key: &str, change: &ChangeRef) -> Result<PathBuf, StoreError>;
}

#[cfg(test)]
mod tests;

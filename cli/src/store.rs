//! The port in front of theway's change data: the projects of a home, their active and archived changes and those
//! changes' files. Callers address a project by key, a change by `ChangeRef` and a file by name, never by path;
//! `dir_of` is the one exit from a key to a folder.

pub mod files;

use std::fmt;
use std::path::PathBuf;

use crate::ids::{ChangeId, ProjectKey};
use crate::io::PathError;

/// An active change by ID, or an archived one by its opaque reference (never parsed by a caller).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeRef {
    Active(ChangeId),
    Archived(String),
}

/// One archived change. It is dated when its reference names a date and the change's ID; otherwise `id` and `date`
/// are both `None`. A reference naming a date and an invalid change ID is not listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub reference: String,
    pub id: Option<ChangeId>,
    pub date: Option<String>,
}

/// A file's bytes and its version: the SHA-256 of the bytes, as hex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRead {
    pub bytes: Vec<u8>,
    pub version: String,
}

/// What a compare-and-swap write did: `Conflict` carries the current version, `None` when the file cannot be read;
/// `Exists`, the answer to a create (no base) over something already at the path, carries that file's version, `None`
/// when it cannot be read as a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteResult {
    Written(String),
    Unchanged(String),
    Conflict(Option<String>),
    Exists(Option<String>),
}

/// Why the store refused a call: an unknown change or file, an invalid ID or reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreCode {
    Missing,
    Invalid,
}

/// A call the store refused, or the I/O error that stopped it.
#[derive(Debug)]
pub enum StoreError {
    Refused(
        #[cfg_attr(
            not(test),
            expect(
                dead_code,
                reason = "only the tests use it since the dashboard stopped reading changes"
            )
        )]
        StoreCode,
        String,
    ),
    Io(PathError),
}

impl StoreError {
    /// The refusal's code, `None` for an I/O error.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "only the tests use it since the dashboard stopped reading changes"
        )
    )]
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

/// A change folder read once: its visible regular file count and the names `file_names` gives, in that order.
/// `read_in` and `write_in` with a base accept only those names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeListing {
    pub change: ChangeRef,
    pub dir: PathBuf,
    pub file_count: usize,
    pub names: Vec<String>,
}

impl ChangeListing {
    /// Whether the listing holds the file `name`.
    pub fn holds(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }
}

/// Synchronous access to the change data of a home. An `id`, `ref` or file `name` is accepted only when the store
/// lists it itself (`active_ids`, `archived`, `file_names`); any other is treated as absent.
pub trait ChangeStore {
    /// The active change IDs of the project, sorted, a folder whose name is not a valid change ID left out; none when
    /// it has no `changes` folder, the error when that folder cannot be read.
    fn active_ids(&self, key: &ProjectKey) -> Result<Vec<ChangeId>, StoreError>;
    /// Every archived change of the project, dated or not, sorted by reference; none when it has no archive folder,
    /// the error when that folder cannot be read.
    fn archived(&self, key: &ProjectKey) -> Result<Vec<ArchiveEntry>, StoreError>;
    /// The change folders `active_ids` and `archived` leave out because their name (a dated archive folder's ID part)
    /// is not a valid change ID, relative to the project folder: `changes/<name>`, then `changes/archive/<name>`,
    /// each sorted; none from a folder that cannot be read.
    fn skipped(&self, key: &ProjectKey) -> Vec<String>;
    /// `change.yaml` when present, then the Markdown files: `spec.md`, `design.md`, `notes.md` first, the others by
    /// name.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "only the tests use it since the dashboard stopped reading changes"
        )
    )]
    fn file_names(&self, key: &ProjectKey, change: &ChangeRef) -> Vec<String>;
    /// A listed file's bytes and version, `None` when it is absent or cannot be read.
    fn read_file(&self, key: &ProjectKey, change: &ChangeRef, name: &str) -> Option<FileRead>;
    /// The active change `id` read once, when `active` (the IDs the caller read with `active_ids`) holds it, without
    /// listing `changes/` again; `None` for any other.
    fn listing(
        &self,
        key: &ProjectKey,
        id: &ChangeId,
        active: &[ChangeId],
    ) -> Option<ChangeListing>;
    /// `read_file` for a name the listing holds, without listing the folder again; `None` for any other name.
    fn read_in(&self, listing: &ChangeListing, name: &str) -> Option<FileRead>;
    /// `write_file` for the listing of an active change, without listing the folder again. With a `base`, the name
    /// must be one the listing holds; with none, one `write_file`'s name rule accepts. The `Missing` refusal for any
    /// other name.
    fn write_in(
        &self,
        listing: &ChangeListing,
        name: &str,
        bytes: &[u8],
        base: Option<&str>,
    ) -> Result<WriteResult, StoreError>;
    /// Replaces the file `name` of the active change `id` with `bytes` when its current version is `base`, keeping
    /// its mode; equal bytes write nothing. Refuses a read-only file with its I/O error. With no `base`, creates the
    /// missing file `name`: `change.yaml`, or one path segment ending in `.md` that does not start with `.` and holds
    /// no `/`, `\` or NUL (the `Missing` refusal for any other name); `Exists` when anything is already at its path.
    fn write_file(
        &self,
        key: &ProjectKey,
        id: &ChangeId,
        name: &str,
        bytes: &[u8],
        base: Option<&str>,
    ) -> Result<WriteResult, StoreError>;
    /// The reference the archive of the change `id` on `date` (`YYYY-MM-DD`) gets.
    fn archive_ref(&self, id: &ChangeId, date: &str) -> String;
    /// Whether anything (a folder, a file or a link, even a broken one) is at the archive reference `reference`.
    fn archive_taken(&self, key: &ProjectKey, reference: &str) -> bool;
    /// Moves the active change `id` to the archive and returns its reference: creates the archive folder, then
    /// renames the change into it. It checks nothing: the caller has checked the change and the destination.
    fn archive(&self, key: &ProjectKey, id: &ChangeId, date: &str) -> Result<String, StoreError>;
    /// The modification time of `change.yaml`, or of the change when it has none, in UTC.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "only the tests use it since the dashboard stopped reading changes"
        )
    )]
    fn updated(&self, key: &ProjectKey, change: &ChangeRef) -> Result<String, StoreError>;
    /// The absolute folder of the change, whether or not it exists; agents work in it.
    fn dir_of(&self, key: &ProjectKey, change: &ChangeRef) -> Result<PathBuf, StoreError>;
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

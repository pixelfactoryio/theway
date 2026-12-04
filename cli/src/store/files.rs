//! The `ChangeStore` backed by the folders of a home: `<home>/projects/<key>/changes/<id>` for an active change and
//! `<home>/projects/<key>/changes/archive/<ref>` for an archived one, `<ref>` being `<date>-<id>` for a dated archive.

use regex::Regex;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use crate::change::names::CHANGE_FILE;
use crate::ids::{ChangeId, ProjectKey};
use crate::io::{
    PathError, create_dir_all, is_dir, is_file, names_or_none, probe_write, read_names, rename,
    write_atomic,
};
use crate::project::project_dir;
use crate::store::{
    ArchiveEntry, ChangeListing, ChangeRef, ChangeStore, FileRead, StoreCode, StoreError,
    WriteResult,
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

/// The active change folders of the project folder `dir`, sorted (archive excluded), whatever their name.
fn active_dirs(dir: &Path) -> Result<Vec<String>, PathError> {
    Ok(subdirs(&dir.join("changes"))?
        .into_iter()
        .filter(|n| n != "archive")
        .collect())
}

/// The archive folder names of the project folder `dir`, sorted.
fn archive_dirs(dir: &Path) -> Result<Vec<String>, PathError> {
    subdirs(&dir.join("changes").join("archive"))
}

/// The Markdown file names of `names`: `spec.md`, `design.md`, `notes.md` when present, then the others by name,
/// case ignored first.
fn markdown_names(mut names: Vec<String>) -> Vec<String> {
    names.sort();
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

/// The entry of an archive folder: dated when its name is a date and a valid change ID, undated when it names no
/// date; `Err` with the name when it names a date and an invalid change ID.
fn entry_of(reference: String) -> Result<ArchiveEntry, String> {
    if !DATED.is_match(&reference) {
        return Ok(ArchiveEntry {
            reference,
            id: None,
            date: None,
        });
    }
    let Ok(id) = ChangeId::parse(&reference[11..]) else {
        return Err(reference);
    };
    let date = reference[..10].to_string();
    Ok(ArchiveEntry {
        reference,
        id: Some(id),
        date: Some(date),
    })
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
    fn project(&self, key: &ProjectKey) -> PathBuf {
        project_dir(&self.home, key)
    }

    fn changes_dir(&self, key: &ProjectKey) -> PathBuf {
        self.project(key).join("changes")
    }

    /// The listing of the change folder `dir`, read once: its non-hidden regular files counted, then `change.yaml`
    /// when it is a file and the non-hidden regular `.md` files, as `file_names` orders them. A folder that cannot be
    /// read lists no file.
    fn read_listing(&self, change: &ChangeRef, dir: PathBuf) -> ChangeListing {
        let files: Vec<String> = read_names(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| !n.starts_with('.') && is_file(&dir.join(n)))
            .collect();
        let mut names = Vec::new();
        if is_file(&dir.join(CHANGE_FILE)) {
            names.push(CHANGE_FILE.to_string());
        }
        let markdown = files
            .iter()
            .filter(|n| n.ends_with(".md"))
            .cloned()
            .collect();
        names.extend(markdown_names(markdown));
        ChangeListing {
            change: change.clone(),
            dir,
            file_count: files.len(),
            names,
        }
    }

    /// The listing of a change the store lists, `None` for any other.
    fn listing_of(&self, key: &ProjectKey, change: &ChangeRef) -> Option<ChangeListing> {
        let dir = self.listed(key, change)?;
        Some(self.read_listing(change, dir))
    }

    /// The folder of a change the store lists, `None` for any other.
    fn listed(&self, key: &ProjectKey, change: &ChangeRef) -> Option<PathBuf> {
        let (listed, name) = match change {
            ChangeRef::Active(id) => (active_dirs(&self.project(key)), id.as_str()),
            ChangeRef::Archived(r) => (archive_dirs(&self.project(key)), r.as_str()),
        };
        let known = listed.is_ok_and(|names| names.iter().any(|n| n == name));
        if known {
            self.dir_of(key, change).ok()
        } else {
            None
        }
    }
}

impl ChangeStore for FileStore {
    fn project_keys(&self) -> Vec<ProjectKey> {
        let dir = self.home.join("projects");
        let mut keys: Vec<ProjectKey> = visible_names(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| is_dir(&dir.join(n)))
            .filter_map(|n| ProjectKey::parse(&n).ok())
            .collect();
        keys.sort();
        keys
    }

    fn active_ids(&self, key: &ProjectKey) -> Result<Vec<ChangeId>, StoreError> {
        Ok(active_dirs(&self.project(key))?
            .into_iter()
            .filter_map(|n| ChangeId::parse(&n).ok())
            .collect())
    }

    fn archived(&self, key: &ProjectKey) -> Result<Vec<ArchiveEntry>, StoreError> {
        Ok(archive_dirs(&self.project(key))?
            .into_iter()
            .filter_map(|n| entry_of(n).ok())
            .collect())
    }

    fn skipped(&self, key: &ProjectKey) -> Vec<String> {
        let dir = self.project(key);
        let active = active_dirs(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| ChangeId::parse(n).is_err())
            .map(|n| format!("changes/{n}"));
        let archived = archive_dirs(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|n| entry_of(n).err())
            .map(|n| format!("changes/archive/{n}"));
        active.chain(archived).collect()
    }

    fn file_names(&self, key: &ProjectKey, change: &ChangeRef) -> Vec<String> {
        self.listing_of(key, change)
            .map(|l| l.names)
            .unwrap_or_default()
    }

    fn read_file(&self, key: &ProjectKey, change: &ChangeRef, name: &str) -> Option<FileRead> {
        self.read_in(&self.listing_of(key, change)?, name)
    }

    fn write_file(
        &self,
        key: &ProjectKey,
        id: &ChangeId,
        name: &str,
        bytes: &[u8],
        base: Option<&str>,
    ) -> Result<WriteResult, StoreError> {
        let change = ChangeRef::Active(id.clone());
        match self.listing_of(key, &change) {
            Some(listing) => self.write_in(&listing, name, bytes, base),
            None => Err(not_found(name, &change)),
        }
    }

    fn listing(
        &self,
        key: &ProjectKey,
        id: &ChangeId,
        active: &[ChangeId],
    ) -> Option<ChangeListing> {
        if !active.contains(id) {
            return None;
        }
        let change = ChangeRef::Active(id.clone());
        let dir = self.dir_of(key, &change).ok()?;
        Some(self.read_listing(&change, dir))
    }

    fn read_in(&self, listing: &ChangeListing, name: &str) -> Option<FileRead> {
        if !listing.holds(name) {
            return None;
        }
        let bytes = fs::read(listing.dir.join(name)).ok()?;
        let version = sha256(&bytes);
        Some(FileRead { bytes, version })
    }

    fn write_in(
        &self,
        listing: &ChangeListing,
        name: &str,
        bytes: &[u8],
        base: Option<&str>,
    ) -> Result<WriteResult, StoreError> {
        if !matches!(listing.change, ChangeRef::Active(_)) {
            return Err(not_found(name, &listing.change));
        }
        let Some(base) = base else {
            return create_in(listing, name, bytes);
        };
        if !listing.holds(name) {
            return Err(not_found(name, &listing.change));
        }
        let path = listing.dir.join(name);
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
        probe_write(&path)?;
        write_atomic(&path, bytes, mode_of(&path))?;
        Ok(WriteResult::Written(sha256(bytes)))
    }

    fn archive_ref(&self, id: &ChangeId, date: &str) -> String {
        format!("{date}-{id}")
    }

    fn archive_taken(&self, key: &ProjectKey, reference: &str) -> bool {
        self.dir_of(key, &ChangeRef::Archived(reference.to_string()))
            .is_ok_and(|dst| fs::symlink_metadata(dst).is_ok())
    }

    fn archive(&self, key: &ProjectKey, id: &ChangeId, date: &str) -> Result<String, StoreError> {
        let src = self.dir_of(key, &ChangeRef::Active(id.clone()))?;
        let reference = self.archive_ref(id, date);
        let dst = self.dir_of(key, &ChangeRef::Archived(reference.clone()))?;
        let archive = self.changes_dir(key).join("archive");
        create_dir_all(&archive)?;
        rename(&src, &dst)?;
        Ok(reference)
    }

    fn updated(&self, key: &ProjectKey, change: &ChangeRef) -> Result<String, StoreError> {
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

    fn dir_of(&self, key: &ProjectKey, change: &ChangeRef) -> Result<PathBuf, StoreError> {
        Ok(match change {
            ChangeRef::Active(id) => self.changes_dir(key).join(id.as_str()),
            ChangeRef::Archived(r) => self.changes_dir(key).join("archive").join(segment(r)?),
        })
    }
}

/// Whether a missing file `name` may be created in a change: `change.yaml`, or one path segment ending in `.md` that
/// does not start with `.` and holds no `/`, `\`, `:` or NUL. A `:` would be a drive prefix (`C:x.md`, which
/// `Path::join` lets replace the folder) or an alternate data stream (`a:b.md`) on Windows.
fn creatable(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    let one_segment = matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none();
    name == CHANGE_FILE
        || (one_segment
            && name.ends_with(".md")
            && !name.starts_with('.')
            && !name.contains(['/', '\\', ':', '\0']))
}

/// Creates the file `name` of the change of `listing` with `bytes`, when the name rule accepts it (checked before the
/// path is joined) and nothing is at its path. The check reads the path itself, not the listing: on a
/// case-insensitive filesystem, `SPEC.md` would otherwise replace `spec.md`.
fn create_in(listing: &ChangeListing, name: &str, bytes: &[u8]) -> Result<WriteResult, StoreError> {
    if !creatable(name) {
        return Err(not_found(name, &listing.change));
    }
    let path = listing.dir.join(name);
    if fs::symlink_metadata(&path).is_ok() {
        return Ok(WriteResult::Exists(
            fs::read(&path).ok().map(|b| sha256(&b)),
        ));
    }
    write_atomic(&path, bytes, None)?;
    Ok(WriteResult::Written(sha256(bytes)))
}

/// The refusal of a file `name` that the change does not list: `<name> of <id> not found`.
fn not_found(name: &str, change: &ChangeRef) -> StoreError {
    let of = match change {
        ChangeRef::Active(id) => id.as_str(),
        ChangeRef::Archived(r) => r.as_str(),
    };
    StoreError::Refused(StoreCode::Missing, format!("{name} of {of} not found"))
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

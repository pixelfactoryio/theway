//! The data home, paths as Node's `path` module builds them, and the file operations the commands share.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use crate::language_schema::is_name;
use crate::text::escaped;

/// An I/O error with the path it happened on, printed as `<path>: <error>`.
#[derive(Debug)]
pub struct PathError {
    pub path: PathBuf,
    pub error: std::io::Error,
}

impl PathError {
    pub fn new(path: &Path, error: std::io::Error) -> Self {
        Self {
            path: path.to_path_buf(),
            error,
        }
    }
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.error)
    }
}

impl std::error::Error for PathError {}

/// A path as text, for an output line.
pub fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `path` with its `.` and `..` segments resolved lexically and its repeated and trailing separators removed, as
/// Node's `path.normalize` gives it.
pub fn normalize(path: &Path) -> PathBuf {
    let mut parts: Vec<Component<'_>> = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                Some(Component::RootDir) | Some(Component::Prefix(_)) => {}
                _ => parts.push(c),
            },
            _ => parts.push(c),
        }
    }
    let mut out = PathBuf::new();
    for c in parts {
        out.push(c.as_os_str());
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// The current directory, or the line that says it cannot be read.
pub fn current_dir() -> Result<PathBuf, String> {
    std::env::current_dir().map_err(|e| format!("cannot read the current directory: {e}"))
}

/// `path` made absolute against the current directory and normalized, as Node's `path.resolve` gives it.
pub fn resolve_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return normalize(path);
    }
    match std::env::current_dir() {
        Ok(cwd) => normalize(&cwd.join(path)),
        Err(_) => normalize(path),
    }
}

/// The user's home folder: `HOME` on Unix, `USERPROFILE` on Windows, else the system's record.
pub fn home_dir() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// `~/.theway`, the data home when neither `THEWAY_HOME` nor the pointer names one.
pub fn default_home() -> PathBuf {
    home_dir().join(".theway")
}

/// `${XDG_CONFIG_HOME:-~/.config}/theway/home`: the data home recorded at install for a custom `THEWAY_HOME`.
pub fn pointer_path() -> PathBuf {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").unwrap_or_default();
    let base = if xdg.is_empty() {
        home_dir().join(".config")
    } else {
        PathBuf::from(xdg)
    };
    normalize(&base.join("theway").join("home"))
}

/// The trimmed contents of the pointer file, `""` when it is absent, unreadable or empty.
pub fn read_pointer() -> String {
    read_text(&pointer_path())
        .map(|t| t.trim().to_string())
        .unwrap_or_default()
}

/// Where the data home came from: `THEWAY_HOME`, the pointer file, or the default `~/.theway`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeSource {
    Env,
    Pointer,
    Default,
}

impl HomeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            HomeSource::Env => "env",
            HomeSource::Pointer => "pointer",
            HomeSource::Default => "default",
        }
    }
}

/// The data home and its source: a non-empty `THEWAY_HOME`, else a non-empty pointer, else `~/.theway`.
pub fn resolve_home() -> (PathBuf, HomeSource) {
    let env = std::env::var_os("THEWAY_HOME").unwrap_or_default();
    if !env.is_empty() {
        return (resolve_path(Path::new(&env)), HomeSource::Env);
    }
    let pointer = read_pointer();
    if !pointer.is_empty() {
        return (resolve_path(Path::new(&pointer)), HomeSource::Pointer);
    }
    (default_home(), HomeSource::Default)
}

/// The resolved data home (see `resolve_home`).
pub fn theway_home() -> PathBuf {
    resolve_home().0
}

pub fn is_dir(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_dir())
}

pub fn is_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file())
}

/// The bytes of a file, `None` when it cannot be read.
pub fn read_bytes(path: &Path) -> Option<Vec<u8>> {
    fs::read(path).ok()
}

/// The text of a file, decoded as UTF-8 with invalid bytes replaced; `None` when it cannot be read.
pub fn read_text(path: &Path) -> Option<String> {
    read_bytes(path).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// The names of the entries of a folder, `None` when it cannot be read.
pub fn read_names(dir: &Path) -> Option<Vec<String>> {
    let entries = fs::read_dir(dir).ok()?;
    Some(
        entries
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
    )
}

/// Candidate file texts the resolver reads before the disk, keyed by absolute path: `Some` is the file's text, `None`
/// a file taken as absent. The CLI never passes one.
pub type Overlay = HashMap<PathBuf, Option<String>>;

/// Whether `path` is a file: per the overlay when it holds the path, else on disk.
pub fn is_file_in(path: &Path, overlay: Option<&Overlay>) -> bool {
    if let Some(value) = overlay.and_then(|o| o.get(path)) {
        return value.is_some();
    }
    is_file(path)
}

/// The text of `path`: the overlay's when it holds the path, else the disk's; `None` when it cannot be read.
pub fn read_text_in(path: &Path, overlay: Option<&Overlay>) -> Option<String> {
    if let Some(value) = overlay.and_then(|o| o.get(path)) {
        return value.clone();
    }
    read_text(path)
}

/// `<target>.tmp-<pid>`: the temp file `write_atomic` writes first.
pub fn temp_path(target: &Path) -> PathBuf {
    let mut name = OsString::from(target.as_os_str());
    name.push(format!(".tmp-{}", std::process::id()));
    PathBuf::from(name)
}

/// Writes `data` to `target` through a temp file in the same folder, so an interrupted write never leaves a truncated
/// target. With `mode`, the target gets that mode (on Unix). The data is flushed before the rename and the folder after
/// it, so the new content is on disk when it returns.
pub fn write_atomic(target: &Path, data: &[u8], mode: Option<u32>) -> Result<(), PathError> {
    let tmp = temp_path(target);
    let written = write_then_rename(&tmp, target, data, mode);
    let _ = fs::remove_file(&tmp);
    written?;
    if let Some(dir) = target.parent() {
        sync_dir(dir);
    }
    Ok(())
}

fn write_then_rename(
    tmp: &Path,
    target: &Path,
    data: &[u8],
    mode: Option<u32>,
) -> Result<(), PathError> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(m);
    }
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options.open(tmp).map_err(|e| PathError::new(tmp, e))?;
    file.write_all(data).map_err(|e| PathError::new(tmp, e))?;
    // The umask, or a stale tmp file, may have left another mode.
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(m))
            .map_err(|e| PathError::new(tmp, e))?;
    }
    file.sync_all().map_err(|e| PathError::new(tmp, e))?;
    drop(file);
    fs::rename(tmp, target).map_err(|e| PathError::new(target, e))
}

/// Flushes the folder's entries to disk, ignoring any error: the caller's write has already succeeded.
fn sync_dir(dir: &Path) {
    if let Ok(f) = fs::File::open(dir) {
        let _ = f.sync_all();
    }
}

/// Removes `dir` when it is an empty folder, never following a symlink; true when it is gone. False when it is a
/// file, a symlink, not empty or unreadable.
pub fn remove_if_empty(dir: &Path) -> bool {
    let gone = |e: std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    match fs::symlink_metadata(dir) {
        Err(e) => return gone(e),
        Ok(m) if !m.is_dir() => return false,
        Ok(_) => {}
    }
    match fs::read_dir(dir) {
        Err(e) => return gone(e),
        Ok(mut entries) => {
            if entries.next().is_some() {
                return false;
            }
        }
    }
    match fs::remove_dir(dir) {
        Ok(()) => true,
        Err(e) => gone(e),
    }
}

/// The message `invalid <kind> name '<wanted>'` when `wanted` is given and not a name; `None` otherwise.
pub fn invalid_name(kind: &str, wanted: Option<&str>) -> Option<String> {
    match wanted {
        Some(w) if !is_name(w) => Some(format!("invalid {kind} name '{}'", escaped(w))),
        _ => None,
    }
}

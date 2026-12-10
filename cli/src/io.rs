//! The data home and the environment a command runs in, path helpers, and the file operations the commands share.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::CliError;

/// An I/O error with the path it happened on, printed as `<path>: <error>`.
#[derive(Debug)]
pub struct PathError {
    pub path: PathBuf,
    pub error: io::Error,
}

impl PathError {
    pub fn new(path: &Path, error: io::Error) -> Self {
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

/// `path` with its `.` and `..` segments resolved lexically and its repeated and trailing separators removed; `.` for
/// an empty result. A `..` above the root stays at the root.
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

/// `path` made absolute against `cwd`, the current directory `Env` read, and normalized; normalized only when the
/// current directory could not be read (`None`).
pub fn resolve_path(path: &Path, cwd: Option<&Path>) -> PathBuf {
    if path.is_absolute() {
        return normalize(path);
    }
    match cwd {
        Some(cwd) => normalize(&cwd.join(path)),
        None => normalize(path),
    }
}

/// The error of a command that needs the user's home folder when none can be found.
pub fn no_home() -> CliError {
    CliError::Message("cannot find your home folder; set HOME".to_string())
}

/// The user's home folder from what the system gives (`HOME` on Unix, `USERPROFILE` on Windows, else its record):
/// none and an empty path are both missing, since an empty one would put every folder under it in the current
/// directory.
pub fn home_from(home: Option<PathBuf>) -> Result<PathBuf, CliError> {
    match home {
        Some(h) if !h.as_os_str().is_empty() => Ok(h),
        _ => Err(no_home()),
    }
}

/// The user's home folder (see `home_from`).
#[expect(
    clippy::disallowed_methods,
    reason = "one of Env::resolve's readers of the environment"
)]
fn home_dir() -> Result<PathBuf, CliError> {
    home_from(std::env::home_dir())
}

/// `~/.theway` under the user's home `user`, the data home when neither `THEWAY_HOME` nor the pointer names one.
fn default_home(user: Option<&Path>) -> Result<PathBuf, CliError> {
    Ok(home_from(user.map(Path::to_path_buf))?.join(".theway"))
}

/// `${XDG_CONFIG_HOME:-~/.config}/theway/home`, with `user` as `~`: the data home recorded at install for a custom
/// `THEWAY_HOME`.
#[expect(
    clippy::disallowed_methods,
    reason = "one of Env::resolve's readers of the environment"
)]
fn pointer_path(user: Option<&Path>) -> Result<PathBuf, CliError> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").unwrap_or_default();
    let base = if xdg.is_empty() {
        home_from(user.map(Path::to_path_buf))?.join(".config")
    } else {
        PathBuf::from(xdg)
    };
    Ok(normalize(&base.join("theway").join("home")))
}

/// The trimmed contents of the pointer file at `path`, `None` when it is absent, unreadable or empty.
fn read_pointer(path: &Path) -> Option<String> {
    let text = read_text(path).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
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

/// The data home and its source: a non-empty `THEWAY_HOME`, else the pointer's contents `pointer`, else `~/.theway`
/// under the user's home `user`; relative paths resolved against `cwd`.
#[expect(
    clippy::disallowed_methods,
    reason = "one of Env::resolve's readers of the environment"
)]
fn theway_home(
    cwd: Option<&Path>,
    user: Option<&Path>,
    pointer: Option<&str>,
) -> Result<(PathBuf, HomeSource), CliError> {
    let env = std::env::var_os("THEWAY_HOME").unwrap_or_default();
    if !env.is_empty() {
        return Ok((resolve_path(Path::new(&env), cwd), HomeSource::Env));
    }
    if let Some(named) = pointer {
        return Ok((resolve_path(Path::new(named), cwd), HomeSource::Pointer));
    }
    Ok((default_home(user)?, HomeSource::Default))
}

/// `CLAUDE_CONFIG_DIR`'s value `var` trimmed, `None` when unset or blank, and the Claude home: that folder, else
/// `.claude` under the user's home `user`, else `None`.
pub fn claude_dirs(
    var: Option<OsString>,
    user: Option<&Path>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    let config_dir = var.and_then(|v| {
        let trimmed = v.to_string_lossy().trim().to_string();
        (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
    });
    let claude = config_dir
        .clone()
        .or_else(|| user.map(|u| u.join(".claude")));
    (config_dir, claude)
}

/// What the commands run in, resolved once: the only reader of the process environment, the current directory and
/// the user's home folder besides install's `InstallEnv::resolve`.
#[derive(Debug)]
pub struct Env {
    /// The data home.
    pub home: PathBuf,
    /// Where `home` came from.
    pub source: HomeSource,
    /// The user's home folder as the system gives it, `None` when it cannot be found.
    pub user_home: Option<PathBuf>,
    /// The home pointer file, `None` when neither `XDG_CONFIG_HOME` nor the user's home is known.
    pub pointer: Option<PathBuf>,
    /// The pointer's trimmed contents, `None` when it is absent, unreadable or empty.
    pub pointer_text: Option<String>,
    /// `CLAUDE_CONFIG_DIR` trimmed, `None` when unset or blank.
    pub claude_config_dir: Option<PathBuf>,
    /// The Claude home: `claude_config_dir`, else `<user_home>/.claude`, `None` when neither is known.
    pub claude: Option<PathBuf>,
    cwd: io::Result<PathBuf>,
}

impl Env {
    /// The data home, the current directory, the user's home folder, the pointer and the Claude home; the error when
    /// the data home cannot be found. A current directory that cannot be read is an error only for the commands that read it
    /// (`cwd`); a user home or pointer that cannot be found or read is `None`.
    #[expect(
        clippy::disallowed_methods,
        reason = "Env::resolve is where the commands read the environment"
    )]
    pub fn resolve() -> Result<Env, CliError> {
        let cwd = std::env::current_dir();
        let user_home = home_dir().ok();
        let pointer = pointer_path(user_home.as_deref()).ok();
        let pointer_text = pointer.as_deref().and_then(read_pointer);
        let (home, source) = theway_home(
            cwd.as_deref().ok(),
            user_home.as_deref(),
            pointer_text.as_deref(),
        )?;
        let (claude_config_dir, claude) =
            claude_dirs(std::env::var_os("CLAUDE_CONFIG_DIR"), user_home.as_deref());
        Ok(Env {
            home,
            source,
            user_home,
            pointer,
            pointer_text,
            claude_config_dir,
            claude,
            cwd,
        })
    }

    /// The current directory, or the error that says it cannot be read.
    pub fn cwd(&self) -> Result<&Path, CliError> {
        match &self.cwd {
            Ok(cwd) => Ok(cwd),
            Err(e) => Err(CliError::Message(format!(
                "cannot read the current directory: {e}"
            ))),
        }
    }

    /// The current directory, `None` when it cannot be read: what `resolve_path` resolves against.
    pub fn cwd_if_read(&self) -> Option<&Path> {
        self.cwd.as_deref().ok()
    }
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

/// The text of a file, decoded as UTF-8 with invalid bytes replaced.
pub fn read_text(path: &Path) -> io::Result<String> {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// The names of the entries of a folder.
pub fn read_names(dir: &Path) -> io::Result<Vec<String>> {
    Ok(fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect())
}

/// The SHA-256 of `data`, as hex: a file's version.
pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The names of a folder's entries, none when it does not exist; the error when it cannot be read.
pub fn names_or_none(dir: &Path) -> io::Result<Vec<String>> {
    match read_names(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        other => other,
    }
}

/// The names of the regular `.md` files directly in `dir` (a link followed), sorted; with `hidden`, the names that
/// start with `.` too. None when it cannot be read.
pub fn md_files(dir: &Path, hidden: bool) -> Vec<String> {
    let mut names: Vec<String> = read_names(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| (hidden || !n.starts_with('.')) && n.ends_with(".md") && is_file(&dir.join(n)))
        .collect();
    names.sort();
    names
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

/// The text of `path`: the overlay's when it holds the path (a file it holds as absent is not found), else the
/// disk's.
pub fn read_text_in(path: &Path, overlay: Option<&Overlay>) -> io::Result<String> {
    if let Some(value) = overlay.and_then(|o| o.get(path)) {
        return value
            .clone()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound));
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
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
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

#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
fn write_then_rename(
    tmp: &Path,
    target: &Path,
    data: &[u8],
    mode: Option<u32>,
) -> Result<(), PathError> {
    write_temp(tmp, data, mode)?;
    fs::rename(tmp, target).map_err(|e| PathError::new(target, e))
}

/// Writes `data` to the temp file `tmp` and flushes it to disk; with `mode`, the file gets that mode (on Unix). The
/// caller renames it into place, and removes it when anything fails.
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
pub fn write_temp(tmp: &Path, data: &[u8], mode: Option<u32>) -> Result<(), PathError> {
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
    file.sync_all().map_err(|e| PathError::new(tmp, e))
}

/// Flushes the folder's entries to disk, ignoring any error: the caller's write has already succeeded.
pub fn sync_dir(dir: &Path) {
    if let Ok(f) = fs::File::open(dir) {
        let _ = f.sync_all();
    }
}

/// Creates the folder `dir` and every missing folder above it; one that exists is not an error.
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
pub fn create_dir_all(dir: &Path) -> Result<(), PathError> {
    fs::create_dir_all(dir).map_err(|e| PathError::new(dir, e))
}

/// Writes `data` to `path` in place, creating or truncating it.
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
pub fn write_bytes(path: &Path, data: &[u8]) -> Result<(), PathError> {
    fs::write(path, data).map_err(|e| PathError::new(path, e))
}

/// Renames `from` to `to`; the error names `from`.
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
pub fn rename(from: &Path, to: &Path) -> Result<(), PathError> {
    fs::rename(from, to).map_err(|e| PathError::new(from, e))
}

/// Removes the file at `path`; nothing there is an error.
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
pub fn remove_file(path: &Path) -> Result<(), PathError> {
    fs::remove_file(path).map_err(|e| PathError::new(path, e))
}

/// Removes the folder `dir` with its contents.
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
pub fn remove_dir_all(dir: &Path) -> Result<(), PathError> {
    fs::remove_dir_all(dir).map_err(|e| PathError::new(dir, e))
}

/// Opens the file at `path` for reading and writing, created empty when missing and never truncated: the file a lock
/// is taken on, which is opened for writing and not for appending, as locking on Windows needs.
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
pub fn open_lock_file(path: &Path) -> Result<fs::File, PathError> {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| PathError::new(path, e))
}

/// A file that lines are appended to, each written whole, created empty by `create`.
#[derive(Debug)]
pub struct Appender(fs::File);

impl Appender {
    /// Creates the file at `path` empty, truncating it when it exists.
    #[expect(
        clippy::disallowed_methods,
        reason = "io.rs's write helpers are where the crate writes the filesystem"
    )]
    pub fn create(path: &Path) -> Result<Appender, PathError> {
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .map(Appender)
            .map_err(|e| PathError::new(path, e))
    }

    /// Appends `text` in one write, ignoring any error: a line that cannot be written has no one to tell.
    pub fn append(&mut self, text: &str) {
        let _ = self.0.write_all(text.as_bytes());
    }
}

/// Removes the file at `path`; nothing there is not an error, a folder is.
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
pub fn remove_file_force(path: &Path) -> Result<(), PathError> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(PathError::new(path, e)),
        _ => Ok(()),
    }
}

/// Removes `dir` when it is an empty folder, never following a symlink; true when it is gone. False when it is a
/// file, a symlink, not empty or unreadable.
#[expect(
    clippy::disallowed_methods,
    reason = "io.rs's write helpers are where the crate writes the filesystem"
)]
pub fn remove_if_empty(dir: &Path) -> bool {
    let gone = |e: io::Error| e.kind() == io::ErrorKind::NotFound;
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

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

//! The project of the current directory: its root, its key and its folder under the home.

use regex::Regex;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use crate::io::{current_dir, is_dir, normalize, read_text, shown, theway_home, write_atomic};
use crate::output::{error, print, warning};
use crate::text::escaped;

static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9-]{1,200}$").expect("KEY"));

/// Why `v` is not a valid project key, `""` when it is one.
pub fn project_reason(v: &str) -> &'static str {
    if KEY.is_match(v) {
        ""
    } else {
        "must be letters, digits and \"-\", at most 200 characters"
    }
}

/// The trimmed stdout of `git rev-parse <flags>` in `cwd`, `None` when git fails or is missing.
fn rev_parse(cwd: &Path, flags: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("rev-parse")
        .args(flags)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// `path` without the `\\?\` prefix `canonicalize` gives on Windows (`\\?\UNC\` becomes `\\`).
pub fn without_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

/// The physical path of `path`, `path` itself when it cannot be resolved.
fn physical(path: PathBuf) -> PathBuf {
    match std::fs::canonicalize(&path) {
        Ok(p) => without_verbatim(p),
        Err(_) => path,
    }
}

/// The project root: the main repository's root from a repository, any of its subfolders or a linked worktree; the
/// worktree root of a bare repository or a separate git dir; the current directory outside git. Physical path.
pub fn project_root() -> Result<PathBuf, String> {
    let cwd = current_dir()?;
    let mut root = cwd.clone();
    let absolute: &[&str] = if cfg!(windows) {
        &["--path-format=absolute"]
    } else {
        &[]
    };
    let flags =
        |flag: &'static str| -> Vec<&str> { absolute.iter().copied().chain([flag]).collect() };
    if let Some(common) = rev_parse(&cwd, &flags("--git-common-dir")) {
        let dir = normalize(&cwd.join(&common));
        if dir.file_name().is_some_and(|n| n == ".git") {
            root = dir.parent().map(Path::to_path_buf).unwrap_or(dir);
        } else {
            root = match rev_parse(&cwd, &flags("--show-toplevel")) {
                Some(top) if !top.is_empty() => normalize(&cwd.join(top)),
                _ => cwd.clone(),
            };
        }
    }
    Ok(physical(root))
}

/// The key of a project root: its absolute path with every character outside `[A-Za-z0-9]` replaced by `-`.
pub fn key_of(root: &str) -> String {
    root.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The folder of a project under the home.
pub fn project_dir(home: &Path, key: &str) -> PathBuf {
    home.join("projects").join(key)
}

/// The root recorded in `<home>/projects/<key>/root`, without its one trailing newline. `None` when the file is
/// absent, cannot be read or is empty.
pub fn recorded_root(home: &Path, key: &str) -> Option<String> {
    let text = read_text(&project_dir(home, key).join("root"))?;
    let root = text.strip_suffix('\n').unwrap_or(&text);
    (!root.is_empty()).then(|| root.to_string())
}

/// The outcome of claiming a project folder for a root.
pub enum Claim {
    /// The folder is free, recorded for the root, or has no folder; with the warning of a record that failed.
    Ok(Option<String>),
    /// The folder records another root.
    Taken(String),
}

/// Claims the folder of `key` for `root`: records `root` in its `root` file when the folder exists and has no
/// record; refuses when it records another root. Nothing is written when the folder does not exist.
pub fn claim_key(home: &Path, key: &str, root: &str) -> Claim {
    let dir = project_dir(home, key);
    if !is_dir(&dir) {
        return Claim::Ok(None);
    }
    match recorded_root(home, key) {
        None => {
            let file = dir.join("root");
            match write_atomic(&file, format!("{root}\n").as_bytes(), None) {
                Ok(()) => Claim::Ok(None),
                Err(e) => Claim::Ok(Some(format!("cannot record {}: {e}", shown(&file)))),
            }
        }
        Some(recorded) if recorded == root => Claim::Ok(None),
        Some(recorded) => Claim::Taken(recorded),
    }
}

/// The project key: `over` once validated, else the key derived from the current directory, with the warning of a
/// claim that could not be recorded; or the error message.
pub fn resolve_key(over: Option<&str>) -> Result<(String, Option<String>), String> {
    if let Some(key) = over {
        let reason = project_reason(key);
        if reason.is_empty() {
            return Ok((key.to_string(), None));
        }
        return Err(format!("invalid project '{}': {reason}", escaped(key)));
    }
    let root = shown(&project_root()?);
    let key = key_of(&root);
    if key.chars().count() > 200 {
        return Err(format!(
            "project key for {root} is longer than 200 characters; pass --project <key>"
        ));
    }
    match claim_key(&theway_home(), &key, &root) {
        Claim::Taken(recorded) => Err(format!(
            "project key {key} is used by {recorded}; pass --project <key> to use another key for {root}"
        )),
        Claim::Ok(w) => Ok((key, w)),
    }
}

/// The key of `resolve_key(over)`, its warning printed; on its error, the error printed and the exit code.
pub fn project_key_or_exit(over: Option<&str>) -> Result<String, i32> {
    match resolve_key(over) {
        Err(e) => Err(error(&e)),
        Ok((key, w)) => {
            if let Some(w) = w {
                warning(&w);
            }
            Ok(key)
        }
    }
}

/// `theway project [--project <key>]`: the project key and folder.
pub fn cmd_project(over: Option<&str>) -> i32 {
    let key = match project_key_or_exit(over) {
        Ok(k) => k,
        Err(code) => return code,
    };
    print(&format!(
        "key: {key}\ndir: {}\n",
        shown(&project_dir(&theway_home(), &key))
    ));
    0
}

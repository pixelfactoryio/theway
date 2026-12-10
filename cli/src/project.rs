//! The project of the current directory: its root, its key and its folder under the home.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::CliError;
use crate::ids::{PROJECT_KEY_MAX, ProjectKey, parse_project_key};
use crate::io::{Env, is_dir, names_or_none, normalize, read_text, shown, write_atomic};
use crate::output::{print, warning};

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

/// The physical path of `path`, `path` itself when it cannot be resolved; on Windows without the `\\?\` prefix
/// unless the path needs it.
fn physical(path: PathBuf) -> PathBuf {
    dunce::canonicalize(&path).unwrap_or(path)
}

/// The project root: the main repository's root from a repository, any of its subfolders or a linked worktree; the
/// worktree root of a bare repository or a separate git dir; the current directory outside git. Physical path.
pub fn project_root(env: &Env) -> Result<PathBuf, CliError> {
    let cwd = env.cwd()?.to_path_buf();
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

/// The top level of the current checkout, as a physical path: `git rev-parse --show-toplevel` from the current
/// directory, the worktree in a linked worktree; the current directory when git fails or prints nothing (outside git,
/// in a git dir, in a bare repository).
pub fn checkout_root(env: &Env) -> Result<PathBuf, CliError> {
    let cwd = env.cwd()?.to_path_buf();
    let root = match rev_parse(&cwd, &["--show-toplevel"]) {
        Some(top) if !top.is_empty() => normalize(&cwd.join(top)),
        _ => cwd,
    };
    Ok(physical(root))
}

/// The folder of a project under the home.
pub fn project_dir(home: &Path, key: &ProjectKey) -> PathBuf {
    home.join("projects").join(key.as_str())
}

/// The project keys of a home: the non-hidden subfolders of `<home>/projects` whose name is a project key, sorted;
/// none when that folder does not exist or cannot be read.
pub fn project_keys(home: &Path) -> Vec<ProjectKey> {
    let dir = home.join("projects");
    let mut keys: Vec<ProjectKey> = names_or_none(&dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| !n.starts_with('.'))
        .filter(|n| is_dir(&dir.join(n)))
        .filter_map(|n| ProjectKey::parse(&n).ok())
        .collect();
    keys.sort();
    keys
}

/// The root recorded in `<home>/projects/<key>/root`, without its one trailing newline. `None` when the file is
/// absent, cannot be read or is empty.
pub fn recorded_root(home: &Path, key: &ProjectKey) -> Option<String> {
    let text = read_text(&project_dir(home, key).join("root")).ok()?;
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
pub fn claim_key(home: &Path, key: &ProjectKey, root: &str) -> Claim {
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
/// claim that could not be recorded.
pub fn resolve_key(
    env: &Env,
    over: Option<&str>,
) -> Result<(ProjectKey, Option<String>), CliError> {
    if let Some(key) = over {
        return Ok((parse_project_key(key)?, None));
    }
    let root = shown(&project_root(env)?);
    let key = ProjectKey::from_root(&root).map_err(|_| {
        CliError::Message(format!(
            "project key for {root} is longer than {PROJECT_KEY_MAX} characters; pass --project <key>"
        ))
    })?;
    match claim_key(&env.home, &key, &root) {
        Claim::Taken(recorded) => Err(CliError::Message(format!(
            "project key {key} is used by {recorded}; pass --project <key> to use another key for {root}"
        ))),
        Claim::Ok(w) => Ok((key, w)),
    }
}

/// The key of `resolve_key`, its warning sent to `warn`.
pub fn project_key(
    env: &Env,
    over: Option<&str>,
    warn: &mut dyn FnMut(&str),
) -> Result<ProjectKey, CliError> {
    let (key, w) = resolve_key(env, over)?;
    if let Some(w) = w {
        warn(&w);
    }
    Ok(key)
}

/// `theway project [--project <key>]`: the project key and folder.
pub fn cmd_project(env: &Env, over: Option<&str>) -> Result<(), CliError> {
    let key = project_key(env, over, &mut warning)?;
    print(&format!(
        "key: {key}\ndir: {}\n",
        shown(&project_dir(&env.home, &key))
    ));
    Ok(())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

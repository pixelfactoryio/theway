//! The `PATH` check after install: the copies of theway on `PATH` and the hint or warning about them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::install::WINDOWS;
use crate::install::disk::{access_exec, identity};
use crate::install::env::InstallEnv;
use crate::io::{is_file, normalize, resolve_path, shown};

/// The identities of the paths one run compares, each computed once, against the current directory `cwd`.
pub(super) struct Identities<'a> {
    cwd: Option<&'a Path>,
    known: HashMap<PathBuf, PathBuf>,
}

impl<'a> Identities<'a> {
    pub(super) fn new(cwd: Option<&'a Path>) -> Self {
        Self {
            cwd,
            known: HashMap::new(),
        }
    }

    fn of(&mut self, path: &Path) -> PathBuf {
        let cwd = self.cwd;
        self.known
            .entry(path.to_path_buf())
            .or_insert_with(|| identity(path, cwd))
            .clone()
    }
}

/// True when `dir` is an npm `node_modules/.bin` folder, where npm puts its local and npx shims.
fn is_npm_bin(dir: &Path) -> bool {
    let dir = dir.to_string_lossy();
    let parts: Vec<String> = dir
        .split(['\\', '/'])
        .filter(|p| !p.is_empty())
        .map(str::to_lowercase)
        .collect();
    parts.len() >= 2 && parts[parts.len() - 2] == "node_modules" && parts[parts.len() - 1] == ".bin"
}

/// The theway copy of a `PATH` folder: an executable `theway`; on Windows `theway.exe`, else `theway.cmd`.
fn copy_in(dir: &Path) -> Option<PathBuf> {
    let names: &[&str] = if WINDOWS {
        &["theway.exe", "theway.cmd"]
    } else {
        &["theway"]
    };
    let found = names
        .iter()
        .map(|n| normalize(&dir.join(n)))
        .find(|p| is_file(p))?;
    access_exec(&found).ok()?;
    Some(found)
}

/// Every theway copy on `PATH` with its identity, in `PATH` order, each physical file once, outside npm's
/// `node_modules/.bin` folders, on every platform.
pub(super) fn copies_on_path(
    dirs: &[PathBuf],
    ids: &mut Identities<'_>,
) -> Vec<(PathBuf, PathBuf)> {
    let mut seen = HashSet::new();
    let mut copies = Vec::new();
    for dir in dirs {
        if is_npm_bin(dir) {
            continue;
        }
        let Some(candidate) = copy_in(dir) else {
            continue;
        };
        let id = ids.of(&candidate);
        if seen.insert(id.clone()) {
            copies.push((candidate, id));
        }
    }
    copies
}

/// How to put `dir` on `PATH` when it is missing, and the warning when another theway comes first.
pub(super) fn check_path(
    ienv: &InstallEnv,
    dir: &Path,
    installed: &Path,
) -> (Option<String>, Option<String>) {
    let cwd = ienv.cwd.as_deref();
    let mut ids = Identities::new(cwd);
    let on_path = if WINDOWS {
        let want = ids.of(dir);
        ienv.path_dirs.iter().any(|d| ids.of(d) == want)
    } else {
        ienv.path_dirs.iter().any(|d| resolve_path(d, cwd) == dir)
    };
    let at = shown(dir);
    let hint = (!on_path).then(|| {
        if WINDOWS {
            format!("Add {at} to your PATH, e.g.: $env:Path = \"{at};$env:Path\"\n")
        } else {
            format!("Add {at} to your PATH, e.g.: export PATH=\"{at}:$PATH\"\n")
        }
    });
    let copies = copies_on_path(&ienv.path_dirs, &mut ids);
    let installed_id = ids.of(installed);
    let warning = copies
        .first()
        .filter(|(_, first)| *first != installed_id)
        .map(|(first, _)| {
            let all: Vec<String> = copies.iter().map(|(c, _)| shown(c)).collect();
            format!(
                "{} comes before {} on PATH, so the commands run it; theway copies on PATH: {}",
                shown(first),
                shown(installed),
                all.join(", ")
            )
        });
    (hint, warning)
}

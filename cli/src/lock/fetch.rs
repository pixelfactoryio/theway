//! The `git` processes that resolve a ref to its commit and write a commit into the cache. Each runs in a `.tmp-`
//! folder under `<home>/cache`, made before its first process and removed when the work is done or has failed; each
//! gets stdin null, `GIT_TERMINAL_PROMPT=0`, `GIT_LFS_SKIP_SMUDGE=1`, `submodule.recurse=false` and an empty hooks
//! folder as `core.hooksPath`, so it never prompts and no hook of the user runs. The user's git configuration is
//! otherwise in force: its credential helper and URL rewrites apply.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use super::cache::{cache_root, commit_dir};
use super::refs::RepoRef;
use crate::error::CliError;
use crate::io::{create_dir_all, read_text, remove_dir_all, rename, shown};

/// The variables that would point a `git` process at another repository, work tree or index than the ones it is
/// given: removed from every process.
const LOCATION_VARS: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
];

/// `n` random bytes as lowercase hex.
fn random_hex(n: usize) -> Result<String, CliError> {
    let mut bytes = vec![0u8; n];
    getrandom::fill(&mut bytes)
        .map_err(|e| CliError::Message(format!("cannot make a temporary folder name: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// `name=<path>` as one `-c` value.
fn config_value(name: &str, path: &Path) -> OsString {
    let mut value = OsString::from(name);
    value.push("=");
    value.push(path.as_os_str());
    value
}

/// `--<option>=<path>` as one argument.
fn path_option(option: &str, path: &Path) -> OsString {
    let mut value = OsString::from(format!("--{option}="));
    value.push(path.as_os_str());
    value
}

/// The non-empty lines of a process's stderr, as it printed them.
fn stderr_lines(out: &Output) -> Vec<String> {
    String::from_utf8_lossy(&out.stderr)
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// A `.tmp-` folder under `<home>/cache` with its empty hooks folder, where the `git` processes of one ref run;
/// removed with its contents when dropped.
pub struct Scratch {
    dir: PathBuf,
    hooks: PathBuf,
}

impl Scratch {
    /// Makes `<home>/cache/.tmp-<pid>-<random>` and its empty `hooks` folder.
    pub fn new(home: &Path) -> Result<Scratch, CliError> {
        let name = format!(".tmp-{}-{}", std::process::id(), random_hex(8)?);
        let dir = cache_root(home).join(name);
        let hooks = dir.join("hooks");
        let scratch = Scratch { dir, hooks };
        create_dir_all(&scratch.hooks)?;
        Ok(scratch)
    }

    /// Runs `git <args>` in the folder, its output collected; the error when `git` cannot be started.
    fn git(&self, args: &[&OsStr]) -> Result<Output, CliError> {
        let mut command = Command::new("git");
        command
            .arg("-c")
            .arg(config_value("core.hooksPath", &self.hooks))
            .args(["-c", "submodule.recurse=false"])
            .args(args)
            .current_dir(&self.dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LFS_SKIP_SMUDGE", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for var in LOCATION_VARS {
            command.env_remove(var);
        }
        command.output().map_err(|e| {
            CliError::Message(format!(
                "cannot run git: {e}; theway lock needs git on the PATH"
            ))
        })
    }

    /// The commit a tag or branch name resolves to: the peeled tag, else the tag, else the branch of that name.
    pub fn resolve(&self, repo: &RepoRef) -> Result<String, CliError> {
        let name = repo.reference();
        let tag = format!("refs/tags/{name}");
        let peeled = format!("refs/tags/{name}^{{}}");
        let branch = format!("refs/heads/{name}");
        let url = repo.url();
        let out = self.git(&[
            OsStr::new("ls-remote"),
            OsStr::new(&url),
            OsStr::new(&tag),
            OsStr::new(&peeled),
            OsStr::new(&branch),
        ])?;
        if !out.status.success() {
            return Err(CliError::Lines {
                errors: vec![format!("{}: cannot read {url}", repo.key())],
                details: stderr_lines(&out),
            });
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<(&str, &str)> = stdout
            .lines()
            .filter_map(|l| l.trim_end_matches('\r').split_once('\t'))
            .collect();
        let of = |want: &str| {
            lines
                .iter()
                .find(|(_, n)| *n == want)
                .map(|(sha, _)| sha.to_string())
        };
        of(&peeled)
            .or_else(|| of(&tag))
            .or_else(|| of(&branch))
            .ok_or_else(|| {
                CliError::Message(format!("{}: {url} has no tag or branch {name}", repo.key()))
            })
    }

    /// Writes the commit `sha` of `repo` into `<home>/cache/<owner>/<repo>/<sha>`: fetched by its SHA into a bare
    /// repository of the folder, checked to be `FETCH_HEAD`, checked out into a folder that holds no `.git`, then
    /// moved to its final path with one rename.
    pub fn write_commit(&self, home: &Path, repo: &RepoRef, sha: &str) -> Result<(), CliError> {
        let target = commit_dir(home, repo, sha);
        let git_dir = self.dir.join("git");
        let tree = self.dir.join("tree");
        let url = repo.url();
        let cannot_write = |details: Vec<String>| CliError::Lines {
            errors: vec![format!("{}: cannot write {}", repo.key(), shown(&target))],
            details,
        };
        let cannot_fetch = |details: Vec<String>| CliError::Lines {
            errors: vec![format!("{}: cannot fetch {sha} from {url}", repo.key())],
            details,
        };

        let init = self.git(&[
            OsStr::new("init"),
            OsStr::new("--bare"),
            OsStr::new("-q"),
            git_dir.as_os_str(),
        ])?;
        if !init.status.success() {
            return Err(cannot_write(stderr_lines(&init)));
        }
        let git_dir_option = path_option("git-dir", &git_dir);
        let fetch = self.git(&[
            &git_dir_option,
            OsStr::new("fetch"),
            OsStr::new("-q"),
            OsStr::new("--depth"),
            OsStr::new("1"),
            OsStr::new(&url),
            OsStr::new(sha),
        ])?;
        if !fetch.status.success() {
            return Err(cannot_fetch(stderr_lines(&fetch)));
        }
        let head = read_text(&git_dir.join("FETCH_HEAD")).unwrap_or_default();
        if head.split_whitespace().next() != Some(sha) {
            return Err(cannot_fetch(Vec::new()));
        }
        create_dir_all(&tree)?;
        let checkout = self.git(&[
            &git_dir_option,
            &path_option("work-tree", &tree),
            OsStr::new("-c"),
            OsStr::new("core.symlinks=false"),
            OsStr::new("-c"),
            OsStr::new("core.autocrlf=false"),
            OsStr::new("-c"),
            OsStr::new("core.longpaths=true"),
            OsStr::new("checkout"),
            OsStr::new("-q"),
            OsStr::new("-f"),
            OsStr::new("FETCH_HEAD"),
            OsStr::new("--"),
            OsStr::new("."),
        ])?;
        if !checkout.status.success() {
            return Err(cannot_write(stderr_lines(&checkout)));
        }
        if let Some(parent) = target.parent() {
            create_dir_all(parent)?;
        }
        rename(&tree, &target)?;
        Ok(())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = remove_dir_all(&self.dir);
    }
}

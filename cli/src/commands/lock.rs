//! `theway lock`: lock a repository's ref to a commit and fetch the commit into the cache, or to a local folder with
//! `--path`; restore a locked commit the cache lost, move an entry with `--update`, or list the entries. Every form but
//! the bare listing holds the lock of the home from before it reads `lock.yaml` until it returns.

use std::path::Path;

use crate::error::CliError;
use crate::io::{Env, is_dir, resolve_path, shown};
use crate::lock::cache::{commit_dir, compare, is_cached, remove_commit};
use crate::lock::fetch::Scratch;
use crate::lock::file::{Lock, Pin, read_lock, write_lock};
use crate::lock::guard::HomeLock;
use crate::lock::plain::{commit_of, ensure_cached, fetch, lock_plain};
use crate::lock::refs::{RepoRef, invalid_repository};
use crate::output::{print, warning};

/// Every argument parsed against the `<owner>/<repo>@<ref>` grammar; the error of the first one off it.
pub fn parse_refs(args: &[String]) -> Result<Vec<RepoRef>, CliError> {
    args.iter()
        .map(|a| RepoRef::parse(a).ok_or_else(|| CliError::Message(invalid_repository(a))))
        .collect()
}

/// The entries as `theway lock` lists them: `{key}  {sha}  cached` or `missing`, `{key}  {dir}  folder` or
/// `missing`, or the line of an empty lock.
fn listing(home: &Path, lock: &Lock) -> String {
    if lock.is_empty() {
        return "No repository is locked.\n".to_string();
    }
    lock.entries()
        .map(|e| {
            let (pinned, state) = match &e.pin {
                Pin::Sha(sha) if is_cached(home, &e.repo, sha) => (sha.clone(), "cached"),
                Pin::Sha(sha) => (sha.clone(), "missing"),
                Pin::Path(dir) if is_dir(dir) => (shown(dir), "folder"),
                Pin::Path(dir) => (shown(dir), "missing"),
            };
            format!("{}  {pinned}  {state}\n", e.repo.key())
        })
        .collect()
}

/// The line of an entry that holds a folder, `{key}: uses {dir}`.
fn uses_line(repo: &RepoRef, dir: &Path) -> String {
    format!("{}: uses {}\n", repo.key(), shown(dir))
}

/// The lines under `{key}: {old} -> {new}`: the files that differ from the old commit's folder to the new one's.
fn file_list(home: &Path, repo: &RepoRef, old: &str, new: &str) -> Result<String, CliError> {
    if !is_cached(home, repo, old) {
        return Ok(format!("  no file list: {old} is not in the cache\n"));
    }
    let changes = compare(&commit_dir(home, repo, old), &commit_dir(home, repo, new))?;
    if changes.is_empty() {
        return Ok("  no file changed\n".to_string());
    }
    Ok(changes
        .iter()
        .map(|(change, path)| format!("  {:<8} {path}\n", change.word()))
        .collect())
}

/// Locks one ref, as the table of `theway lock` says, and returns its output; `lock` was read under `held`, and the
/// lock file is written when the entry changed.
fn lock_one(
    home: &Path,
    held: &HomeLock,
    lock: &mut Lock,
    repo: &RepoRef,
    update: bool,
) -> Result<String, CliError> {
    let key = repo.key();
    let old = match lock.get(&key).map(|e| e.pin.clone()) {
        Some(Pin::Path(dir)) if update => {
            // The folder gives way to the commit the ref names; there is no old commit to list files against.
            let sha = fetch(home, held, repo)?;
            lock.insert(repo.clone(), Pin::Sha(sha.clone()));
            write_lock(home, held, lock)?;
            return Ok(format!("{key}: {} -> {sha}\n", shown(&dir)));
        }
        Some(Pin::Sha(old)) if update => old,
        _ => {
            return Ok(format!(
                "{}\n",
                lock_plain(home, held, lock, repo)?.line(&key)
            ));
        }
    };
    let new = {
        let scratch = Scratch::new(home, held)?;
        let new = commit_of(&scratch, repo)?;
        if new == old {
            if is_cached(home, repo, &old) {
                return Ok(format!("{key}: already at {old}\n"));
            }
            scratch.write_commit(home, repo, &old)?;
            return Ok(format!("{key}: restored {old}\n"));
        }
        ensure_cached(&scratch, home, repo, &new)?;
        new
    };
    let files = file_list(home, repo, &old, &new)?;
    lock.insert(repo.clone(), Pin::Sha(new.clone()));
    write_lock(home, held, lock)?;
    if !lock.names_commit(repo, &old) {
        remove_commit(home, held, repo, &old)?;
    }
    Ok(format!("{key}: {old} -> {new}\n{files}"))
}

/// Locks `repo` to the folder `dir`, an absolute path, replacing what its entry held, and returns its line; the
/// commit it held loses its cache folder when no other entry names it. Nothing is fetched and `git` is not run. The
/// lock of the home is taken before `lock.yaml` is read, `warn` getting its waiting line, and held until it returns.
fn lock_folder(
    home: &Path,
    repo: &RepoRef,
    dir: &Path,
    warn: &mut dyn FnMut(&str),
) -> Result<String, CliError> {
    if !is_dir(dir) {
        return Err(CliError::Message(format!("{} is not a folder", shown(dir))));
    }
    let held = HomeLock::acquire(home, warn)?;
    let mut lock = read_lock(home)?;
    let old = lock.get(&repo.key()).map(|e| e.pin.clone());
    lock.insert(repo.clone(), Pin::Path(dir.to_path_buf()));
    write_lock(home, &held, &lock)?;
    if let Some(Pin::Sha(sha)) = old
        && !lock.names_commit(repo, &sha)
    {
        remove_commit(home, &held, repo, &sha)?;
    }
    Ok(uses_line(repo, dir))
}

/// `theway lock <owner>/<repo>@<ref> --path <dir>`: exactly one ref and no `--update`; `dir` made absolute against
/// the current directory.
fn lock_path(env: &Env, args: &[String], dir: &str, update: bool) -> Result<(), CliError> {
    if update {
        return Err(CliError::Message(
            "--path and --update are refused together".to_string(),
        ));
    }
    let [arg] = args else {
        return Err(CliError::Message(
            "--path takes exactly one <owner>/<repo>@<ref>".to_string(),
        ));
    };
    let repo = parse_refs(std::slice::from_ref(arg))?.remove(0);
    let dir = resolve_path(Path::new(dir), Some(env.cwd()?));
    print(&lock_folder(env.home.as_path(), &repo, &dir, &mut warning)?);
    Ok(())
}

/// `theway lock [--update] [<owner>/<repo>@<ref>...]`: every argument checked first, then each ref handled in order,
/// its line printed once it is done; the first failure stops the command, and what was done before it stays. With
/// no ref, lists the entries, or with `--update` updates every entry that holds a commit in key order, an entry that
/// holds a folder left as it is. With `--path <dir>`, locks its one ref to the folder.
pub fn cmd_lock(
    env: &Env,
    update: bool,
    path: Option<&str>,
    args: &[String],
) -> Result<(), CliError> {
    if let Some(dir) = path {
        return lock_path(env, args, dir, update);
    }
    let refs = parse_refs(args)?;
    let home = env.home.as_path();
    if refs.is_empty() && !update {
        print(&listing(home, &read_lock(home)?));
        return Ok(());
    }
    let held = HomeLock::acquire(home, &mut warning)?;
    let mut lock = read_lock(home)?;
    if refs.is_empty() && lock.is_empty() {
        print(&listing(home, &lock));
        return Ok(());
    }
    if !refs.is_empty() {
        for repo in &refs {
            print(&lock_one(home, &held, &mut lock, repo, update)?);
        }
        return Ok(());
    }
    let entries: Vec<(RepoRef, Pin)> = lock
        .entries()
        .map(|e| (e.repo.clone(), e.pin.clone()))
        .collect();
    for (repo, pin) in &entries {
        match pin {
            Pin::Path(dir) => print(&uses_line(repo, dir)),
            Pin::Sha(_) => print(&lock_one(home, &held, &mut lock, repo, true)?),
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

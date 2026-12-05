//! `theway lock`: lock a repository's ref to a commit and fetch the commit into the cache, restore a locked commit
//! the cache lost, move an entry with `--update`, or list the entries.

use std::path::Path;

use crate::error::CliError;
use crate::io::Env;
use crate::lock::cache::{commit_dir, compare, is_cached, remove_commit};
use crate::lock::fetch::Scratch;
use crate::lock::file::{Lock, read_lock, write_lock};
use crate::lock::refs::{RepoRef, invalid_repository};
use crate::output::print;

/// Every argument parsed against the `<owner>/<repo>@<ref>` grammar; the error of the first one off it.
pub fn parse_refs(args: &[String]) -> Result<Vec<RepoRef>, CliError> {
    args.iter()
        .map(|a| RepoRef::parse(a).ok_or_else(|| CliError::Message(invalid_repository(a))))
        .collect()
}

/// The entries as `theway lock` lists them: `{key}  {sha}  cached` or `missing`, or the line of an empty lock.
fn listing(home: &Path, lock: &Lock) -> String {
    if lock.is_empty() {
        return "No repository is locked.\n".to_string();
    }
    lock.entries()
        .map(|e| {
            let state = if is_cached(home, &e.repo, &e.sha) {
                "cached"
            } else {
                "missing"
            };
            format!("{}  {}  {state}\n", e.repo.key(), e.sha)
        })
        .collect()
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

/// The commit a ref names: the ref itself when it is a SHA, else what it resolves to.
fn commit_of(scratch: &Scratch, repo: &RepoRef) -> Result<String, CliError> {
    match repo.sha() {
        Some(sha) => Ok(sha.to_string()),
        None => scratch.resolve(repo),
    }
}

/// Writes the commit into the cache unless its folder exists.
fn ensure_cached(
    scratch: &Scratch,
    home: &Path,
    repo: &RepoRef,
    sha: &str,
) -> Result<(), CliError> {
    if is_cached(home, repo, sha) {
        return Ok(());
    }
    scratch.write_commit(home, repo, sha)
}

/// Locks one ref, as the table of `theway lock` says, and returns its output; the lock file is written when the
/// entry changed.
fn lock_one(
    home: &Path,
    lock: &mut Lock,
    repo: &RepoRef,
    update: bool,
) -> Result<String, CliError> {
    let key = repo.key();
    let Some(old) = lock.get(&key).map(|e| e.sha.clone()) else {
        let sha = {
            let scratch = Scratch::new(home)?;
            let sha = commit_of(&scratch, repo)?;
            ensure_cached(&scratch, home, repo, &sha)?;
            sha
        };
        lock.insert(repo.clone(), sha.clone());
        write_lock(home, lock)?;
        return Ok(format!("{key}: locked to {sha}\n"));
    };
    if !update {
        if is_cached(home, repo, &old) {
            return Ok(format!("{key}: already locked to {old}\n"));
        }
        Scratch::new(home)?.write_commit(home, repo, &old)?;
        return Ok(format!("{key}: restored {old}\n"));
    }
    let new = {
        let scratch = Scratch::new(home)?;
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
    lock.insert(repo.clone(), new.clone());
    write_lock(home, lock)?;
    if !lock.names_commit(repo, &old) {
        remove_commit(home, repo, &old)?;
    }
    Ok(format!("{key}: {old} -> {new}\n{files}"))
}

/// `theway lock [--update] [<owner>/<repo>@<ref>...]`: every argument checked first, then each ref handled in order,
/// its line printed once it is done; the first failure stops the command, and what was done before it stays. With
/// no ref, lists the entries, or with `--update` updates every entry in key order.
pub fn cmd_lock(env: &Env, update: bool, args: &[String]) -> Result<(), CliError> {
    let refs = parse_refs(args)?;
    let home = env.home.as_path();
    let mut lock = read_lock(home)?;
    if refs.is_empty() && (!update || lock.is_empty()) {
        print(&listing(home, &lock));
        return Ok(());
    }
    let refs = if refs.is_empty() {
        lock.entries().map(|e| e.repo.clone()).collect()
    } else {
        refs
    };
    for repo in &refs {
        print(&lock_one(home, &mut lock, repo, update)?);
    }
    Ok(())
}

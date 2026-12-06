//! `theway lock` on entries that hold a folder: the cases that run no `git`.

use std::fs;

use super::{listing, lock_folder, lock_one};
use crate::error::CliError;
use crate::io::shown;
use crate::lock::cache::commit_dir;
use crate::lock::file::{Lock, Pin, read_lock, write_lock};
use crate::lock::refs::RepoRef;

const A: &str = "41d0a7c9e25b8f1364a0d7e9b2c5f8a1d3e6b790";

fn r(key: &str) -> RepoRef {
    RepoRef::parse(key).unwrap()
}

#[test]
fn lock_folder_writes_the_entry_for_a_repository_that_exists_nowhere() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let line = lock_folder(home.path(), &r("acme/tools@v1"), dir.path()).unwrap();
    assert_eq!(line, format!("acme/tools@v1: uses {}\n", shown(dir.path())));
    let lock = read_lock(home.path()).unwrap();
    assert_eq!(
        lock.get("acme/tools@v1").map(|e| e.pin.clone()),
        Some(Pin::Path(dir.path().to_path_buf()))
    );
    // No cache, no scratch folder: nothing was fetched.
    assert!(!home.path().join("cache").exists());
}

#[test]
fn lock_folder_refuses_what_is_not_a_folder_and_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("file");
    fs::write(&file, "x").unwrap();
    for dir in [file.clone(), home.path().join("absent")] {
        match lock_folder(home.path(), &r("acme/tools@v1"), &dir) {
            Err(CliError::Message(m)) => assert_eq!(m, format!("{} is not a folder", shown(&dir))),
            other => panic!("{other:?}"),
        }
    }
    assert!(!home.path().join("lock.yaml").exists());
}

#[test]
fn lock_folder_removes_the_replaced_commit_unless_another_entry_names_it() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut lock = Lock::default();
    lock.insert(r("acme/tools@v1"), Pin::Sha(A.to_string()));
    lock.insert(r("ACME/Tools@pin"), Pin::Sha(A.to_string()));
    write_lock(home.path(), &lock).unwrap();
    // Each key's cache folder is spelt as the key: two folders on a case-sensitive file system, one otherwise.
    let kept = commit_dir(home.path(), &r("acme/tools@v1"), A);
    let replaced = commit_dir(home.path(), &r("ACME/Tools@pin"), A);
    for cached in [&kept, &replaced] {
        fs::create_dir_all(cached.join("prompts")).unwrap();
    }
    lock_folder(home.path(), &r("acme/tools@v1"), dir.path()).unwrap();
    assert!(kept.exists() && replaced.exists());
    lock_folder(home.path(), &r("ACME/Tools@pin"), dir.path()).unwrap();
    assert!(!replaced.exists());
    assert!(!home.path().join("cache").join("ACME").exists());
    // The folder itself is never touched.
    assert!(dir.path().exists());
}

#[test]
fn a_folder_entry_without_update_does_nothing_and_says_so() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut lock = Lock::default();
    lock.insert(r("acme/tools@v1"), Pin::Path(dir.path().to_path_buf()));
    write_lock(home.path(), &lock).unwrap();
    let before = fs::read_to_string(home.path().join("lock.yaml")).unwrap();
    let line = lock_one(home.path(), &mut lock, &r("acme/tools@v1"), false).unwrap();
    assert_eq!(line, format!("acme/tools@v1: uses {}\n", shown(dir.path())));
    assert_eq!(
        fs::read_to_string(home.path().join("lock.yaml")).unwrap(),
        before
    );
    assert!(!home.path().join("cache").exists());
}

#[test]
fn the_listing_marks_a_folder_entry_folder_or_missing() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let gone = home.path().join("gone");
    let mut lock = Lock::default();
    lock.insert(r("acme/a@v1"), Pin::Path(dir.path().to_path_buf()));
    lock.insert(r("acme/b@v1"), Pin::Path(gone.clone()));
    lock.insert(r("acme/c@v1"), Pin::Sha(A.to_string()));
    assert_eq!(
        listing(home.path(), &lock),
        format!(
            "acme/a@v1  {}  folder\nacme/b@v1  {}  missing\nacme/c@v1  {A}  missing\n",
            shown(dir.path()),
            shown(&gone)
        )
    );
}

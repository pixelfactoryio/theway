//! `theway lock` on entries that hold a folder: the cases that run no `git`.

use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::{listing, lock_folder, lock_one};
use crate::error::CliError;
use crate::io::shown;
use crate::lock::cache::commit_dir;
use crate::lock::file::{Lock, Pin, read_lock, write_lock};
use crate::lock::guard::HomeLock;
use crate::lock::refs::RepoRef;

const A: &str = "41d0a7c9e25b8f1364a0d7e9b2c5f8a1d3e6b790";

fn r(key: &str) -> RepoRef {
    RepoRef::parse(key).unwrap()
}

/// The names under `<home>/cache`, sorted.
fn cache_names(home: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(home.join("cache"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Writes `lock` as `<home>/lock.yaml`, under the lock of the home taken and released.
fn write(home: &Path, lock: &Lock) {
    let held = HomeLock::acquire(home, &mut |_| {}).unwrap();
    write_lock(home, &held, lock).unwrap();
}

#[test]
fn lock_folder_writes_the_entry_for_a_repository_that_exists_nowhere() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let line = lock_folder(home.path(), &r("acme/tools@v1"), dir.path(), &mut |_| {}).unwrap();
    assert_eq!(line, format!("acme/tools@v1: uses {}\n", shown(dir.path())));
    let lock = read_lock(home.path()).unwrap();
    assert_eq!(
        lock.get("acme/tools@v1").map(|e| e.pin.clone()),
        Some(Pin::Path(dir.path().to_path_buf()))
    );
    // Nothing in the cache but its lock file, no scratch folder: nothing was fetched.
    assert_eq!(cache_names(home.path()), [".lock"]);
}

#[test]
fn lock_folder_refuses_what_is_not_a_folder_and_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("file");
    fs::write(&file, "x").unwrap();
    for dir in [file.clone(), home.path().join("absent")] {
        match lock_folder(home.path(), &r("acme/tools@v1"), &dir, &mut |_| {}) {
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
    write(home.path(), &lock);
    // Both keys share the one cache folder, named in lower case.
    let cached = commit_dir(home.path(), &r("ACME/Tools@pin"), A);
    fs::create_dir_all(cached.join("prompts")).unwrap();
    lock_folder(home.path(), &r("acme/tools@v1"), dir.path(), &mut |_| {}).unwrap();
    assert!(cached.exists());
    lock_folder(home.path(), &r("ACME/Tools@pin"), dir.path(), &mut |_| {}).unwrap();
    assert!(!cached.exists());
    assert_eq!(cache_names(home.path()), [".lock"]);
    // The folder itself is never touched.
    assert!(dir.path().exists());
}

#[test]
fn a_folder_entry_without_update_does_nothing_and_says_so() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut lock = Lock::default();
    lock.insert(r("acme/tools@v1"), Pin::Path(dir.path().to_path_buf()));
    let held = HomeLock::acquire(home.path(), &mut |_| {}).unwrap();
    write_lock(home.path(), &held, &lock).unwrap();
    let before = fs::read_to_string(home.path().join("lock.yaml")).unwrap();
    let line = lock_one(home.path(), &held, &mut lock, &r("acme/tools@v1"), false).unwrap();
    assert_eq!(line, format!("acme/tools@v1: uses {}\n", shown(dir.path())));
    assert_eq!(
        fs::read_to_string(home.path().join("lock.yaml")).unwrap(),
        before
    );
    assert_eq!(cache_names(home.path()), [".lock"]);
}

#[test]
fn lock_folder_waits_for_the_holder_and_keeps_the_entry_it_wrote() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let held = HomeLock::acquire(home.path(), &mut |_| {}).unwrap();
    let (warned, warnings) = mpsc::channel::<String>();
    let (path, folder) = (home.path().to_path_buf(), dir.path().to_path_buf());
    let other = thread::spawn(move || {
        lock_folder(&path, &r("acme/tools@v1"), &folder, &mut |w| {
            warned.send(w.to_string()).unwrap();
        })
        .unwrap()
    });
    // The thread waits for the lock before it reads lock.yaml.
    warnings.recv_timeout(Duration::from_secs(10)).unwrap();
    let mut lock = read_lock(home.path()).unwrap();
    lock.insert(r("acme/other@v1"), Pin::Sha(A.to_string()));
    write_lock(home.path(), &held, &lock).unwrap();
    drop(held);
    other.join().unwrap();
    let keys: Vec<String> = read_lock(home.path())
        .unwrap()
        .entries()
        .map(|e| e.repo.key())
        .collect();
    assert_eq!(keys, ["acme/other@v1", "acme/tools@v1"]);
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

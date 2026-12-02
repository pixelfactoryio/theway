//! `folder_of`: its cache of found folders, and a drive key on Windows.

use std::fs;
use std::path::PathBuf;

use crate::dashboard::projects::{FOUND, folder_of};
use crate::ids::ProjectKey;

/// A fresh physical temporary folder; kept alive by the returned guard.
fn base() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    (temp, base)
}

/// The key of a folder's path.
fn key_of(folder: &std::path::Path) -> ProjectKey {
    ProjectKey::from_root(&folder.to_string_lossy()).unwrap()
}

fn kept(key: &ProjectKey) -> Option<PathBuf> {
    FOUND.lock().unwrap().get(key).cloned()
}

#[test]
fn a_found_folder_is_kept_and_used_again_while_it_is_a_folder() {
    let (_temp, base) = base();
    let folder = base.join("my.repo");
    fs::create_dir(&folder).unwrap();
    let key = key_of(&folder);
    assert_eq!(folder_of(&key), Some(folder.clone()));
    assert_eq!(kept(&key), Some(folder.clone()));
    // A hit: the kept folder is answered, even when another folder of the same key now exists beside it.
    fs::create_dir(base.join("my-repo")).unwrap();
    assert_eq!(folder_of(&key), Some(folder));
}

#[test]
fn a_kept_folder_that_is_gone_is_dropped_and_the_walk_runs_again() {
    let (_temp, base) = base();
    let first = base.join("my.repo");
    fs::create_dir(&first).unwrap();
    let key = key_of(&first);
    assert_eq!(folder_of(&key), Some(first.clone()));
    fs::remove_dir(&first).unwrap();
    let second = base.join("my_repo");
    fs::create_dir(&second).unwrap();
    assert_eq!(folder_of(&key), Some(second.clone()));
    assert_eq!(kept(&key), Some(second.clone()));
    fs::remove_dir(&second).unwrap();
    assert_eq!(folder_of(&key), None);
    assert_eq!(kept(&key), None);
}

#[test]
fn a_folder_not_found_is_not_kept_and_is_found_once_it_exists() {
    let (_temp, base) = base();
    let folder = base.join("later");
    let key = key_of(&folder);
    assert_eq!(folder_of(&key), None);
    assert_eq!(kept(&key), None);
    fs::create_dir(&folder).unwrap();
    assert_eq!(folder_of(&key), Some(folder));
}

#[cfg(windows)]
#[test]
fn folder_of_finds_a_folder_from_its_drive_key_alone() {
    let (_temp, base) = base();
    let folder = base.join("my.repo");
    fs::create_dir(&folder).unwrap();
    assert_eq!(folder_of(&key_of(&folder)), Some(folder));
}

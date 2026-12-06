//! Locking a ref with no option: the cases that run no `git`.

use std::fs;
use std::path::PathBuf;

use super::{Plain, lock_plain};
use crate::io::shown;
use crate::lock::cache::commit_dir;
use crate::lock::file::{Lock, Pin};
use crate::lock::guard::HomeLock;
use crate::lock::refs::RepoRef;

const A: &str = "41d0a7c9e25b8f1364a0d7e9b2c5f8a1d3e6b790";

fn r(key: &str) -> RepoRef {
    RepoRef::parse(key).unwrap()
}

#[test]
fn a_ref_locked_to_a_cached_commit_or_to_a_folder_is_left_as_it_is() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (tools, local) = (r("acme/tools@v1"), r("acme/local@main"));
    fs::create_dir_all(commit_dir(home.path(), &tools, A)).unwrap();
    let mut lock = Lock::default();
    lock.insert(tools.clone(), Pin::Sha(A.to_string()));
    lock.insert(local.clone(), Pin::Path(dir.path().to_path_buf()));
    let before = lock.clone();
    let held = HomeLock::acquire(home.path(), &mut |_| {}).unwrap();
    assert_eq!(
        lock_plain(home.path(), &held, &mut lock, &tools).unwrap(),
        Plain::Already(A.to_string())
    );
    assert_eq!(
        lock_plain(home.path(), &held, &mut lock, &local).unwrap(),
        Plain::Folder(dir.path().to_path_buf())
    );
    assert_eq!(lock, before);
    // Nothing was written: no lock file, and no scratch folder beside the commit.
    assert!(!home.path().join("lock.yaml").exists());
    let mut cache: Vec<_> = fs::read_dir(home.path().join("cache"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    cache.sort();
    assert_eq!(cache, [".lock", "acme"]);
}

#[test]
fn each_outcome_has_the_line_theway_lock_prints() {
    let dir = PathBuf::from("/srv/tools");
    let lines = [
        Plain::Locked(A.to_string()),
        Plain::Restored(A.to_string()),
        Plain::Already(A.to_string()),
        Plain::Folder(dir.clone()),
    ]
    .map(|p| p.line("acme/tools@v1"));
    assert_eq!(
        lines,
        [
            format!("acme/tools@v1: locked to {A}"),
            format!("acme/tools@v1: restored {A}"),
            format!("acme/tools@v1: already locked to {A}"),
            format!("acme/tools@v1: uses {}", shown(&dir)),
        ]
    );
}

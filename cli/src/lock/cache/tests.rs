//! The cache folders and the comparison of two commits.

use std::fs;

use super::{FileChange, commit_dir, compare, is_cached, remove_commit};
use crate::lock::guard::HomeLock;
use crate::lock::refs::RepoRef;

#[test]
fn compare_lists_added_changed_and_removed_files_sorted() {
    let root = tempfile::tempdir().unwrap();
    let (old, new) = (root.path().join("old"), root.path().join("new"));
    for (dir, files) in [
        (
            &old,
            &[
                ("a.md", "1"),
                ("p/same.md", "s"),
                ("p/z.md", "z"),
                ("gone.md", "g"),
            ][..],
        ),
        (
            &new,
            &[
                ("a.md", "2"),
                ("p/same.md", "s"),
                ("p/z.md", "y"),
                ("p/new.md", "n"),
                ("b.md", "b"),
            ][..],
        ),
    ] {
        for (path, text) in files {
            let file = dir.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
    }
    assert_eq!(
        compare(&old, &new).unwrap(),
        vec![
            (FileChange::Added, "b.md".to_string()),
            (FileChange::Added, "p/new.md".to_string()),
            (FileChange::Changed, "a.md".to_string()),
            (FileChange::Changed, "p/z.md".to_string()),
            (FileChange::Removed, "gone.md".to_string()),
        ]
    );
    assert_eq!(compare(&old, &old).unwrap(), vec![]);
}

#[test]
fn remove_commit_removes_the_folder_and_its_empty_parents() {
    let home = tempfile::tempdir().unwrap();
    let r = RepoRef::parse("acme/tools@v1").unwrap();
    let (a, b) = ("a".repeat(40), "b".repeat(40));
    for sha in [&a, &b] {
        fs::create_dir_all(commit_dir(home.path(), &r, sha).join("x")).unwrap();
    }
    assert!(is_cached(home.path(), &r, &a));
    let held = HomeLock::acquire(home.path(), &mut |_| {}).unwrap();
    remove_commit(home.path(), &held, &r, &a).unwrap();
    assert!(!is_cached(home.path(), &r, &a));
    assert!(is_cached(home.path(), &r, &b));
    remove_commit(home.path(), &held, &r, &b).unwrap();
    assert!(!home.path().join("cache").join("acme").exists());
    // Nothing is left but the lock file: the folder was moved to a `.tmp-` name, then deleted.
    let left: Vec<_> = fs::read_dir(home.path().join("cache"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, [".lock"]);
}

#[test]
fn a_commit_folder_is_named_in_lower_case() {
    let home = tempfile::tempdir().unwrap();
    let sha = "a".repeat(40);
    let dir = commit_dir(home.path(), &RepoRef::parse("ACME/Tools@v1").unwrap(), &sha);
    assert_eq!(
        dir,
        home.path()
            .join("cache")
            .join("acme")
            .join("tools")
            .join(&sha)
    );
    assert_eq!(
        dir,
        commit_dir(home.path(), &RepoRef::parse("acme/tools@v2").unwrap(), &sha)
    );
}

#[test]
fn sweep_removes_the_tmp_folders_under_a_held_lock_only() {
    let home = tempfile::tempdir().unwrap();
    let cache = home.path().join("cache");
    let held = HomeLock::acquire(home.path(), &mut |_| {}).unwrap();
    for name in [".tmp-1-aa", ".tmp-2-bb", "acme"] {
        fs::create_dir_all(cache.join(name).join("x")).unwrap();
    }
    fs::write(cache.join(".tmp-file"), "f").unwrap();
    super::sweep(home.path(), &held);
    let mut left: Vec<_> = fs::read_dir(&cache)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, [".lock", ".tmp-file", "acme"]);
}

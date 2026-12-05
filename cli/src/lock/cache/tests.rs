//! The cache folders and the comparison of two commits.

use std::fs;

use super::{FileChange, commit_dir, compare, is_cached, remove_commit};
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
    remove_commit(home.path(), &r, &a).unwrap();
    assert!(!is_cached(home.path(), &r, &a));
    assert!(is_cached(home.path(), &r, &b));
    remove_commit(home.path(), &r, &b).unwrap();
    assert!(!home.path().join("cache").join("acme").exists());
    assert!(home.path().join("cache").exists());
}

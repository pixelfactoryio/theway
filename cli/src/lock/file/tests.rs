//! `<home>/lock.yaml`: its check, every error line, its text and its read.

use super::{Lock, check_lock, lock_text, read_lock, write_lock};
use crate::error::CliError;
use crate::lock::refs::RepoRef;

const A: &str = "41d0a7c9e25b8f1364a0d7e9b2c5f8a1d3e6b790";
const B: &str = "0123456789abcdef0123456789abcdef01234567";

fn lines(text: &str) -> Vec<String> {
    check_lock(text).unwrap_err()
}

#[test]
fn a_valid_lock_is_read() {
    let lock = check_lock(&format!(
        "version: theway.lock/v1beta1\nrepositories:\n  acme/tools@v2:\n    sha: {A}\n  b/c@main:\n    sha: \"{B}\"\n"
    ))
    .unwrap();
    let keys: Vec<(String, String)> = lock
        .entries()
        .map(|e| (e.repo.key(), e.sha.clone()))
        .collect();
    assert_eq!(
        keys,
        vec![
            ("acme/tools@v2".to_string(), A.to_string()),
            ("b/c@main".to_string(), B.to_string())
        ]
    );
    assert!(
        check_lock("version: theway.lock/v1beta1\nrepositories: {}\n")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn invalid_yaml_is_one_line() {
    assert_eq!(
        lines("version: [\n"),
        vec![
            "lock.yaml: invalid YAML: while parsing a node, did not find expected node content at line 2, column 1"
                .to_string()
        ]
    );
}

#[test]
fn every_root_line() {
    assert_eq!(
        lines("version: theway.lock/v1\nother: 1\nrepositories: []\n"),
        vec![
            "lock.yaml: version: must be theway.lock/v1beta1",
            "lock.yaml: other: unknown key",
            "lock.yaml: repositories: must be a map of <owner>/<repo>@<ref> to its commit",
        ]
    );
    assert_eq!(
        lines(""),
        vec![
            "lock.yaml: version: must be theway.lock/v1beta1",
            "lock.yaml: repositories: must be a map of <owner>/<repo>@<ref> to its commit",
        ]
    );
    assert_eq!(
        lines("repositories:\n"),
        vec![
            "lock.yaml: version: must be theway.lock/v1beta1",
            "lock.yaml: repositories: must be a map of <owner>/<repo>@<ref> to its commit",
        ]
    );
}

#[test]
fn every_entry_line() {
    let text = format!(
        "version: theway.lock/v1beta1\nrepositories:\n  acme:\n    sha: {A}\n  a/b@x: {A}\n  a/c@x: {{}}\n  a/d@x:\n    sha: {A}\n    path: x\n  a/e@x:\n    sha: {}\n  a/f@x:\n    sha: 12\n  -a/g@x: 1\n",
        A.to_uppercase()
    );
    assert_eq!(
        lines(&text),
        vec![
            "lock.yaml: repositories.acme: must be <owner>/<repo>@<ref>",
            "lock.yaml: repositories.a/b@x: needs sha",
            "lock.yaml: repositories.a/c@x: needs sha",
            "lock.yaml: repositories.a/d@x: unknown key path",
            "lock.yaml: repositories.a/e@x.sha: must be a full commit SHA (40 lowercase hexadecimal digits)",
            "lock.yaml: repositories.a/f@x.sha: must be a full commit SHA (40 lowercase hexadecimal digits)",
            "lock.yaml: repositories.-a/g@x: must be <owner>/<repo>@<ref>",
            "lock.yaml: repositories.-a/g@x: needs sha",
        ]
    );
}

#[test]
fn the_text_is_sorted_by_key_and_reads_back() {
    let mut lock = Lock::default();
    lock.insert(RepoRef::parse("b/c@main").unwrap(), B.to_string());
    lock.insert(RepoRef::parse("acme/tools@v2").unwrap(), A.to_string());
    let digits = "0123456789012345678901234567890123456789";
    lock.insert(RepoRef::parse("a/z@1").unwrap(), digits.to_string());
    let text = lock_text(&lock);
    assert_eq!(
        text,
        format!(
            "version: theway.lock/v1beta1\nrepositories:\n  a/z@1:\n    sha: \"{digits}\"\n  acme/tools@v2:\n    sha: {A}\n  b/c@main:\n    sha: {B}\n"
        )
    );
    assert_eq!(check_lock(&text).unwrap(), lock);
    assert_eq!(
        lock_text(&Lock::default()),
        "version: theway.lock/v1beta1\nrepositories: {}\n"
    );
    assert_eq!(
        check_lock(&lock_text(&Lock::default())).unwrap(),
        Lock::default()
    );
}

#[test]
fn names_commit_compares_owner_and_repo_ignoring_case() {
    let mut lock = Lock::default();
    lock.insert(RepoRef::parse("Acme/Tools@v1").unwrap(), A.to_string());
    let r = RepoRef::parse("acme/tools@v2").unwrap();
    assert!(lock.names_commit(&r, A));
    assert!(!lock.names_commit(&r, B));
    assert!(!lock.names_commit(&RepoRef::parse("acme/other@v1").unwrap(), A));
}

#[test]
fn read_lock_reads_the_home() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(read_lock(home.path()).unwrap(), Lock::default());
    let mut lock = Lock::default();
    lock.insert(RepoRef::parse("acme/tools@v2").unwrap(), A.to_string());
    write_lock(home.path(), &lock).unwrap();
    assert_eq!(read_lock(home.path()).unwrap(), lock);
    std::fs::write(home.path().join("lock.yaml"), "x: 1\n").unwrap();
    match read_lock(home.path()) {
        Err(CliError::Lines { errors, details }) => {
            assert_eq!(errors.len(), 3);
            assert!(details.is_empty());
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_lock_that_cannot_be_read_is_one_line() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("lock.yaml")).unwrap();
    let e = read_lock(home.path()).unwrap_err().to_string();
    assert!(e.starts_with("lock.yaml: cannot be read: "), "{e}");
}

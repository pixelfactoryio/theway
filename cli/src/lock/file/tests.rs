//! `<home>/lock.yaml`: its check, every error line, its text and its read.

use super::{Lock, Pin, check_lock, lock_text, read_lock, write_lock};
use crate::error::CliError;
use crate::lock::guard::HomeLock;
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
    let keys: Vec<(String, Pin)> = lock
        .entries()
        .map(|e| (e.repo.key(), e.pin.clone()))
        .collect();
    assert_eq!(
        keys,
        vec![
            ("acme/tools@v2".to_string(), Pin::Sha(A.to_string())),
            ("b/c@main".to_string(), Pin::Sha(B.to_string()))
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
            "lock.yaml: repositories.a/b@x: needs sha or path",
            "lock.yaml: repositories.a/c@x: needs sha or path",
            "lock.yaml: repositories.a/d@x: sha and path are refused together",
            "lock.yaml: repositories.a/d@x.path: must be an absolute path",
            "lock.yaml: repositories.a/e@x.sha: must be a full commit SHA (40 lowercase hexadecimal digits)",
            "lock.yaml: repositories.a/f@x.sha: must be a full commit SHA (40 lowercase hexadecimal digits)",
            "lock.yaml: repositories.-a/g@x: must be <owner>/<repo>@<ref>",
            "lock.yaml: repositories.-a/g@x: needs sha or path",
        ]
    );
}

#[test]
fn a_sha_ref_locked_to_another_sha_is_an_error() {
    let entry = |sha: &str| {
        format!("version: theway.lock/v1beta1\nrepositories:\n  acme/other@{A}:\n    sha: {sha}\n")
    };
    assert_eq!(
        lines(&format!("{}  b/c@main:\n    sha: x\n", entry(B))),
        vec![
            format!(
                "lock.yaml: repositories.acme/other@{A}.sha: must be {A}, the commit its ref names"
            ),
            "lock.yaml: repositories.b/c@main.sha: must be a full commit SHA (40 lowercase hexadecimal digits)"
                .to_string(),
        ]
    );
    // The commit its ref names, and a folder, are accepted.
    assert!(
        check_lock(&entry(A))
            .unwrap()
            .get(&format!("acme/other@{A}"))
            .is_some()
    );
    let abs = std::env::temp_dir();
    let folder = format!(
        "version: theway.lock/v1beta1\nrepositories:\n  acme/other@{A}:\n    path: \"{}\"\n",
        abs.to_string_lossy().replace('\\', "\\\\")
    );
    assert!(check_lock(&folder).is_ok());
}

#[test]
fn every_path_line() {
    let abs = std::env::temp_dir();
    let abs = abs.to_string_lossy();
    let text = format!(
        "version: theway.lock/v1beta1\nrepositories:\n  a/a@x:\n    path: relative/dir\n  a/b@x:\n    path: 12\n  a/c@x:\n    path: \"\"\n  a/d@x:\n    path: {abs:?}\n    other: 1\n  a/e@x:\n    sha: {A}\n    path: {abs:?}\n"
    );
    assert_eq!(
        lines(&text),
        vec![
            "lock.yaml: repositories.a/a@x.path: must be an absolute path",
            "lock.yaml: repositories.a/b@x.path: must be an absolute path",
            "lock.yaml: repositories.a/c@x.path: must be an absolute path",
            "lock.yaml: repositories.a/d@x: unknown key other",
            "lock.yaml: repositories.a/e@x: sha and path are refused together",
        ]
    );
}

#[test]
fn a_path_entry_is_read_and_written_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut lock = Lock::default();
    lock.insert(
        RepoRef::parse("acme/tools@v1").unwrap(),
        Pin::Path(dir.path().to_path_buf()),
    );
    lock.insert(
        RepoRef::parse("acme/tools@v2").unwrap(),
        Pin::Sha(A.to_string()),
    );
    let text = lock_text(&lock);
    assert!(text.contains("  acme/tools@v1:\n    path: "), "{text}");
    assert_eq!(check_lock(&text).unwrap(), lock);
    let home = tempfile::tempdir().unwrap();
    let held = HomeLock::acquire(home.path(), &mut |_| {}).unwrap();
    write_lock(home.path(), &held, &lock).unwrap();
    assert_eq!(read_lock(home.path()).unwrap(), lock);
    // Only a commit counts for the still-used check.
    assert!(!lock.names_commit(
        &RepoRef::parse("acme/tools@v1").unwrap(),
        &dir.path().to_string_lossy()
    ));
}

#[test]
fn a_windows_path_round_trips() {
    let mut lock = Lock::default();
    let path = std::path::PathBuf::from(r"C:\code\tools: x #1");
    lock.insert(
        RepoRef::parse("acme/tools@v1").unwrap(),
        Pin::Path(path.clone()),
    );
    let text = lock_text(&lock);
    let back = crate::yaml::text::parse_yaml(&text).unwrap();
    assert_eq!(
        back.get("repositories")
            .and_then(|r| r.get("acme/tools@v1"))
            .and_then(|e| e.get("path"))
            .and_then(crate::yaml::text::Value::as_str),
        Some(path.to_string_lossy().as_ref())
    );
}

#[test]
fn the_text_is_sorted_by_key_and_reads_back() {
    let mut lock = Lock::default();
    lock.insert(RepoRef::parse("b/c@main").unwrap(), Pin::Sha(B.to_string()));
    lock.insert(
        RepoRef::parse("acme/tools@v2").unwrap(),
        Pin::Sha(A.to_string()),
    );
    let digits = "0123456789012345678901234567890123456789";
    lock.insert(
        RepoRef::parse("a/z@1").unwrap(),
        Pin::Sha(digits.to_string()),
    );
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
    lock.insert(
        RepoRef::parse("Acme/Tools@v1").unwrap(),
        Pin::Sha(A.to_string()),
    );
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
    lock.insert(
        RepoRef::parse("acme/tools@v2").unwrap(),
        Pin::Sha(A.to_string()),
    );
    let held = HomeLock::acquire(home.path(), &mut |_| {}).unwrap();
    write_lock(home.path(), &held, &lock).unwrap();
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

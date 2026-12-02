use std::fs::{self, FileTimes};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

#[cfg(unix)]
use crate::store::WriteResult;
use crate::store::files::{file_store, sha256};
use crate::store::{ArchiveEntry, ChangeRef, ChangeStore, StoreCode, StoreError};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const KEY: &str = "-p";

/// A temp home, its path resolved to the physical one.
fn home() -> (TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("theway-store-")
        .tempdir()
        .expect("temp dir");
    let path = fs::canonicalize(dir.path()).expect("canonical");
    (dir, crate::project::without_verbatim(path))
}

fn changes(h: &Path, key: &str) -> PathBuf {
    h.join("projects").join(key).join("changes")
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn active(id: &str) -> ChangeRef {
    ChangeRef::Active(id.to_string())
}

fn archived(r: &str) -> ChangeRef {
    ChangeRef::Archived(r.to_string())
}

/// The refusal code of a result's error, `None` for a success or an I/O error.
fn code_of<T>(r: Result<T, StoreError>) -> Option<StoreCode> {
    r.err().and_then(|e| e.code())
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).expect("stat").permissions().mode() & 0o777
}

#[cfg(unix)]
fn chmod(path: &Path, m: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(m)).expect("chmod");
}

/// Whether the tests run as root, which no file mode stops: a file just created is owned by uid 0.
#[cfg(unix)]
fn is_root(dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let probe = dir.join(".uid-probe");
    put(&probe, "x");
    let uid = fs::metadata(&probe).expect("stat").uid();
    fs::remove_file(&probe).expect("rm");
    uid == 0
}

#[test]
fn project_keys_lists_the_non_hidden_project_folders_whose_name_is_a_valid_key_sorted() {
    let (_t, h) = home();
    assert_eq!(file_store(&h).project_keys(), Vec::<String>::new());
    for n in ["-b", "-a", ".hidden", "ab"] {
        fs::create_dir_all(h.join("projects").join(n)).expect("mkdir");
    }
    put(&h.join("projects").join("-file"), "x");
    assert_eq!(file_store(&h).project_keys(), vec!["-a", "-b", "ab"]);
}

#[test]
fn active_ids_and_archived_list_the_change_folders_an_archive_entry_is_dated_when_its_name_starts_with_a_date()
 {
    let (_t, h) = home();
    let s = file_store(&h);
    assert_eq!(
        (
            s.active_ids(KEY).expect("ids"),
            s.archived(KEY).expect("archived")
        ),
        (vec![], vec![])
    );
    for n in [
        "add-b",
        "add-a",
        ".hidden",
        "archive/2026-01-02-add-x-01",
        "archive/2025-12-01-add-y",
        "archive/not-dated",
        "archive/.hidden",
    ] {
        fs::create_dir_all(changes(&h, KEY).join(n)).expect("mkdir");
    }
    put(&changes(&h, KEY).join("notes.md"), "x");
    put(
        &changes(&h, KEY).join("archive").join("2026-01-03-file"),
        "x",
    );
    assert_eq!(s.active_ids(KEY).expect("ids"), vec!["add-a", "add-b"]);
    let entry = |r: &str, id: Option<&str>, date: Option<&str>| ArchiveEntry {
        reference: r.to_string(),
        id: id.map(str::to_string),
        date: date.map(str::to_string),
    };
    assert_eq!(
        s.archived(KEY).expect("archived"),
        vec![
            entry("2025-12-01-add-y", Some("add-y"), Some("2025-12-01")),
            entry("2026-01-02-add-x-01", Some("add-x-01"), Some("2026-01-02")),
            entry("not-dated", None, None),
        ]
    );
    assert_eq!(
        [
            s.exists(KEY, &active("add-a")),
            s.exists(KEY, &active("archive")),
            s.exists(KEY, &active("add-z"))
        ],
        [true, false, false]
    );
    assert_eq!(
        [
            s.exists(KEY, &archived("not-dated")),
            s.exists(KEY, &archived("2026-01-03-file"))
        ],
        [true, false]
    );
}

#[test]
fn file_names_lists_change_yaml_then_the_markdown_files_file_count_counts_regular_non_hidden_files()
{
    let (_t, h) = home();
    let s = file_store(&h);
    let dir = changes(&h, KEY).join("add-a");
    for n in [
        "change.yaml",
        "zeta.md",
        "notes.md",
        "Beta.md",
        "spec.md",
        "readme.txt",
        ".hidden.md",
        ".hidden",
    ] {
        put(&dir.join(n), n);
    }
    fs::create_dir(dir.join("folder.md")).expect("mkdir");
    fs::create_dir(dir.join("sub")).expect("mkdir");
    assert_eq!(
        s.file_names(KEY, &active("add-a")),
        vec!["change.yaml", "spec.md", "notes.md", "Beta.md", "zeta.md"]
    );
    assert_eq!(s.file_count(KEY, &active("add-a")), 6);
    fs::remove_file(dir.join("change.yaml")).expect("rm");
    assert_eq!(s.file_names(KEY, &active("add-a"))[0], "spec.md");
    put(
        &changes(&h, KEY)
            .join("archive")
            .join("2026-01-01-add-b")
            .join("spec.md"),
        "S",
    );
    assert_eq!(
        s.file_names(KEY, &archived("2026-01-01-add-b")),
        vec!["spec.md"]
    );
    assert_eq!(s.file_count(KEY, &archived("2026-01-01-add-b")), 1);
}

#[test]
fn read_file_gives_a_listed_file_s_bytes_and_version_null_for_an_absent_unlisted_or_unreadable_file()
 {
    let (_t, h) = home();
    let s = file_store(&h);
    put(&changes(&h, KEY).join("add-a").join("change.yaml"), "Y");
    put(&changes(&h, KEY).join("add-a").join("notes.txt"), "N");
    let read = s
        .read_file(KEY, &active("add-a"), "change.yaml")
        .expect("read");
    assert_eq!(
        (String::from_utf8(read.bytes).expect("utf-8"), read.version),
        ("Y".to_string(), sha("Y"))
    );
    assert_eq!(sha256(b"Y"), sha("Y"));
    assert_eq!(s.read_file(KEY, &active("add-a"), "spec.md"), None);
    assert_eq!(s.read_file(KEY, &active("add-a"), "notes.txt"), None);
    assert_eq!(s.read_file(KEY, &active("add-x"), "change.yaml"), None);
}

#[cfg(unix)]
#[test]
fn read_file_is_null_on_a_file_it_cannot_read() {
    let (_t, h) = home();
    if is_root(&h) {
        return;
    }
    let file = changes(&h, KEY).join("add-a").join("spec.md");
    put(&file, "S");
    chmod(&file, 0o000);
    let read = file_store(&h).read_file(KEY, &active("add-a"), "spec.md");
    chmod(&file, 0o644);
    assert_eq!(read, None);
}

#[cfg(unix)]
#[test]
fn write_file_writes_on_the_current_base_keeps_the_mode_writes_nothing_for_the_same_bytes_and_reports_a_conflict()
 {
    let (_t, h) = home();
    let s = file_store(&h);
    let file = changes(&h, KEY).join("add-a").join("change.yaml");
    put(&file, "one");
    chmod(&file, 0o640);
    assert_eq!(
        s.write_file(KEY, "add-a", "change.yaml", b"two", &sha("one"))
            .expect("write"),
        WriteResult::Written(sha("two"))
    );
    assert_eq!(fs::read_to_string(&file).expect("read"), "two");
    assert_eq!(mode(&file), 0o640);
    let names: Vec<String> = fs::read_dir(changes(&h, KEY).join("add-a"))
        .expect("readdir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["change.yaml"]);

    let thousand = UNIX_EPOCH + Duration::from_secs(1000);
    fs::set_times(&file, FileTimes::new().set_modified(thousand)).expect("utimes");
    assert_eq!(
        s.write_file(KEY, "add-a", "change.yaml", b"two", &sha("two"))
            .expect("write"),
        WriteResult::Unchanged(sha("two"))
    );
    assert_eq!(
        fs::metadata(&file)
            .and_then(|m| m.modified())
            .expect("mtime"),
        thousand
    );

    assert_eq!(
        s.write_file(KEY, "add-a", "change.yaml", b"three", &sha("one"))
            .expect("write"),
        WriteResult::Conflict(Some(sha("two")))
    );
    assert_eq!(fs::read_to_string(&file).expect("read"), "two");

    assert_eq!(
        code_of(s.write_file(KEY, "add-x", "change.yaml", b"x", &sha("two"))),
        Some(StoreCode::Missing)
    );
    assert_eq!(
        code_of(s.write_file(KEY, "add-a", "spec.md", b"x", &sha("two"))),
        Some(StoreCode::Missing)
    );
}

#[cfg(unix)]
#[test]
fn write_file_throws_the_native_error_on_a_read_only_file_and_leaves_it_as_it_was() {
    let (_t, h) = home();
    if is_root(&h) {
        return;
    }
    let file = changes(&h, KEY).join("add-a").join("spec.md");
    put(&file, "S");
    chmod(&file, 0o444);
    let kind = match file_store(&h).write_file(KEY, "add-a", "spec.md", b"T", &sha("S")) {
        Err(StoreError::Io(e)) => Some(e.error.kind()),
        _ => None,
    };
    assert_eq!(kind, Some(std::io::ErrorKind::PermissionDenied));
    assert_eq!(fs::read_to_string(&file).expect("read"), "S");
    assert_eq!(mode(&file), 0o444);
}

#[test]
fn archive_moves_an_active_change_to_its_reference_and_refuses_a_missing_change_or_a_taken_destination()
 {
    let (_t, h) = home();
    let s = file_store(&h);
    put(&changes(&h, KEY).join("add-a").join("change.yaml"), "Y");
    assert_eq!(s.archive_ref("add-a", "2026-11-14"), "2026-11-14-add-a");
    assert_eq!(
        code_of(s.archive(KEY, "add-x", "2026-11-14")),
        Some(StoreCode::Missing)
    );

    put(
        &changes(&h, KEY).join("archive").join("2026-11-13-add-a"),
        "a file",
    );
    assert_eq!(
        code_of(s.archive(KEY, "add-a", "2026-11-13")),
        Some(StoreCode::Exists)
    );
    assert!(changes(&h, KEY).join("add-a").exists());

    assert_eq!(
        s.archive(KEY, "add-a", "2026-11-14").expect("archive"),
        "2026-11-14-add-a"
    );
    assert!(!changes(&h, KEY).join("add-a").exists());
    assert_eq!(
        fs::read_to_string(
            changes(&h, KEY)
                .join("archive")
                .join("2026-11-14-add-a")
                .join("change.yaml")
        )
        .expect("read"),
        "Y"
    );
    assert_eq!(
        s.archived(KEY)
            .expect("archived")
            .into_iter()
            .map(|e| e.reference)
            .collect::<Vec<_>>(),
        vec!["2026-11-14-add-a"]
    );

    // The archive folder is created when missing.
    put(&changes(&h, "-q").join("add-b").join("spec.md"), "S");
    assert_eq!(
        s.archive("-q", "add-b", "2026-11-14").expect("archive"),
        "2026-11-14-add-b"
    );
}

#[test]
fn updated_is_the_mtime_of_change_yaml_else_of_the_folder() {
    let (_t, h) = home();
    let s = file_store(&h);
    let dir = changes(&h, KEY).join("add-a");
    put(&dir.join("change.yaml"), "Y");
    let when: jiff::Timestamp = "2026-11-12T10:00:00Z".parse().expect("timestamp");
    let at = |t: jiff::Timestamp| {
        let time = UNIX_EPOCH + Duration::from_secs(t.as_second() as u64);
        FileTimes::new().set_accessed(time).set_modified(time)
    };
    fs::set_times(dir.join("change.yaml"), at(when)).expect("utimes");
    assert_eq!(
        s.updated(KEY, &active("add-a")).expect("updated"),
        "2026-11-12T10:00:00Z"
    );
    fs::remove_file(dir.join("change.yaml")).expect("rm");
    let folder: jiff::Timestamp = "2026-10-01T08:00:00Z".parse().expect("timestamp");
    fs::set_times(&dir, at(folder)).expect("utimes");
    assert_eq!(
        s.updated(KEY, &active("add-a")).expect("updated"),
        "2026-10-01T08:00:00Z"
    );
    assert_eq!(
        code_of(s.updated(KEY, &active("add-x"))),
        Some(StoreCode::Missing)
    );
}

#[test]
fn updated_drops_the_fraction_of_a_second() {
    let (_t, h) = home();
    let s = file_store(&h);
    let file = changes(&h, KEY).join("add-a").join("change.yaml");
    put(&file, "Y");
    let when: jiff::Timestamp = "2026-11-12T10:00:00Z".parse().expect("timestamp");
    let time = UNIX_EPOCH
        + Duration::from_secs(when.as_second() as u64)
        + Duration::from_nanos(613_577_683);
    fs::set_times(
        &file,
        FileTimes::new().set_accessed(time).set_modified(time),
    )
    .expect("utimes");
    assert_eq!(
        s.updated(KEY, &active("add-a")).expect("updated"),
        "2026-11-12T10:00:00Z"
    );
}

#[test]
fn dir_of_is_the_change_s_folder_existing_or_not_and_refuses_an_id_or_reference_that_is_not_one_segment()
 {
    let (_t, h) = home();
    let s = file_store(&h);
    assert_eq!(
        s.dir_of(KEY, &active("add-a")).expect("dir"),
        changes(&h, KEY).join("add-a")
    );
    assert_eq!(
        s.dir_of(KEY, &archived("2026-01-01-add-b")).expect("dir"),
        changes(&h, KEY).join("archive").join("2026-01-01-add-b")
    );
    for bad in ["", ".", "..", "a/b", "a\\b"] {
        assert_eq!(
            (bad, code_of(s.dir_of(KEY, &active(bad)))),
            (bad, Some(StoreCode::Invalid))
        );
        assert_eq!(
            (bad, code_of(s.dir_of(KEY, &archived(bad)))),
            (bad, Some(StoreCode::Invalid))
        );
    }
}

#[test]
fn an_id_or_reference_that_leaves_its_folder_is_absent() {
    let (_t, h) = home();
    let s = file_store(&h);
    put(&changes(&h, KEY).join("add-a").join("change.yaml"), "Y");
    put(
        &changes(&h, KEY)
            .join("archive")
            .join("2026-01-01-add-b")
            .join("spec.md"),
        "S",
    );
    let outside = archived("2026-01-01-add-b/../../add-a");
    let nested = active("archive/2026-01-01-add-b");
    for change in [outside, nested] {
        assert!(!s.exists(KEY, &change));
        assert_eq!(s.file_names(KEY, &change), Vec::<String>::new());
        assert_eq!(s.file_count(KEY, &change), 0);
        assert_eq!(s.read_file(KEY, &change, "change.yaml"), None);
        assert_eq!(s.read_file(KEY, &change, "spec.md"), None);
        assert_eq!(code_of(s.updated(KEY, &change)), Some(StoreCode::Missing));
    }
    assert_eq!(
        s.read_file(KEY, &active("add-a"), "../add-a/change.yaml"),
        None
    );
    assert_eq!(
        code_of(s.write_file(KEY, "archive/2026-01-01-add-b", "spec.md", b"x", &sha("S"))),
        Some(StoreCode::Missing)
    );
    assert_eq!(
        code_of(s.archive(KEY, "../-p/changes/add-a", "2026-11-14")),
        Some(StoreCode::Missing)
    );
    assert!(changes(&h, KEY).join("add-a").join("change.yaml").exists());
}

#[cfg(unix)]
#[test]
fn an_unreadable_changes_folder_is_an_error_that_names_it() {
    let (_t, h) = home();
    if is_root(&h) {
        return;
    }
    let s = file_store(&h);
    let dir = changes(&h, KEY);
    fs::create_dir_all(dir.join("add-a")).expect("mkdir");
    chmod(&dir, 0o000);
    let ids = s.active_ids(KEY).map_err(|e| e.to_string());
    chmod(&dir, 0o755);
    let message = ids.expect_err("an unreadable folder");
    assert!(
        message.starts_with(&format!("{}: ", dir.display())),
        "{message}"
    );
}

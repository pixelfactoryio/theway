use std::fs;
use std::path::Path;

use std::path::PathBuf;

use crate::io::{
    Appender, claude_dirs, create_dir_all, home_from, remove_dir_all, remove_file, remove_if_empty,
    rename, temp_path, write_atomic, write_bytes,
};

fn home() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("theway-core-")
        .tempdir()
        .expect("temp dir")
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

#[cfg(unix)]
fn symlink_dir(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).expect("symlink");
}

#[cfg(windows)]
fn symlink_dir(target: &Path, link: &Path) {
    std::os::windows::fs::symlink_dir(target, link).expect("symlink");
}

#[test]
fn remove_if_empty_removes_only_an_empty_folder_and_never_follows_a_symlink() {
    let t = home();
    let dir = t.path();
    let empty = dir.join("empty");
    fs::create_dir(&empty).expect("mkdir");
    let full = dir.join("full");
    put(&full.join("f"), "x");
    let target = dir.join("target");
    fs::create_dir(&target).expect("mkdir");
    let link = dir.join("link");
    symlink_dir(&target, &link);
    assert!(remove_if_empty(&dir.join("missing")));
    assert!(remove_if_empty(&empty));
    assert!(!empty.exists());
    assert!(!remove_if_empty(&full));
    assert!(!remove_if_empty(&full.join("f")));
    assert!(!remove_if_empty(&link));
    assert!(
        fs::symlink_metadata(&link)
            .expect("lstat")
            .file_type()
            .is_symlink()
    );
    assert!(target.exists());
}

#[cfg(unix)]
#[test]
fn write_atomic_writes_replaces_and_sets_the_mode_leaving_no_temp_file() {
    use std::os::unix::fs::PermissionsExt;
    let t = home();
    let target = t.path().join("file");
    write_atomic(&target, b"one", None).expect("write");
    assert_eq!(fs::read_to_string(&target).expect("read"), "one");
    assert!(!temp_path(&target).exists());
    write_atomic(&target, b"two", None).expect("write");
    assert_eq!(fs::read_to_string(&target).expect("read"), "two");
    let secret = t.path().join("secret");
    write_atomic(&secret, b"s", Some(0o600)).expect("write");
    assert_eq!(fs::read_to_string(&secret).expect("read"), "s");
    assert_eq!(
        fs::metadata(&secret).expect("stat").permissions().mode() & 0o777,
        0o600
    );
    assert!(!temp_path(&secret).exists());
}

#[test]
fn write_atomic_throws_and_leaves_no_temp_file_when_the_rename_fails() {
    let t = home();
    let target = t.path().join("folder");
    fs::create_dir(&target).expect("mkdir");
    assert!(write_atomic(&target, b"x", None).is_err());
    assert!(!temp_path(&target).exists());
    assert!(fs::metadata(&target).expect("stat").is_dir());
}

#[test]
fn home_from_refuses_no_home_and_an_empty_one_and_returns_any_other() {
    for missing in [None, Some(PathBuf::new())] {
        assert_eq!(
            home_from(missing).map_err(|e| e.to_string()),
            Err("cannot find your home folder; set HOME".to_string())
        );
    }
    assert_eq!(
        home_from(Some(PathBuf::from("/home/me"))).map_err(|e| e.to_string()),
        Ok(PathBuf::from("/home/me"))
    );
}

#[test]
fn the_write_helpers_write_move_and_remove_and_each_error_names_its_path() {
    let t = home();
    let dir = t.path().join("a").join("b");
    create_dir_all(&dir).expect("mkdir");
    create_dir_all(&dir).expect("an existing folder");
    let file = dir.join("f");
    write_bytes(&file, b"x").expect("write");
    assert_eq!(fs::read(&file).expect("read"), b"x");
    let moved = dir.join("g");
    rename(&file, &moved).expect("rename");
    let gone = rename(&file, &moved).expect_err("nothing to move");
    assert_eq!(gone.path, file);
    remove_file(&moved).expect("remove");
    assert_eq!(remove_file(&moved).expect_err("nothing there").path, moved);
    let top = t.path().join("a");
    remove_dir_all(&top).expect("remove the tree");
    assert!(!top.exists());
    assert_eq!(remove_dir_all(&top).expect_err("nothing there").path, top);
}

#[test]
fn claude_dirs_is_the_trimmed_variable_else_claude_under_the_users_home() {
    let user = Path::new("/u");
    assert_eq!(
        claude_dirs(Some(" /c \n".into()), Some(user)),
        (Some(PathBuf::from("/c")), Some(PathBuf::from("/c")))
    );
    assert_eq!(
        claude_dirs(Some("/c".into()), None),
        (Some(PathBuf::from("/c")), Some(PathBuf::from("/c")))
    );
    assert_eq!(
        claude_dirs(Some("  ".into()), Some(user)),
        (None, Some(user.join(".claude")))
    );
    assert_eq!(
        claude_dirs(None, Some(user)),
        (None, Some(user.join(".claude")))
    );
    assert_eq!(claude_dirs(Some("".into()), None), (None, None));
    assert_eq!(claude_dirs(None, None), (None, None));
}

#[test]
fn an_appender_creates_its_file_empty_and_appends_each_line() {
    let h = home();
    let file = h.path().join("events.jsonl");
    fs::write(&file, "old\n").expect("write");
    let mut a = Appender::create(&file).expect("create");
    assert_eq!(fs::read_to_string(&file).expect("read"), "");
    a.append("one\n");
    a.append("two\n");
    assert_eq!(fs::read_to_string(&file).expect("read"), "one\ntwo\n");
    let missing = h.path().join("no").join("events.jsonl");
    let e = Appender::create(&missing).expect_err("no folder");
    assert_eq!(e.path, missing);
}

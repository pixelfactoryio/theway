use std::fs;
use std::path::Path;

use crate::archive::check_active;
use crate::ids::{ChangeId, ProjectKey};
use crate::store::files::file_store;

const KEY: &str = "p";

fn key() -> ProjectKey {
    ProjectKey::of(KEY)
}

fn changes(h: &Path) -> std::path::PathBuf {
    h.join("projects").join(KEY).join("changes")
}

#[test]
fn an_active_change_passes_another_is_not_found_with_its_folder() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    fs::create_dir_all(changes(h).join("add-a")).expect("mkdir");
    let s = file_store(h);
    assert!(check_active(&s, &key(), &ChangeId::of("add-a")).is_ok());
    let message = check_active(&s, &key(), &ChangeId::of("add-b"))
        .expect_err("not active")
        .to_string();
    assert_eq!(
        message,
        format!("{} not found", changes(h).join("add-b").display())
    );
}

#[cfg(unix)]
#[test]
fn an_unreadable_changes_folder_is_an_error_that_names_it_not_a_missing_change() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    let dir = changes(h);
    fs::create_dir_all(dir.join("add-a")).expect("mkdir");
    // Root reads any folder whatever its mode.
    if fs::metadata(&dir).expect("stat").uid() == 0 {
        return;
    }
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o000)).expect("chmod");
    let result =
        check_active(&file_store(h), &key(), &ChangeId::of("add-a")).map_err(|e| e.to_string());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("chmod");
    let message = result.expect_err("an unreadable folder");
    assert!(
        message.starts_with(&format!("{}: ", dir.display())),
        "{message}"
    );
    assert!(!message.contains("not found"), "{message}");
}

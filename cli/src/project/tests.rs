use std::fs;

use crate::ids::ProjectKey;
use crate::project::{Claim, claim_key, project_dir, project_keys, recorded_root};

const ROOT: &str = "/work/app";

fn key() -> ProjectKey {
    ProjectKey::of("-work-app")
}

/// The warning of an `Ok` claim, or the root of a `Taken` one.
fn outcome(claim: Claim) -> Result<Option<String>, String> {
    match claim {
        Claim::Ok(w) => Ok(w),
        Claim::Taken(recorded) => Err(recorded),
    }
}

#[test]
fn a_key_with_no_folder_is_free_and_nothing_is_written() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    assert_eq!(outcome(claim_key(h, &key(), ROOT)), Ok(None));
    assert!(!project_dir(h, &key()).exists());
}

#[test]
fn a_fresh_key_records_its_root() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    fs::create_dir_all(project_dir(h, &key())).expect("mkdir");
    assert_eq!(outcome(claim_key(h, &key(), ROOT)), Ok(None));
    assert_eq!(
        fs::read_to_string(project_dir(h, &key()).join("root")).expect("read"),
        format!("{ROOT}\n")
    );
    assert_eq!(recorded_root(h, &key()).as_deref(), Some(ROOT));
}

#[test]
fn the_same_root_passes_without_a_write() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    let file = project_dir(h, &key()).join("root");
    fs::create_dir_all(project_dir(h, &key())).expect("mkdir");
    fs::write(&file, format!("{ROOT}\n")).expect("write");
    let before = fs::metadata(&file)
        .and_then(|m| m.modified())
        .expect("mtime");
    let thousand = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1000);
    fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|f| f.set_modified(thousand))
        .expect("utimes");
    assert_ne!(before, thousand);
    assert_eq!(outcome(claim_key(h, &key(), ROOT)), Ok(None));
    assert_eq!(
        fs::metadata(&file)
            .and_then(|m| m.modified())
            .expect("mtime"),
        thousand
    );
}

#[test]
fn another_root_is_refused_with_the_recorded_one() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    fs::create_dir_all(project_dir(h, &key())).expect("mkdir");
    fs::write(project_dir(h, &key()).join("root"), "/other/app\n").expect("write");
    assert_eq!(
        outcome(claim_key(h, &key(), ROOT)),
        Err("/other/app".to_string())
    );
    assert_eq!(
        fs::read_to_string(project_dir(h, &key()).join("root")).expect("read"),
        "/other/app\n"
    );
}

#[cfg(unix)]
#[test]
fn an_unwritable_folder_warns_that_the_root_cannot_be_recorded_and_still_resolves() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    let dir = project_dir(h, &key());
    fs::create_dir_all(&dir).expect("mkdir");
    // Root writes into any folder whatever its mode.
    if fs::metadata(&dir).expect("stat").uid() == 0 {
        return;
    }
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).expect("chmod");
    let claim = outcome(claim_key(h, &key(), ROOT));
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("chmod");
    let file = dir.join("root");
    let warning = claim.expect("still resolves").expect("a warning");
    assert!(
        warning.starts_with(&format!("cannot record {}: ", file.display())),
        "{warning}"
    );
    assert!(!file.exists());
}

#[test]
fn project_keys_lists_the_non_hidden_project_folders_whose_name_is_a_valid_key_sorted() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    assert_eq!(project_keys(h), Vec::<ProjectKey>::new());
    for n in ["-b", "-a", ".hidden", "ab"] {
        fs::create_dir_all(h.join("projects").join(n)).expect("mkdir");
    }
    fs::write(h.join("projects").join("-file"), "x").expect("write");
    assert_eq!(project_keys(h), ["-a", "-b", "ab"].map(ProjectKey::of));
}

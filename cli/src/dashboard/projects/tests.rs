//! The port of the server-code test of `test/dashboard.test.ts` the harness cannot run: `folderOf` from a drive key.

#[cfg(windows)]
#[test]
fn folder_of_finds_a_folder_from_its_drive_key_alone() {
    use crate::dashboard::projects::folder_of;
    use crate::project::key_of;
    let temp = tempfile::tempdir().unwrap();
    let base = crate::project::without_verbatim(std::fs::canonicalize(temp.path()).unwrap());
    let folder = base.join("my.repo");
    std::fs::create_dir(&folder).unwrap();
    assert_eq!(folder_of(&key_of(&folder.to_string_lossy())), Some(folder));
}

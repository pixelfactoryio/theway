use std::fs;
use std::path::{Path, PathBuf};

use crate::change::{Ticks, apply_ticks, plan_ticks};
use crate::ids::{ChangeId, ProjectKey};
use crate::io::sha256;
use crate::store::files::file_store;
use crate::store::{ChangeRef, ChangeStore, FileRead};

const KEY: &str = "p";
const TWO: &str = "version: theway.change/v1beta1\ndescription: Do it\ntasks:\n  - text: a\n  - text: b\n    done: true\n";

fn id() -> ChangeId {
    ChangeId::of("add-a")
}

fn read(text: &str) -> FileRead {
    FileRead {
        bytes: text.as_bytes().to_vec(),
        version: sha256(text.as_bytes()),
    }
}

fn args(numbers: &[&str]) -> Vec<String> {
    numbers.iter().map(|n| n.to_string()).collect()
}

fn file(h: &Path) -> PathBuf {
    h.join("projects")
        .join(KEY)
        .join("changes")
        .join("add-a")
        .join("change.yaml")
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

#[test]
fn ticking_plans_the_edited_text_against_the_read_version_and_the_counts() {
    let ticks = plan_ticks(&id(), Some(&read(TWO)), &args(&["1", "1", "2"])).expect("plan");
    assert_eq!(
        ticks,
        Ticks {
            write: Some((
                TWO.replace("  - text: a\n", "  - text: a\n    done: true\n"),
                sha256(TWO.as_bytes())
            )),
            done: 2,
            total: 2,
        }
    );
    assert_eq!(
        plan_ticks(&id(), Some(&read(TWO)), &args(&["2"])).expect("plan"),
        Ticks {
            write: None,
            done: 1,
            total: 2,
        }
    );
}

#[test]
fn an_absent_or_invalid_change_yaml_refuses_with_its_issue_lines() {
    assert_eq!(
        plan_ticks(&id(), None, &args(&["1"])),
        Err(vec!["changes/add-a/change.yaml: not found".to_string()])
    );
    let lines = plan_ticks(&id(), Some(&read("version: x\n")), &args(&["1"])).expect_err("invalid");
    assert!(
        lines
            .iter()
            .all(|l| l.starts_with("changes/add-a/change.yaml: ")),
        "{lines:?}"
    );
}

#[test]
fn every_argument_that_is_not_a_task_number_or_names_no_task_is_refused_and_nothing_is_written() {
    assert_eq!(
        plan_ticks(&id(), Some(&read(TWO)), &args(&["x", "0", "3", "1"])),
        Err(vec![
            "changes/add-a/change.yaml: task x: not a task number".to_string(),
            "changes/add-a/change.yaml: task 0: not a task number".to_string(),
            "changes/add-a/change.yaml: task 3: no such task (1 to 2)".to_string(),
        ])
    );
}

#[test]
fn an_edit_the_check_refuses_is_the_reason_line() {
    let text =
        "version: theway.change/v1beta1\ndescription: Do it\ntasks:\n  - !!map\n    text: one\n";
    assert_eq!(
        plan_ticks(&id(), Some(&read(text)), &args(&["1"])),
        Err(vec![
            "changes/add-a/change.yaml: change.yaml does not pass the check".to_string()
        ])
    );
}

#[test]
fn apply_writes_the_planned_text_once_and_writes_nothing_without_one() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    put(&file(h), TWO);
    let s = file_store(h);
    let key = ProjectKey::of(KEY);
    let none = Ticks {
        write: None,
        done: 1,
        total: 2,
    };
    apply_ticks(&s, &key, &id(), &none).expect("nothing to write");
    assert_eq!(fs::read_to_string(file(h)).expect("read"), TWO);
    let read = s.read_file(&key, &ChangeRef::Active(id()), "change.yaml");
    let ticks = plan_ticks(&id(), read.as_ref(), &args(&["1"])).expect("plan");
    apply_ticks(&s, &key, &id(), &ticks).expect("write");
    assert_eq!(
        Some(fs::read_to_string(file(h)).expect("read")),
        ticks.write.map(|(text, _)| text)
    );
}

#[test]
fn a_file_changed_on_disk_since_the_read_is_a_conflict_line() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    put(&file(h), TWO);
    let s = file_store(h);
    let key = ProjectKey::of(KEY);
    let ticks = plan_ticks(&id(), Some(&read(TWO)), &args(&["1"])).expect("plan");
    put(&file(h), &format!("{TWO}# edited\n"));
    assert_eq!(
        apply_ticks(&s, &key, &id(), &ticks),
        Err(vec![
            "changes/add-a/change.yaml: changed on disk while ticking; run the command again"
                .to_string()
        ])
    );
    assert_eq!(
        fs::read_to_string(file(h)).expect("read"),
        format!("{TWO}# edited\n")
    );
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_written_is_a_cannot_write_line() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    put(&file(h), TWO);
    // Root writes any file whatever its mode.
    if fs::metadata(file(h)).expect("stat").uid() == 0 {
        return;
    }
    fs::set_permissions(file(h), fs::Permissions::from_mode(0o444)).expect("chmod");
    let ticks = plan_ticks(&id(), Some(&read(TWO)), &args(&["1"])).expect("plan");
    let lines =
        apply_ticks(&file_store(h), &ProjectKey::of(KEY), &id(), &ticks).expect_err("read-only");
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].starts_with(&format!(
            "changes/add-a/change.yaml: cannot write: {}: ",
            file(h).display()
        )),
        "{}",
        lines[0]
    );
    assert_eq!(fs::read_to_string(file(h)).expect("read"), TWO);
}

use std::fs;
use std::path::{Path, PathBuf};

use crate::commands::archive::{Note, Plan, Resolved, apply, plan, resolve};
use crate::error::CliError;
use crate::ids::{ChangeId, ProjectKey};
use crate::io::sha256;
use crate::store::FileRead;
use crate::store::files::file_store;

const KEY: &str = "p";
const DATE: &str = "2026-11-14";
const DONE: &str =
    "version: theway.change/v1beta1\ndescription: Do it\ntasks:\n  - text: a\n    done: true\n";
const OPEN: &str = "version: theway.change/v1beta1\ndescription: Do it\ntasks:\n  - text: a\n    done: true\n  - text: |-\n      b\n      more\n  - text: c\n";

fn key() -> ProjectKey {
    ProjectKey::of(KEY)
}

fn changes(h: &Path) -> PathBuf {
    h.join("projects").join(KEY).join("changes")
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

/// A resolved active change of `add-a` whose `change.yaml` is `text` (`None`: absent).
fn input(text: Option<&str>) -> Resolved {
    Resolved {
        id: ChangeId::of("add-a"),
        date: DATE.to_string(),
        source: "/h/changes/add-a".to_string(),
        target: "/h/changes/archive/2026-11-14-add-a".to_string(),
        active: true,
        taken: false,
        change: text.map(|t| FileRead {
            bytes: t.as_bytes().to_vec(),
            version: sha256(t.as_bytes()),
        }),
    }
}

fn lines(e: CliError) -> Vec<String> {
    e.lines()
}

#[test]
fn a_change_with_every_task_done_plans_the_move_with_no_note() {
    assert_eq!(
        plan(&input(Some(DONE)), false).expect("plan"),
        Plan {
            id: ChangeId::of("add-a"),
            date: DATE.to_string(),
            target: "/h/changes/archive/2026-11-14-add-a".to_string(),
            notes: Vec::new(),
        }
    );
}

#[test]
fn a_change_that_is_not_active_is_not_found_with_its_folder() {
    let mut i = input(Some(DONE));
    i.active = false;
    for force in [false, true] {
        assert_eq!(
            lines(plan(&i, force).expect_err("not active")),
            ["theway: /h/changes/add-a not found"]
        );
    }
}

#[test]
fn a_taken_archive_folder_refuses_even_with_force() {
    let mut i = input(Some(DONE));
    i.taken = true;
    for force in [false, true] {
        let e = plan(&i, force).expect_err("taken");
        assert!(matches!(e, CliError::Refused(_)));
        assert_eq!(
            lines(e),
            ["theway: /h/changes/archive/2026-11-14-add-a already exists — not archiving."]
        );
    }
}

#[test]
fn an_invalid_change_yaml_refuses_with_its_issues_and_warns_with_force() {
    assert_eq!(
        lines(plan(&input(None), false).expect_err("invalid")),
        [
            "theway: add-a has an invalid change.yaml — not archiving.",
            "changes/add-a/change.yaml: not found",
            "Fix it, or re-run with --force.",
        ]
    );
    assert_eq!(
        lines(plan(&input(Some("tasks: 1\n")), false).expect_err("invalid"))[0],
        "theway: add-a has an invalid change.yaml — not archiving."
    );
    assert_eq!(
        plan(&input(None), true).expect("forced").notes,
        [Note::Warning(
            "archiving with an invalid change.yaml (--force)".to_string()
        )]
    );
}

#[test]
fn open_tasks_refuse_with_their_first_lines_and_warn_with_force() {
    assert_eq!(
        lines(plan(&input(Some(OPEN)), false).expect_err("open")),
        [
            "theway: add-a has open tasks — not archiving.",
            "2. b",
            "3. c",
            "Tick them with theway task done, or re-run with --force.",
        ]
    );
    assert_eq!(
        plan(&input(Some(OPEN)), true).expect("forced").notes,
        [
            Note::Warning("archiving with open tasks (--force):".to_string()),
            Note::Detail("2. b".to_string()),
            Note::Detail("3. c".to_string()),
        ]
    );
}

#[test]
fn resolve_reads_the_change_and_probes_any_entry_at_the_destination() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    put(&changes(h).join("add-a").join("change.yaml"), DONE);
    let s = file_store(h);
    let i = resolve(&s, &key(), &ChangeId::of("add-a"), DATE.to_string()).expect("resolve");
    assert!(i.active);
    assert!(!i.taken);
    assert_eq!(i.change.map(|r| r.bytes), Some(DONE.as_bytes().to_vec()));
    assert_eq!(i.source, changes(h).join("add-a").display().to_string());
    let target = changes(h).join("archive").join("2026-11-14-add-a");
    assert_eq!(i.target, target.display().to_string());

    put(&target, "a file");
    let i = resolve(&s, &key(), &ChangeId::of("add-a"), DATE.to_string()).expect("resolve");
    assert!(i.taken);

    let i = resolve(&s, &key(), &ChangeId::of("add-b"), DATE.to_string()).expect("resolve");
    assert!(!i.active);
    assert_eq!(
        plan(&i, false).expect_err("not active").to_string(),
        format!("{} not found", changes(h).join("add-b").display())
    );
}

#[test]
fn apply_moves_the_change_into_a_new_archive_folder() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    put(&changes(h).join("add-a").join("change.yaml"), DONE);
    let s = file_store(h);
    let i = resolve(&s, &key(), &ChangeId::of("add-a"), DATE.to_string()).expect("resolve");
    apply(&s, &key(), &plan(&i, false).expect("plan")).expect("apply");
    assert!(!changes(h).join("add-a").exists());
    assert_eq!(
        fs::read_to_string(
            changes(h)
                .join("archive")
                .join("2026-11-14-add-a")
                .join("change.yaml")
        )
        .expect("read"),
        DONE
    );
}

#[test]
fn a_move_that_fails_stops_with_cannot_move_and_the_error() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    put(&changes(h).join("add-a").join("change.yaml"), DONE);
    put(&changes(h).join("archive"), "a file");
    let s = file_store(h);
    let i = resolve(&s, &key(), &ChangeId::of("add-a"), DATE.to_string()).expect("resolve");
    assert!(!i.taken);
    let e = apply(&s, &key(), &plan(&i, false).expect("plan")).expect_err("a file in the way");
    let line = &lines(e)[0];
    assert!(
        line.starts_with(&format!(
            "theway: cannot move: {}: ",
            changes(h).join("archive").display()
        )),
        "{line}"
    );
    assert!(changes(h).join("add-a").join("change.yaml").exists());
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
    let result = resolve(
        &file_store(h),
        &key(),
        &ChangeId::of("add-a"),
        DATE.to_string(),
    )
    .map_err(|e| e.to_string());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("chmod");
    let message = result.expect_err("an unreadable folder");
    assert!(
        message.starts_with(&format!("{}: ", dir.display())),
        "{message}"
    );
    assert!(!message.contains("not found"), "{message}");
}

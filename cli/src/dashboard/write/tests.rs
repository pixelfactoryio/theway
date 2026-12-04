use axum::http::StatusCode;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

use crate::dashboard::context::{Answer, Ctx};
use crate::dashboard::write::{
    KEPT, Kept, Save, SaveInput, date_of, plan_save, stamp_of, version_id, write_change_file,
};
use crate::ids::{ChangeId, ProjectKey};
use crate::store::files::sha256;

/// The version id saved at second `n` of a fixed day, text hash `0…0`.
fn id_at(n: u32) -> String {
    format!(
        "20261202T0000{:02}{:03}Z-{}",
        n / 1000,
        n % 1000,
        "0".repeat(12)
    )
}

fn input(current: Option<&str>, versions: Vec<String>) -> SaveInput {
    SaveInput {
        current: current.map(|c| c.as_bytes().to_vec()),
        versions,
        now: "2026-12-02T09:00:00Z".parse().expect("time"),
    }
}

#[test]
fn a_save_in_the_newest_version_s_millisecond_names_a_later_version() {
    let now = jiff::Timestamp::now();
    let newest = format!("{}-{}", stamp_of(now), "0".repeat(12));
    let id = version_id(now, Some(&newest), b"b");
    assert!(id[..19] > newest[..19], "{id} is not after {newest}");
    assert_eq!(&id[20..], &sha256(b"b")[..12]);
    let later = now + jiff::SignedDuration::from_secs(1);
    assert_eq!(
        version_id(later, Some(&newest), b"b")[..19],
        stamp_of(later)
    );
    assert_eq!(version_id(now, None, b"b")[..19], stamp_of(now));
}

#[test]
fn a_save_of_the_current_text_is_unchanged_and_answers_its_version() {
    assert_eq!(
        plan_save(&input(Some("a"), Vec::new()), b"a", Some(&sha256(b"a"))),
        Save::Unchanged(sha256(b"a"))
    );
}

#[test]
fn a_save_with_no_base_over_an_existing_file_is_file_exists_with_its_version() {
    assert_eq!(
        plan_save(&input(Some("a"), Vec::new()), b"b", None),
        Save::Exists(sha256(b"a"))
    );
    assert_eq!(
        plan_save(&input(Some("a"), Vec::new()), b"a", None),
        Save::Exists(sha256(b"a"))
    );
}

#[test]
fn a_base_that_is_not_the_current_version_is_changed_on_disk() {
    assert_eq!(
        plan_save(&input(Some("a"), Vec::new()), b"b", Some(&sha256(b"x"))),
        Save::Changed(Some(sha256(b"a")))
    );
    assert_eq!(
        plan_save(&input(None, Vec::new()), b"b", Some(&sha256(b"a"))),
        Save::Changed(None)
    );
}

#[test]
fn a_new_file_is_written_with_no_version_kept() {
    assert_eq!(
        plan_save(&input(None, vec![id_at(1)]), b"b", None),
        Save::Write {
            keep: None,
            prune: Vec::new(),
        }
    );
}

#[test]
fn a_save_keeps_the_replaced_text_as_the_newest_version_and_prunes_past_the_kept_count() {
    let i = input(Some("a"), vec![id_at(2), id_at(1)]);
    assert_eq!(
        plan_save(&i, b"b", Some(&sha256(b"a"))),
        Save::Write {
            keep: Some(Kept {
                id: format!("20261202T090000000Z-{}", &sha256(b"a")[..12]),
                text: b"a".to_vec(),
            }),
            prune: Vec::new(),
        }
    );
    // With KEPT versions already, the kept one makes KEPT + 1: the oldest goes.
    let versions: Vec<String> = (0..KEPT as u32 + 2).rev().map(id_at).collect();
    let Save::Write { keep, prune } = plan_save(
        &input(Some("a"), versions.clone()),
        b"b",
        Some(&sha256(b"a")),
    ) else {
        panic!("a write");
    };
    assert!(keep.is_some());
    assert_eq!(prune, versions[KEPT - 1..]);
    assert_eq!(prune.len(), 3);
}

#[test]
fn a_stamp_reads_back_as_its_time_to_the_millisecond() {
    let at: jiff::Timestamp = "2026-12-02T09:08:07.654321Z".parse().expect("time");
    let stamp = stamp_of(at);
    assert_eq!(stamp, "20261202T090807654Z");
    let id = format!("{stamp}-{}", "a".repeat(12));
    assert_eq!(
        date_of(&id),
        Some("2026-12-02T09:08:07.654Z".parse().expect("time"))
    );
}

#[test]
fn a_version_id_written_on_disk_reads_as_its_time_another_name_as_none() {
    assert_eq!(
        date_of("20251231T235959007Z-0123456789ab"),
        Some("2025-12-31T23:59:59.007Z".parse().expect("time"))
    );
    assert_eq!(
        date_of("20251231T235959000Z-0123456789ab"),
        Some("2025-12-31T23:59:59Z".parse().expect("time"))
    );
    for other in [
        "20251231T235959007Z",
        "20251231T235959007-0123456789ab",
        "20251331T235959007Z-0123456789ab",
        "x0251231T235959007Z-0123456789ab",
    ] {
        assert_eq!(date_of(other), None, "{other}");
    }
}

/// A temp home with the project `-p` and its active change `add-a` holding `spec.md`; the change folder.
fn change_home() -> (tempfile::TempDir, Ctx, PathBuf) {
    let t = tempfile::Builder::new()
        .prefix("theway-write-")
        .tempdir()
        .expect("temp dir");
    let home = dunce::canonicalize(t.path()).expect("canonical");
    let dir = home
        .join("projects")
        .join("-p")
        .join("changes")
        .join("add-a");
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(dir.join("spec.md"), "S").expect("write");
    (t, Ctx::new(home, None), dir)
}

fn put_change_file(ctx: &Ctx, name: &str, text: &str, base: Option<&str>) -> Answer {
    write_change_file(
        ctx,
        &ProjectKey::of("-p"),
        &ChangeId::of("add-a"),
        name,
        text,
        base,
    )
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("readdir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_change_file_put_with_no_base_creates_change_yaml_or_a_markdown_file() {
    let (_t, ctx, dir) = change_home();
    for (name, text) in [("notes.md", "N"), ("change.yaml", "Y")] {
        assert_eq!(
            put_change_file(&ctx, name, text, None),
            Answer::ok(json!({ "version": sha256(text.as_bytes()) })),
            "{name}"
        );
        assert_eq!(fs::read_to_string(dir.join(name)).expect("read"), text);
    }
    assert_eq!(names_in(&dir), ["change.yaml", "notes.md", "spec.md"]);
}

#[test]
fn a_change_file_put_with_no_base_refuses_a_name_outside_the_rule_with_404_and_writes_nothing() {
    let (_t, ctx, dir) = change_home();
    let changes = dir.parent().expect("changes").to_path_buf();
    for name in [
        "../x.md",
        "a/b.md",
        "a\\b.md",
        ".hidden.md",
        "x.txt",
        "x\0.md",
        "C:x.md",
        "a:b.md",
    ] {
        assert_eq!(
            put_change_file(&ctx, name, "x", None),
            Answer::error(StatusCode::NOT_FOUND, "unknown file"),
            "{name:?}"
        );
    }
    assert_eq!(names_in(&dir), ["spec.md"]);
    assert_eq!(names_in(&changes), ["add-a"]);
}

#[test]
fn a_change_file_put_with_no_base_over_an_existing_name_is_409_file_exists_and_leaves_it() {
    let (_t, ctx, dir) = change_home();
    assert_eq!(
        put_change_file(&ctx, "spec.md", "T", None),
        Answer::with(
            StatusCode::CONFLICT,
            json!({ "error": "file exists", "version": sha256(b"S") })
        )
    );
    assert_eq!(fs::read_to_string(dir.join("spec.md")).expect("read"), "S");
    fs::create_dir(dir.join("folder.md")).expect("mkdir");
    assert_eq!(
        put_change_file(&ctx, "folder.md", "T", None),
        Answer::with(
            StatusCode::CONFLICT,
            json!({ "error": "file exists", "version": null })
        )
    );
}

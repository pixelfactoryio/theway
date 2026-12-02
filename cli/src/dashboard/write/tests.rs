use crate::dashboard::write::{
    KEPT, Kept, Save, SaveInput, date_of, plan_save, stamp_of, version_id,
};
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

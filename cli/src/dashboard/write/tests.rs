use std::fs;

use crate::dashboard::write::{date_of, keep_version, stamp_of};

#[test]
fn a_save_in_the_newest_version_s_millisecond_names_a_later_version() {
    let t = tempfile::tempdir().expect("temp dir");
    let dir = t.path();
    for _ in 0..50 {
        let newest = format!("{}-{}", stamp_of(jiff::Timestamp::now()), "0".repeat(12));
        fs::write(dir.join(&newest), "a").expect("write version");
        let kept = keep_version(dir, b"b").expect("keep version");
        let name = kept.file_name().and_then(|n| n.to_str()).expect("name");
        assert!(name[..19] > newest[..19], "{name} is not after {newest}");
        for e in fs::read_dir(dir).expect("read dir") {
            fs::remove_file(e.expect("entry").path()).expect("remove");
        }
    }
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

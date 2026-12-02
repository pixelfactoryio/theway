use std::fs;

use crate::dashboard::write::{keep_version, stamp_of};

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

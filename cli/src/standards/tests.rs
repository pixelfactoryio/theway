use std::fs;

use super::phases_of;

#[test]
fn a_standard_s_front_matter_is_read_after_a_bom_and_with_crlf_lines() {
    let dir = tempfile::tempdir().expect("temp dir");
    for (name, text) in [
        ("bom.md", "\u{FEFF}---\napplies_to: [develop]\n---\n# x\n"),
        ("crlf.md", "---\r\napplies_to: [develop]\r\n---\r\n"),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, text).expect("write");
        assert_eq!(phases_of(&path), (vec!["develop"], None), "{name}");
    }
}

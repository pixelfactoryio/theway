use super::enable_standards;
use crate::assets::shipped;

#[test]
fn enable_standards_turns_on_only_the_keys_given_and_keeps_every_other_byte() {
    let text = String::from_utf8(shipped("config.yaml")).expect("UTF-8");
    let keys = ["sre".to_string(), "quality".to_string()];
    let expected = text
        .replace("  sre:\n    enabled: false", "  sre:\n    enabled: true")
        .replace(
            "  quality:\n    enabled: false",
            "  quality:\n    enabled: true",
        );
    assert_ne!(expected, text);
    assert_eq!(enable_standards(&text, &keys), expected);
    assert_eq!(enable_standards(&text, &[]), text);
    assert_eq!(enable_standards(&text, &["nope".to_string()]), text);
}

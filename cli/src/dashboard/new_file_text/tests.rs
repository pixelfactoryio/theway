//! `empty_text` and `yaml_value`: the text of a new file and a value written as YAML.

use crate::dashboard::new_file_text::{empty_text, yaml_value};
use crate::yaml::text::{Value, parse_yaml};

#[test]
fn an_empty_file_is_exactly_its_four_lines_its_description_reading_back_as_typed() {
    assert_eq!(
        empty_text("workflows", "Ship it"),
        "version: theway.workflow/v1beta1\ndescription: Ship it\nruns-on: agents\nsteps: []\n"
    );
    assert_eq!(
        empty_text("prompts", "Review it"),
        "---\ndescription: Review it\nmodel: opus\n---\n"
    );
    let long = "x".repeat(200);
    for d in [
        "a: b",
        "#x",
        "yes",
        "  padded ",
        "quote's \"two\"",
        "123",
        "- dash",
        long.as_str(),
    ] {
        let root = parse_yaml(&empty_text("workflows", d)).unwrap();
        assert_eq!(
            root.get("description"),
            Some(&Value::Str(d.to_string())),
            "{d}"
        );
        assert!(!yaml_value(d).ends_with('\n'));
    }
}

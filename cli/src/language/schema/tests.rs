use super::{Matrix, matrix_of};
use crate::yaml::text::parse_yaml;

#[test]
fn matrix_of_takes_one_param_key_with_a_non_empty_list_of_strings() {
    let matrix = |key: &str, values: &[&str]| {
        Some(Matrix {
            key: key.to_string(),
            values: values.iter().map(|v| v.to_string()).collect(),
        })
    };
    let cases = [
        ("lens: [a, b]", matrix("lens", &["a", "b"])),
        ("a: [x]\nb: [y]", None),
        ("a: []", None),
        ("Lens: [a]", None),
        ("true: [a]", matrix("true", &["a"])),
        ("lens: [1]", None),
        ("lens: a", None),
        ("nope", None),
    ];
    for (text, expected) in cases {
        let root = parse_yaml(text).expect("parses");
        let got = matrix_of(root.entries().unwrap_or_default());
        assert_eq!((text, got), (text, expected));
    }
}

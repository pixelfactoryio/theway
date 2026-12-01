//! The ports of the name unit tests of `test/core.test.ts`.

use theway::language_schema::{Matrix, matrix_of};
use theway::path::change_id_reason;
use theway::project::project_reason;
use theway::validate_id::{series_reason, standalone_reason};
use theway::yaml_text::parse_yaml;

const CHANGE_ID_REASON: &str =
    "must be lowercase letters and digits in words separated by single hyphens";
const PROJECT_REASON: &str = "must be letters, digits and \"-\", at most 200 characters";

#[test]
fn validate_id_reasons() {
    let cases = [
        (
            series_reason("add-user-auth-a"),
            "letter suffix (-a) is not allowed; series members end in a two-digit ordinal (-NN, e.g. -01)",
        ),
        (
            standalone_reason("Add-x"),
            "uppercase letters are not allowed; use lowercase kebab-case",
        ),
        (
            standalone_reason("add-x-01"),
            "ends in an ordinal (-01) but is not a series member; drop it or pass --series",
        ),
        (
            series_reason("add-x-1"),
            "series member must end in a zero-padded two-digit ordinal (-NN, e.g. -01)",
        ),
        (
            series_reason("add-x-00"),
            "series ordinal must start at 01, not 00",
        ),
        (
            series_reason("add-x-01-02"),
            "double ordinal (-01-02); a series member carries exactly one -NN",
        ),
        (
            series_reason("add-x-001"),
            "series member must end in a zero-padded two-digit ordinal (-NN, e.g. -01)",
        ),
        (
            standalone_reason("add_x"),
            "underscores are not allowed; use kebab-case (-)",
        ),
        (
            standalone_reason("fixes-x"),
            "must start with a verb prefix: add-, update-, refactor-, remove- or fix-",
        ),
        (standalone_reason("add-x"), ""),
        (standalone_reason("fix-login-crash"), ""),
        (series_reason("fix-login-crash-01"), ""),
        (series_reason("refactor-next-cleanup-01"), ""),
    ];
    for (actual, expected) in cases {
        assert_eq!(actual, expected);
    }
}

#[test]
fn change_id_reason_and_project_reason_reject_a_nul_byte_and_accept_allowlisted_names() {
    assert_eq!(change_id_reason("a\u{0}b"), CHANGE_ID_REASON);
    assert_eq!(project_reason("a\u{0}b"), PROJECT_REASON);
    assert_eq!(change_id_reason("add-x-01"), "");
    assert_eq!(project_reason("-Users-me-My-Repo-v2"), "");
    assert_eq!(project_reason("My_Repo.v2"), PROJECT_REASON);
    assert_eq!(change_id_reason(&"a".repeat(200)), "");
    assert_eq!(project_reason(&"a".repeat(200)), "");
    assert_eq!(project_reason(&"a".repeat(201)), PROJECT_REASON);
}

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

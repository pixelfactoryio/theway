//! The `<owner>/<repo>@<ref>` grammar.

use super::{RepoRef, invalid_repository, is_sha};

const SHA: &str = "41d0a7c9e25b8f1364a0d7e9b2c5f8a1d3e6b790";

#[test]
fn a_valid_ref_keeps_its_parts_as_written() {
    for (text, owner, repo, reference) in [
        ("acme/release-tools@v2", "acme", "release-tools", "v2"),
        (
            "Acme_1/Tools.rs@release/v1.2+b",
            "Acme_1",
            "Tools.rs",
            "release/v1.2+b",
        ),
        ("a/b@main", "a", "b", "main"),
        ("1-x/.github@1_0-rc.1", "1-x", ".github", "1_0-rc.1"),
        ("acme/_x@x", "acme", "_x", "x"),
    ] {
        let r = RepoRef::parse(text).unwrap();
        assert_eq!(
            (r.owner(), r.repo(), r.reference(), r.key()),
            (owner, repo, reference, text.to_string()),
            "{text}"
        );
    }
}

#[test]
fn an_off_grammar_ref_is_refused() {
    for text in [
        "",
        "acme",
        "acme/tools",
        "acme@v1",
        "/tools@v1",
        "acme/@v1",
        "acme/tools@",
        "acme/tools/x@v1",
        "-acme/tools@v1",
        "_acme/tools@v1",
        "ac.me/tools@v1",
        "acme/-tools@v1",
        "acme/./x@v1",
        "acme/.@v1",
        "acme/..@v1",
        "acme/to ols@v1",
        "acme/tools@-v1",
        "acme/tools@.v1",
        "acme/tools@/v1",
        "acme/tools@v1/",
        "acme/tools@v1.",
        "acme/tools@v1..2",
        "acme/tools@a//b",
        "acme/tools@v1@v2",
        "acme/tools@v1~1",
        "acme/tools@v1^{}",
        "acme/tools@v 1",
        "acmé/tools@v1",
    ] {
        assert_eq!(RepoRef::parse(text), None, "{text}");
    }
}

#[test]
fn a_sha_is_40_lowercase_hexadecimal_digits() {
    assert!(is_sha(SHA));
    assert!(!is_sha(&SHA.to_uppercase()));
    assert!(!is_sha(&SHA[..39]));
    assert!(!is_sha(&format!("{SHA}0")));
    assert!(!is_sha(&SHA.replace('a', "g")));
    assert_eq!(
        RepoRef::parse(&format!("acme/tools@{SHA}")).unwrap().sha(),
        Some(SHA)
    );
    assert_eq!(RepoRef::parse("acme/tools@v1").unwrap().sha(), None);
    assert_eq!(
        RepoRef::parse(&format!("acme/tools@{}", SHA.to_uppercase()))
            .unwrap()
            .sha(),
        None
    );
}

#[test]
fn the_url_is_the_github_repository() {
    let r = RepoRef::parse("Acme/Tools@v1").unwrap();
    assert_eq!(r.url(), "https://github.com/Acme/Tools");
    assert_eq!(r.to_string(), "Acme/Tools@v1");
}

#[test]
fn from_parts_checks_each_part() {
    assert!(RepoRef::from_parts("acme", "tools", "v1").is_some());
    assert!(RepoRef::from_parts("acme", "to/ols", "v1").is_none());
    assert!(RepoRef::from_parts("acme", "tools", "").is_none());
}

#[test]
fn same_repo_any_case_ignores_ascii_case_of_owner_and_repo_only() {
    let a = RepoRef::parse("acme/tools@v1").unwrap();
    assert!(a.same_repo_any_case(&RepoRef::parse("ACME/Tools@v2").unwrap()));
    assert!(!a.same_repo_any_case(&RepoRef::parse("acme/tool@v1").unwrap()));
    assert!(!a.same_repo_any_case(&RepoRef::parse("acmf/tools@v1").unwrap()));
}

#[test]
fn the_invalid_line_names_the_argument() {
    assert_eq!(
        invalid_repository("acme"),
        "invalid repository 'acme': must be <owner>/<repo>@<ref>"
    );
}

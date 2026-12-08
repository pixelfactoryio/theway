use super::{Matrix, matrix_of, prompt_ref, remote_prompt_ref, remote_workflow_ref};
use crate::yaml::text::{Value, parse_yaml};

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

#[test]
fn a_remote_prompt_is_owner_repo_path_md_at_ref_and_the_local_form_is_unchanged() {
    let remote = |text: &str| {
        remote_prompt_ref(Some(&Value::Str(text.to_string())))
            .map(|r| (r.repo.key(), r.path.clone(), r.stem(".md").to_string()))
    };
    let some = |key: &str, path: &str, stem: &str| {
        Some((key.to_string(), path.to_string(), stem.to_string()))
    };
    assert_eq!(
        remote("acme/release-tools/prompts/tag.md@v2"),
        some("acme/release-tools@v2", "prompts/tag.md", "tag")
    );
    assert_eq!(
        remote("acme/tools/a/b_c/Fix-Tag.v2.md@release/1.x"),
        some(
            "acme/tools@release/1.x",
            "a/b_c/Fix-Tag.v2.md",
            "Fix-Tag.v2"
        )
    );
    assert_eq!(
        remote("acme/tools/x.md@v1"),
        some("acme/tools@v1", "x.md", "x")
    );
    for bad in [
        "acme/tools/prompts/tag.md",
        "acme/tools/prompts/tag.yaml@v1",
        "acme/tools/.md@v1",
        "acme/tools/prompts/.md@v1",
        "acme/tools@v1",
        "acme/tools/@v1",
        "acme/tools/prompts//tag.md@v1",
        "acme/tools/../tag.md@v1",
        "acme/tools/./tag.md@v1",
        "acme/tools/prompts/ta g.md@v1",
        "acme/tools/prompts/tag.md@",
        "acme/tools/prompts/tag.md@v1@v2",
        "-acme/tools/prompts/tag.md@v1",
        "acme/tools/prompts/tag.md@../v1",
        "prompts/tag.md",
    ] {
        assert_eq!((bad, remote(bad)), (bad, None));
    }
    assert_eq!(remote_prompt_ref(Some(&Value::Int(1))), None);
    assert_eq!(remote_prompt_ref(None), None);
    // A value of the local form is never read as a remote one.
    let local = Value::Str("prompts/tag.md".to_string());
    assert_eq!(
        prompt_ref(Some(&local)).map(|n| n.to_string()),
        Some("tag".to_string())
    );
}

#[test]
fn a_remote_workflow_by_name_is_its_workflows_yaml_and_the_path_form_is_unchanged() {
    let remote = |text: &str| remote_workflow_ref(text).map(|r| (r.repo.key(), r.path.clone()));
    let some = |key: &str, path: &str| Some((key.to_string(), path.to_string()));
    assert_eq!(
        remote("acme/tools/release@v1"),
        some("acme/tools@v1", "workflows/release.yaml")
    );
    assert_eq!(
        remote("acme/tools/release-notes@release/1.x"),
        some("acme/tools@release/1.x", "workflows/release-notes.yaml")
    );
    assert_eq!(
        remote("acme/tools/workflows/release.yaml@v1"),
        some("acme/tools@v1", "workflows/release.yaml")
    );
    assert_eq!(
        remote("acme/tools/release.yaml@v1"),
        some("acme/tools@v1", "release.yaml")
    );
    for bad in [
        "acme/tools@v1",
        "acme/tools/release",
        "acme/tools/Hello@v1",
        "acme/tools/a_b@v1",
        "acme/tools/a.b@v1",
        "acme/tools/-a@v1",
        "acme/tools/sub/release@v1",
        "acme/tools/workflows/release@v1",
    ] {
        assert_eq!((bad, remote(bad)), (bad, None));
    }
}

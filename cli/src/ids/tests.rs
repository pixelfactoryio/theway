use super::{
    ChangeId, Kind, ORDINAL, ProjectKey, PromptName, StepFileName, WorkflowName, change_id_reason,
    is_name, parse_change_id, parse_project_key, parse_workflow_name, project_reason,
    series_id_reason, series_reason, standalone_reason,
};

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
        let expected = if expected.is_empty() {
            Ok(())
        } else {
            Err(expected.to_string())
        };
        assert_eq!(actual, expected);
    }
}

#[test]
fn change_id_reason_and_project_reason_reject_a_nul_byte_and_accept_allowlisted_names() {
    assert_eq!(change_id_reason("a\u{0}b"), Err(CHANGE_ID_REASON));
    assert_eq!(project_reason("a\u{0}b"), Err(PROJECT_REASON));
    assert_eq!(change_id_reason("add-x-01"), Ok(()));
    assert_eq!(project_reason("-Users-me-My-Repo-v2"), Ok(()));
    assert_eq!(project_reason("My_Repo.v2"), Err(PROJECT_REASON));
    assert_eq!(change_id_reason(&"a".repeat(200)), Ok(()));
    assert_eq!(project_reason(&"a".repeat(200)), Ok(()));
    assert_eq!(project_reason(&"a".repeat(201)), Err(PROJECT_REASON));
}

#[test]
fn names_are_lowercase_words_joined_by_single_hyphens() {
    for valid in ["a", "add-x", "v2-plan-3"] {
        assert!(is_name(valid), "{valid}");
    }
    for invalid in ["", "-a", "a-", "a--b", "A", "a_b", "a.b", "a b"] {
        assert!(!is_name(invalid), "{invalid}");
    }
}

#[test]
fn a_change_id_is_a_name_of_at_most_200_characters() {
    assert_eq!(change_id_reason(""), Err("must not be empty"));
    assert_eq!(
        change_id_reason(&"a".repeat(201)),
        Err("must be at most 200 characters")
    );
    assert_eq!(change_id_reason("Add-x"), Err(CHANGE_ID_REASON));
    assert_eq!(
        parse_change_id("a\nb").map_err(|e| e.to_string()),
        Err(format!("invalid change id 'a\\nb': {CHANGE_ID_REASON}"))
    );
    assert_eq!(
        parse_change_id("fix-x").map_err(|e| e.to_string()),
        Ok(ChangeId::of("fix-x"))
    );
}

#[test]
fn every_verb_starts_a_change_id_and_no_other_word_does() {
    for verb in ["add", "update", "refactor", "remove", "fix"] {
        assert_eq!(standalone_reason(&format!("{verb}-x")), Ok(()));
        assert_eq!(series_reason(&format!("{verb}-x-01")), Ok(()));
    }
    for other in ["adds-x", "delete-x", "x"] {
        assert_eq!(
            standalone_reason(other),
            Err("must start with a verb prefix: add-, update-, refactor-, remove- or fix-".into())
        );
    }
    assert_eq!(
        standalone_reason("add-x--y"),
        Err("must be kebab-case: lowercase [a-z0-9] segments joined by single hyphens".into())
    );
    assert_eq!(standalone_reason(""), Err("empty change id".into()));
    assert_eq!(
        standalone_reason("add-x-7"),
        Err(
            "ends in a number (-7); ordinals are only for series members (--series), as -NN".into()
        )
    );
}

#[test]
fn a_series_id_ends_in_a_word_and_a_member_in_a_two_digit_ordinal() {
    assert_eq!(series_id_reason("add-x"), Ok(()));
    assert_eq!(
        series_id_reason("add-x-7"),
        Err("ends in a number (-7); a series id cannot end in a number".into())
    );
    assert_eq!(
        series_id_reason("x"),
        Err("must start with a verb prefix: add-, update-, refactor-, remove- or fix-".into())
    );
    assert!(ORDINAL.is_match("add-x-01"));
    assert!(!ORDINAL.is_match("add-x-1"));
}

#[test]
fn a_project_key_is_letters_digits_and_hyphens() {
    for valid in ["p", "-Users-me-repo", "A-1"] {
        assert_eq!(project_reason(valid), Ok(()), "{valid}");
    }
    for invalid in ["", "a/b", "a_b", "a.b", "a b"] {
        assert_eq!(project_reason(invalid), Err(PROJECT_REASON), "{invalid}");
    }
}

#[test]
fn a_change_id_parses_from_today_s_valid_ids_and_refuses_with_today_s_reason() {
    for valid in ["a", "add-x-01", &"a".repeat(200)] {
        assert_eq!(
            ChangeId::parse(valid).map(|id| id.to_string()),
            Ok(valid.to_string())
        );
    }
    assert_eq!(ChangeId::parse(""), Err("must not be empty"));
    assert_eq!(
        ChangeId::parse(&"a".repeat(201)),
        Err("must be at most 200 characters")
    );
    for invalid in ["Add-x", "a_b", "a--b", "-a", "a\u{0}b"] {
        assert_eq!(ChangeId::parse(invalid), Err(CHANGE_ID_REASON), "{invalid}");
    }
}

#[test]
fn a_project_key_parses_from_today_s_valid_keys_and_refuses_with_today_s_reason() {
    for valid in ["p", "-Users-me-My-Repo-v2", &"a".repeat(200)] {
        assert_eq!(
            ProjectKey::parse(valid).map(|k| k.to_string()),
            Ok(valid.to_string())
        );
    }
    for invalid in ["", "a/b", "My_Repo.v2", &"a".repeat(201)] {
        assert_eq!(ProjectKey::parse(invalid), Err(PROJECT_REASON), "{invalid}");
    }
    assert_eq!(
        parse_project_key("a/b").map_err(|e| e.to_string()),
        Err(format!("invalid project 'a/b': {PROJECT_REASON}"))
    );
}

#[test]
fn a_project_key_from_a_root_replaces_every_other_character_and_refuses_over_200() {
    assert_eq!(
        ProjectKey::from_root("/Users/me/My Repo.v2"),
        Ok(ProjectKey::of("-Users-me-My-Repo-v2"))
    );
    assert_eq!(
        ProjectKey::from_root(&format!("/{}", "a".repeat(199))),
        Ok(ProjectKey::of(&format!("-{}", "a".repeat(199))))
    );
    assert_eq!(
        ProjectKey::from_root(&format!("/{}", "a".repeat(200))),
        Err("is longer than 200 characters")
    );
}

#[test]
fn workflow_and_prompt_names_parse_by_the_name_grammar() {
    for valid in ["a", "add-x", "v2-plan-3"] {
        assert_eq!(
            WorkflowName::parse(valid).map(|n| n.to_string()),
            Ok(valid.to_string())
        );
        assert_eq!(
            PromptName::parse(valid).map(|n| n.to_string()),
            Ok(valid.to_string())
        );
    }
    for invalid in ["", "-a", "a-", "a--b", "A", "a_b", "a.b", "a b"] {
        assert!(WorkflowName::parse(invalid).is_err(), "{invalid}");
        assert!(PromptName::parse(invalid).is_err(), "{invalid}");
    }
    assert_eq!(
        parse_workflow_name("a\nB").map_err(|e| e.to_string()),
        Err("invalid workflow name 'a\\nB'".to_string())
    );
}

#[test]
fn an_identifier_serializes_and_displays_as_its_plain_string() {
    assert_eq!(
        serde_json::json!(ChangeId::of("add-x")),
        serde_json::json!("add-x")
    );
    assert_eq!(
        serde_json::json!(ProjectKey::of("-p")),
        serde_json::json!("-p")
    );
    assert_eq!(
        serde_json::json!(WorkflowName::of("agents")),
        serde_json::json!("agents")
    );
    assert_eq!(
        serde_json::json!(PromptName::of("implement")),
        serde_json::json!("implement")
    );
    assert_eq!(format!("{}", ProjectKey::of("-p")), "-p");
}

#[test]
fn a_step_file_name_carries_its_kind_and_shows_as_the_plain_name() {
    let w = StepFileName::parse(Kind::Workflows, "agents").expect("workflow");
    assert_eq!(w.kind(), Kind::Workflows);
    assert_eq!(w.workflow(), Some(&WorkflowName::of("agents")));
    assert_eq!(w.prompt(), None);
    let p = StepFileName::parse(Kind::Prompts, "implement").expect("prompt");
    assert_eq!(p.kind(), Kind::Prompts);
    assert_eq!(p.prompt(), Some(&PromptName::of("implement")));
    assert_eq!(p.workflow(), None);
    assert_eq!(
        (w.as_str(), p.to_string()),
        ("agents", "implement".to_string())
    );
    assert_eq!(serde_json::json!(p), serde_json::json!("implement"));
    assert!(StepFileName::parse(Kind::Prompts, "Bad").is_err());
}

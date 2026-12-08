use super::{
    Kind, ProjectKey, PromptName, StepFileName, WorkflowName, is_name, parse_project_key,
    parse_workflow_name, project_reason,
};

const PROJECT_REASON: &str = "must be letters, digits and \"-\", at most 200 characters";

#[test]
fn project_reason_rejects_a_nul_byte_and_accepts_allowlisted_keys() {
    assert_eq!(project_reason("a\u{0}b"), Err(PROJECT_REASON));
    assert_eq!(project_reason("-Users-me-My-Repo-v2"), Ok(()));
    assert_eq!(project_reason("My_Repo.v2"), Err(PROJECT_REASON));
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
fn a_project_key_is_letters_digits_and_hyphens() {
    for valid in ["p", "-Users-me-repo", "A-1"] {
        assert_eq!(project_reason(valid), Ok(()), "{valid}");
    }
    for invalid in ["", "a/b", "a_b", "a.b", "a b"] {
        assert_eq!(project_reason(invalid), Err(PROJECT_REASON), "{invalid}");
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

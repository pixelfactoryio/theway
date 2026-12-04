//! The request bodies: each edit kind, the settings, the bodies of the file routes, and what each refuses.

use serde::de::DeserializeOwned;
use serde_json::{Value as Json, json};

use crate::dashboard::requests::{
    ChangeFileBody, CheckBody, EditBody, FieldValue, InputKey, NewFileBody, PromptKey, RestoreBody,
    SaveBody, Settings, StepKey, TextBody, WorkflowEdit, WorkflowKey, decode,
};
use crate::ids::Kind;

fn read<T: DeserializeOwned>(body: &Json) -> Option<T> {
    decode(body.to_string().as_bytes()).ok()
}

/// The edit of a body holding `edit`, its post-checks applied.
fn edit(edit: Json) -> Option<WorkflowEdit> {
    read::<EditBody>(&json!({ "project": null, "name": "w", "text": "", "edit": edit }))
        .and_then(|b| b.checked().ok())
        .map(|b| b.edit)
}

fn key(name: &str, project: Option<&str>) -> PromptKey {
    PromptKey {
        name: name.to_string(),
        project: project.map(str::to_string),
    }
}

#[test]
fn each_edit_kind_reads_its_own_fields_and_ignores_others() {
    let valid = [
        (
            json!({ "kind": "add-step", "at": 0, "prompt": { "name": "fix", "project": "-p" } }),
            WorkflowEdit::AddStep {
                at: 0,
                prompt: key("fix", Some("-p")),
            },
        ),
        (
            json!({ "kind": "move-step", "index": 1, "delta": -1 }),
            WorkflowEdit::MoveStep {
                index: 1,
                delta: -1,
            },
        ),
        (
            json!({ "kind": "remove-step", "index": 1, "extra": true }),
            WorkflowEdit::RemoveStep { index: 1 },
        ),
        (
            json!({ "kind": "step-prompt", "index": 0, "prompt": { "name": "fix", "project": null, "x": 1 } }),
            WorkflowEdit::StepPrompt {
                index: 0,
                prompt: key("fix", None),
            },
        ),
        (
            json!({ "kind": "step-key", "index": 0, "key": "runs-on", "value": "session" }),
            WorkflowEdit::StepKey {
                index: 0,
                key: StepKey::RunsOn,
                value: Some("session".to_string()),
            },
        ),
        (
            json!({ "kind": "step-with", "index": 0, "name": "a", "value": "b", "required": true }),
            WorkflowEdit::StepWith {
                index: 0,
                name: "a".to_string(),
                value: "b".to_string(),
                required: true,
            },
        ),
        (
            json!({ "kind": "matrix", "index": 0, "on": false }),
            WorkflowEdit::Matrix {
                index: 0,
                on: false,
            },
        ),
        (
            json!({ "kind": "matrix-key", "index": 0, "name": "item" }),
            WorkflowEdit::MatrixKey {
                index: 0,
                name: "item".to_string(),
            },
        ),
        (
            json!({ "kind": "matrix-values", "index": 0, "values": ["a", "b"] }),
            WorkflowEdit::MatrixValues {
                index: 0,
                values: vec!["a".to_string(), "b".to_string()],
            },
        ),
        (
            json!({ "kind": "on-fail", "index": 0, "prompt": { "name": "fix", "project": null } }),
            WorkflowEdit::OnFail {
                index: 0,
                prompt: Some(key("fix", None)),
            },
        ),
        (
            json!({ "kind": "on-fail-with", "index": 0, "name": "a", "value": "", "required": false }),
            WorkflowEdit::OnFailWith {
                index: 0,
                name: "a".to_string(),
                value: String::new(),
                required: false,
            },
        ),
        (
            json!({ "kind": "on-fail-model", "index": 0, "value": "opus" }),
            WorkflowEdit::OnFailModel {
                index: 0,
                value: Some("opus".to_string()),
            },
        ),
        (
            json!({ "kind": "tries", "index": 0, "tries": 3 }),
            WorkflowEdit::Tries {
                index: 0,
                tries: Some(3),
            },
        ),
        (
            json!({ "kind": "workflow-key", "key": "description", "value": "d" }),
            WorkflowEdit::WorkflowKey {
                key: WorkflowKey::Description,
                value: "d".to_string(),
            },
        ),
        (
            json!({ "kind": "default", "on": true }),
            WorkflowEdit::Default { on: true },
        ),
        (
            json!({ "kind": "add-input", "extra": 1 }),
            WorkflowEdit::AddInput,
        ),
        (
            json!({ "kind": "rename-input", "from": "a", "to": "b" }),
            WorkflowEdit::RenameInput {
                from: "a".to_string(),
                to: "b".to_string(),
            },
        ),
        (
            json!({ "kind": "remove-input", "name": "a" }),
            WorkflowEdit::RemoveInput {
                name: "a".to_string(),
            },
        ),
        (
            json!({ "kind": "input-field", "name": "a", "key": "required", "value": true }),
            WorkflowEdit::InputField {
                name: "a".to_string(),
                key: InputKey::Required,
                value: FieldValue::Bool(true),
            },
        ),
        (
            json!({ "kind": "input-field", "name": "a", "key": "type", "value": "change" }),
            WorkflowEdit::InputField {
                name: "a".to_string(),
                key: InputKey::Type,
                value: FieldValue::Text("change".to_string()),
            },
        ),
    ];
    for (body, expected) in valid {
        assert_eq!(edit(body.clone()), Some(expected), "{body}");
    }
}

#[test]
fn each_edit_kind_refuses_a_missing_field_or_one_of_another_type() {
    let invalid = [
        json!({ "kind": "add-step", "at": "0", "prompt": { "name": "fix", "project": null } }),
        json!({ "kind": "add-step", "at": 0, "prompt": "fix" }),
        json!({ "kind": "move-step", "index": 1, "delta": 2 }),
        json!({ "kind": "move-step", "index": 1, "delta": 0 }),
        json!({ "kind": "remove-step", "index": 1.5 }),
        json!({ "kind": "step-prompt", "index": 0 }),
        json!({ "kind": "step-key", "index": 0, "key": "uses", "value": "x" }),
        json!({ "kind": "step-with", "index": 0, "name": "a", "value": "b" }),
        json!({ "kind": "matrix", "index": 0, "on": "yes" }),
        json!({ "kind": "matrix-key", "index": 0, "name": 1 }),
        json!({ "kind": "matrix-values", "index": 0, "values": ["a", 1] }),
        json!({ "kind": "on-fail", "index": 0, "prompt": "fix" }),
        json!({ "kind": "on-fail-with", "index": 0, "name": "a", "value": 1, "required": false }),
        json!({ "kind": "on-fail-model", "index": 0, "value": 1 }),
        json!({ "kind": "tries", "index": 0, "tries": "3" }),
        json!({ "kind": "workflow-key", "key": "version", "value": "d" }),
        json!({ "kind": "default" }),
        json!({ "kind": "rename-input", "from": "a" }),
        json!({ "kind": "remove-input" }),
        json!({ "kind": "input-field", "name": "a", "key": "required", "value": 1 }),
        json!({ "kind": "toString" }),
        json!({ "index": 0 }),
        json!([]),
    ];
    for body in invalid {
        assert_eq!(edit(body.clone()), None, "{body}");
    }
}

#[test]
fn a_fractional_tries_is_refused_a_whole_one_written_as_an_integer_is_read() {
    assert_eq!(
        edit(json!({ "kind": "tries", "index": 0, "tries": 2.5 })),
        None
    );
    assert_eq!(
        edit(json!({ "kind": "tries", "index": 0, "tries": 11 })),
        Some(WorkflowEdit::Tries {
            index: 0,
            tries: Some(11)
        })
    );
}

#[test]
fn each_present_but_nullable_field_is_refused_when_missing_and_read_as_none_when_null() {
    // A prompt's `project`.
    assert_eq!(
        edit(json!({ "kind": "add-step", "at": 0, "prompt": { "name": "fix" } })),
        None
    );
    // The on-fail's `prompt`, `value` and `tries`.
    assert_eq!(edit(json!({ "kind": "on-fail", "index": 0 })), None);
    assert_eq!(
        edit(json!({ "kind": "on-fail", "index": 0, "prompt": null })),
        Some(WorkflowEdit::OnFail {
            index: 0,
            prompt: None
        })
    );
    assert_eq!(
        edit(json!({ "kind": "step-key", "index": 0, "key": "model" })),
        None
    );
    assert_eq!(
        edit(json!({ "kind": "step-key", "index": 0, "key": "model", "value": null })),
        Some(WorkflowEdit::StepKey {
            index: 0,
            key: StepKey::Model,
            value: None
        })
    );
    assert_eq!(edit(json!({ "kind": "on-fail-model", "index": 0 })), None);
    assert_eq!(
        edit(json!({ "kind": "on-fail-model", "index": 0, "value": null })),
        Some(WorkflowEdit::OnFailModel {
            index: 0,
            value: None
        })
    );
    assert_eq!(edit(json!({ "kind": "tries", "index": 0 })), None);
    assert_eq!(
        edit(json!({ "kind": "tries", "index": 0, "tries": null })),
        Some(WorkflowEdit::Tries {
            index: 0,
            tries: None
        })
    );
    // A body's `project` and `base`.
    let check = |body: Json| read::<CheckBody>(&body).map(|b| (b.kind, b.project));
    assert_eq!(
        check(json!({ "kind": "workflows", "name": "a", "text": "x" })),
        None
    );
    assert_eq!(
        check(json!({ "kind": "prompts", "project": null, "name": "a", "text": "x" })),
        Some((Kind::Prompts, None))
    );
    assert!(
        read::<EditBody>(&json!({ "name": "w", "text": "", "edit": { "kind": "add-input" } }))
            .is_none()
    );
    assert!(read::<SaveBody>(&json!({ "text": "x" })).is_none());
    assert_eq!(
        read::<SaveBody>(&json!({ "text": "x", "base": null })).map(|b| b.base),
        Some(None)
    );
    assert!(read::<RestoreBody>(&json!({})).is_none());
    assert_eq!(
        read::<RestoreBody>(&json!({ "base": "v" })).map(|b| b.base),
        Some(Some("v".to_string()))
    );
}

#[test]
fn a_body_that_is_not_an_object_of_its_route_s_shape_is_refused() {
    assert!(decode::<TextBody>(b"{").is_err());
    assert!(decode::<TextBody>(b"null").is_err());
    assert!(decode::<TextBody>(br#"["x"]"#).is_err());
    assert!(decode::<ChangeFileBody>(br#"["x", "v"]"#).is_err());
    assert!(decode::<ChangeFileBody>(br#"{ "text": "x" }"#).is_err());
    assert!(decode::<ChangeFileBody>(br#"{ "text": "x", "base": 1 }"#).is_err());
    assert_eq!(
        decode::<ChangeFileBody>(br#"{ "text": "x", "base": null }"#).map(|b| b.base),
        Ok(None)
    );
    assert_eq!(
        decode::<ChangeFileBody>(br#"{ "text": "x", "base": "v" }"#).map(|b| b.base),
        Ok(Some("v".to_string()))
    );
    assert_eq!(
        decode::<TextBody>(br#" { "text": "x" }"#).map(|b| b.text),
        Ok("x".to_string())
    );
    assert!(read::<NewFileBody>(&json!({ "kind": "changes", "description": "" })).is_none());
    assert_eq!(
        read::<NewFileBody>(&json!({ "kind": "workflows", "description": "" })).map(|b| b.kind),
        Some(Kind::Workflows)
    );
    let refused = decode::<TextBody>(b"{").unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.body),
        (400, json!({ "error": "invalid body" }))
    );
}

fn settings() -> Json {
    json!({
        "pinned": ["project:-a", "group:work"],
        "groups": [{ "id": "work", "name": "  Work  ", "projects": ["-a", "-b"] }],
        "recent": ["project:-b", "group:work"],
        "dismissed": ["suggest:-a,-b"],
    })
}

fn validated(body: &Json) -> Option<Json> {
    read::<Settings>(body)
        .and_then(Settings::validate)
        .map(|s| json!(s))
}

#[test]
fn settings_are_read_with_their_names_trimmed_in_the_schema_s_order() {
    let saved = validated(&settings()).expect("valid settings");
    assert_eq!(
        saved,
        json!({
            "pinned": ["project:-a", "group:work"],
            "groups": [{ "id": "work", "name": "Work", "projects": ["-a", "-b"] }],
            "recent": ["project:-b", "group:work"],
            "dismissed": ["suggest:-a,-b"],
        })
    );
    assert_eq!(
        serde_json::to_string(&saved).unwrap(),
        r#"{"pinned":["project:-a","group:work"],"groups":[{"id":"work","name":"Work","projects":["-a","-b"]}],"recent":["project:-b","group:work"],"dismissed":["suggest:-a,-b"]}"#
    );
    let forty = format!("group:{}", "\u{1F600}".repeat(40));
    let mut edge = settings();
    edge["recent"] = json!([forty]);
    assert!(validated(&edge).is_some());
}

#[test]
fn settings_with_a_missing_or_unknown_field_or_breaking_a_rule_are_refused() {
    let with = |key: &str, value: Json| {
        let mut s = settings();
        s[key] = value;
        s
    };
    let group = |id: &str, projects: Json| json!({ "id": id, "name": id, "projects": projects });
    let mut missing = settings();
    missing.as_object_mut().unwrap().remove("dismissed");
    let mut missing_group_field = settings();
    missing_group_field["groups"][0]
        .as_object_mut()
        .unwrap()
        .remove("projects");
    let invalid = [
        missing,
        missing_group_field,
        with("extra", json!(true)),
        with(
            "groups",
            json!([{ "id": "g", "name": "g", "projects": [], "color": "red" }]),
        ),
        with(
            "groups",
            json!([group("a", json!(["-a"])), group("b", json!(["-b", "-a"]))]),
        ),
        with(
            "recent",
            json!(
                (0..11)
                    .map(|i| format!("project:-p{i}"))
                    .collect::<Vec<_>>()
            ),
        ),
        with(
            "pinned",
            json!(
                (0..51)
                    .map(|i| format!("project:-p{i}"))
                    .collect::<Vec<_>>()
            ),
        ),
        with(
            "groups",
            json!(
                (0..51)
                    .map(|i| group(&format!("g{i}"), json!([])))
                    .collect::<Vec<_>>()
            ),
        ),
        with(
            "dismissed",
            json!((0..201).map(|i| format!("s{i}")).collect::<Vec<_>>()),
        ),
        with(
            "groups",
            json!([{ "id": "g", "name": "   ", "projects": [] }]),
        ),
        with(
            "groups",
            json!([{ "id": "g", "name": "n".repeat(81), "projects": [] }]),
        ),
        with("groups", json!([group(&"g".repeat(81), json!([]))])),
        with("groups", json!([group("", json!([]))])),
        with("groups", json!([group("g", json!([""]))])),
        with(
            "groups",
            json!([group("g", json!(["-a"])), group("g", json!(["-b"]))]),
        ),
        with("pinned", json!(["project:-a", "project:-a"])),
        with("recent", json!(["-a"])),
        with("recent", json!(["group:a\u{2028}b"])),
        with(
            "pinned",
            json!([format!("group:{}", "\u{1F600}".repeat(41))]),
        ),
        with("dismissed", json!([1])),
        json!([]),
    ];
    for body in invalid {
        assert_eq!(validated(&body), None, "{body}");
    }
}

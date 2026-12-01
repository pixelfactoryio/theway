use crate::dashboard::view::{PromptKey, WorkflowEdit, workflow_edit_of};
use serde_json::json;

#[test]
fn workflow_edit_of_keeps_an_edit_s_own_fields_only_and_reads_a_prompt_as_its_name_and_project() {
    assert_eq!(
        workflow_edit_of(&json!({ "kind": "remove-step", "index": 1, "extra": true })),
        Some(WorkflowEdit::RemoveStep { index: 1 })
    );
    assert_eq!(
        workflow_edit_of(
            &json!({ "kind": "on-fail", "index": 0, "prompt": { "name": "fix", "project": null, "x": 1 } })
        ),
        Some(WorkflowEdit::OnFail {
            index: 0,
            prompt: Some(PromptKey {
                name: "fix".to_string(),
                project: None
            }),
        })
    );
    assert_eq!(
        workflow_edit_of(&json!({ "kind": "on-fail", "index": 0, "prompt": null })),
        Some(WorkflowEdit::OnFail {
            index: 0,
            prompt: None
        })
    );
    assert_eq!(
        workflow_edit_of(&json!({ "kind": "step-key", "index": 0, "key": "uses", "value": "x" })),
        None
    );
    assert_eq!(workflow_edit_of(&json!({ "kind": "toString" })), None);
    assert_eq!(workflow_edit_of(&json!([])), None);
}

//! The ports of `workflowEditOf` (`test/dashboard-workflow-routes.test.ts`) and of `lineOfPath`
//! (`test/dashboard-files.test.ts`).

use serde_json::json;
use theway::dashboard::files::line_of_path;
use theway::dashboard::view::{PromptKey, WorkflowEdit, workflow_edit_of};
use theway::text::path_segments;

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

#[test]
fn a_list_item_s_line_is_its_dash_past_comments_between_the_dash_and_the_item() {
    let at = |text: &str, path: &str| line_of_path(text, &path_segments(path));
    assert_eq!(
        at("version: x\nsteps:\n  - # first\n    uses: a\n", "steps[0]"),
        Some(3)
    );
    assert_eq!(
        at(
            "version: x\nsteps:\n  - # one\n    # two\n    uses: a\n",
            "steps[0]"
        ),
        Some(3)
    );
    assert_eq!(
        at("version: x\nsteps:\n  - uses: a\n  - uses: b\n", "steps[1]"),
        Some(4)
    );
}

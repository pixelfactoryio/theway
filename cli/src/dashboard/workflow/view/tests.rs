//! The view of a workflow's text.

use crate::dashboard::find_prompt::{PromptHead, RemoteHeads};
use crate::dashboard::view::workflow_view;
use crate::ids::PromptName;
use crate::yaml::text::PARSES;

#[test]
fn a_workflow_view_parses_its_text_once() {
    let text = "version: theway.workflow/v1beta1\ndescription: d\nruns-on: agents\ninputs:\n  a:\n    description: x\nsteps:\n  - uses: prompts/a.md\n  - uses: prompts/b.md\n    on-fail: prompts/a.md\n    tries: 2\n  - uses: prompts/c.md\n    matrix:\n      item: [x, y]\n";
    let prompts: Vec<PromptHead> = ["a", "b", "c"]
        .into_iter()
        .map(|name| PromptHead {
            name: PromptName::of(name),
            project: None,
            description: None,
            model: None,
            inputs: Vec::new(),
        })
        .collect();
    let before = PARSES.with(|n| n.get());
    let view = workflow_view(
        text,
        &["steps[1]: x".to_string()],
        &prompts,
        &RemoteHeads::new(),
        None,
    );
    assert_eq!(PARSES.with(|n| n.get()) - before, 1);
    assert_eq!(view["steps"].as_array().map(Vec::len), Some(3));
    assert_eq!(view["drawing"]["steps"][2]["index"], 2);
    assert_eq!(view["steps"][1]["tries"], 2);
}

#[test]
fn a_view_flags_each_remote_step_and_on_fail_and_gives_the_root_uses_of_a_pointer() {
    let text = "version: theway.workflow/v1beta1\nsteps:\n  - uses: acme/tools/prompts/review.md@v1\n    on-fail: prompts/a.md\n    tries: 2\n  - uses: prompts/a.md\n    on-fail:\n      uses: acme/tools/prompts/fix.md@main\n    tries: 2\n  - uses: acme/tools/review.md\n";
    let view = workflow_view(text, &[], &[], &RemoteHeads::new(), None);
    let flags: Vec<_> = view["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| serde_json::json!([s["remote"], s["onFail"]["remote"], s["onFail"]["value"]]))
        .collect();
    assert_eq!(
        serde_json::json!(flags),
        serde_json::json!([
            [true, false, "a"],
            [false, true, "acme/tools/prompts/fix.md@main"],
            [false, null, null]
        ])
    );
    assert_eq!(view["uses"], serde_json::Value::Null);

    let pointer = "version: theway.workflow/v1beta1\nuses: acme/tools/workflows/ship.yaml@v1\nwith:\n  change: x\n";
    let view = workflow_view(pointer, &[], &[], &RemoteHeads::new(), None);
    assert_eq!(
        serde_json::json!([view["uses"], view["steps"], view["drawing"]["steps"]]),
        serde_json::json!(["acme/tools/workflows/ship.yaml@v1", [], []])
    );
    // A root `uses` off the remote workflow form is not a pointer.
    let bad = "version: theway.workflow/v1beta1\nuses: workflows/ship.yaml\n";
    assert_eq!(
        workflow_view(bad, &[], &[], &RemoteHeads::new(), None)["uses"],
        serde_json::Value::Null
    );
}

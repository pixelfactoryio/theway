//! The view of a workflow's text.

use crate::dashboard::find_prompt::PromptHead;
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
    let view = workflow_view(text, &["steps[1]: x".to_string()], &prompts, None);
    assert_eq!(PARSES.with(|n| n.get()) - before, 1);
    assert_eq!(view["steps"].as_array().map(Vec::len), Some(3));
    assert_eq!(view["drawing"]["steps"][2]["index"], 2);
    assert_eq!(view["steps"][1]["tries"], 2);
}

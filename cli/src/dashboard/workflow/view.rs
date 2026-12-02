//! A workflow's text as its page shows it.

use serde_json::{Value as Json, json};

use crate::dashboard::find_prompt::PromptHead;
use crate::yaml_text::Doc;

use super::draw::{draw_workflow, is_default_text};
use super::form::{step_form, workflow_form};

/// The view of a workflow's text: `lines` are its check lines (each without its own file's prefix), `prompts` the
/// prompts of every scope, `project` the workflow's project (`None` for a global one).
pub fn workflow_view(
    text: &str,
    lines: &[String],
    prompts: &[PromptHead],
    project: Option<&str>,
) -> Json {
    let drawn = draw_workflow(text, lines, prompts, project);
    let steps: Vec<Json> = match &drawn {
        Ok(d) => d["steps"]
            .as_array()
            .map(|steps| {
                steps
                    .iter()
                    .map(|s| {
                        let index = s["index"].as_u64().unwrap_or(0) as usize;
                        step_form(text, index, prompts, project)
                            .unwrap_or_else(|| json!({ "valid": false }))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let (drawing, reason) = match drawn {
        Ok(d) => (d, Json::Null),
        Err(r) => (Json::Null, Json::String(r)),
    };
    json!({
        "drawing": drawing,
        "reason": reason,
        "default": is_default_text(text),
        "anchors": Doc::has_anchors(text),
        "form": workflow_form(text),
        "steps": steps,
    })
}

#[cfg(test)]
mod tests;

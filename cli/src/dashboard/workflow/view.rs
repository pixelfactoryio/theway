//! A workflow's text as its page shows it.

use serde_json::{Value as Json, json};

use crate::dashboard::find_prompt::PromptHead;
use crate::ids::ProjectKey;
use crate::yaml::text::Doc;

use super::draw::{draw_workflow, is_default_text};
use super::form::{step_form, workflow_form};

/// The view of a workflow's text, parsed once: `lines` are its check lines (each without its own file's prefix), `prompts` the
/// prompts of every scope, `project` the workflow's project (`None` for a global one).
pub fn workflow_view(
    text: &str,
    lines: &[String],
    prompts: &[PromptHead],
    project: Option<&ProjectKey>,
) -> Json {
    let doc = Doc::parse(text);
    let drawn = draw_workflow(&doc, lines, prompts, project);
    let steps: Vec<Json> = match &drawn {
        Ok(d) => d["steps"]
            .as_array()
            .map(|steps| {
                steps
                    .iter()
                    .enumerate()
                    .map(|(index, _)| {
                        step_form(&doc, index, prompts, project)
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
        "default": is_default_text(&doc),
        "anchors": Doc::has_anchors(text),
        "form": workflow_form(&doc),
        "steps": steps,
    })
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

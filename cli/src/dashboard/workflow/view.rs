//! A workflow's text as its page shows it.

use serde_json::{Value as Json, json};

use crate::dashboard::find_prompt::{PromptHead, RemoteHeads};
use crate::ids::ProjectKey;
use crate::language::schema::remote_workflow_ref;
use crate::yaml::text::{Doc, Node};

use super::draw::{draw_workflow, is_default_text};
use super::form::{step_form, workflow_form};

/// The root `uses` of a workflow's parsed text when it names a workflow of another repository, else `None`.
fn pointer_uses(doc: &Doc<'_>) -> Option<String> {
    let uses = doc.root.as_ref()?.get("uses").and_then(Node::str)?;
    remote_workflow_ref(uses).map(|_| uses.to_string())
}

/// The view of a workflow's text, parsed once: `lines` are its check lines (each without its own file's prefix), `prompts` the
/// prompts of every scope, `remote` the remote prompts the lock resolves, `project` the workflow's project (`None` for a
/// global one).
pub fn workflow_view(
    text: &str,
    lines: &[String],
    prompts: &[PromptHead],
    remote: &RemoteHeads,
    project: Option<&ProjectKey>,
) -> Json {
    let doc = Doc::parse(text);
    let drawn = draw_workflow(&doc, lines, prompts, remote, project);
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
        "uses": pointer_uses(&doc),
    })
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

//! The prompts of the prompts list as a workflow's view and edits read them, and finding one in a workflow's context.

use serde::Serialize;
use std::collections::HashMap;

use crate::ids::{ProjectKey, PromptName};

/// One input of a prompt's header, in the header's order.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PromptInputRow {
    pub name: String,
    pub required: bool,
    pub default: Option<String>,
    pub description: String,
}

/// What reading a workflow needs of a prompt: its name, project and header fields.
#[derive(Clone, Debug, PartialEq)]
pub struct PromptHead {
    pub name: PromptName,
    pub project: Option<ProjectKey>,
    pub description: Option<String>,
    pub model: Option<String>,
    pub inputs: Vec<PromptInputRow>,
}

/// What a card shows of a remote prompt: its header's description and model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteHead {
    pub description: Option<String>,
    pub model: Option<String>,
}

/// The remote prompts a workflow names that the lock resolves, by their `uses` as written.
pub type RemoteHeads = HashMap<String, RemoteHead>;

/// The prompt of `name` in a workflow's context: its project's own when it has one, else the global one. `project`
/// and `name` are values a client or a document gives, matched as written: one no row has matches none.
pub fn find_prompt<'a>(
    prompts: &'a [PromptHead],
    project: Option<&str>,
    name: &str,
) -> Option<&'a PromptHead> {
    project
        .and_then(|p| {
            prompts.iter().find(|x| {
                x.name.as_str() == name && x.project.as_ref().map(ProjectKey::as_str) == Some(p)
            })
        })
        .or_else(|| {
            prompts
                .iter()
                .find(|x| x.name.as_str() == name && x.project.is_none())
        })
}

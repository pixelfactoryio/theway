//! The prompts of the prompts list as a workflow's view and edits read them, and finding one in a workflow's context.

use serde_json::{Value as Json, json};

/// One input of a prompt's header, in the header's order.
#[derive(Clone, Debug, PartialEq)]
pub struct PromptInputRow {
    pub name: String,
    pub required: bool,
    pub default: Option<String>,
    pub description: String,
}

impl PromptInputRow {
    pub fn to_json(&self) -> Json {
        json!({
            "name": self.name,
            "required": self.required,
            "default": self.default,
            "description": self.description,
        })
    }
}

/// What reading a workflow needs of a prompt: its name, project and header fields.
#[derive(Clone, Debug, PartialEq)]
pub struct PromptHead {
    pub name: String,
    pub project: Option<String>,
    pub description: Option<String>,
    pub model: Option<String>,
    pub inputs: Vec<PromptInputRow>,
}

/// The prompt of `name` in a workflow's context: its project's own when it has one, else the global one.
pub fn find_prompt<'a>(
    prompts: &'a [PromptHead],
    project: Option<&str>,
    name: &str,
) -> Option<&'a PromptHead> {
    project
        .and_then(|p| {
            prompts
                .iter()
                .find(|x| x.name == name && x.project.as_deref() == Some(p))
        })
        .or_else(|| {
            prompts
                .iter()
                .find(|x| x.name == name && x.project.is_none())
        })
}

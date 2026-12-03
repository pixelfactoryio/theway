//! Editing a workflow's text from its page: each edit loads the text with yaml-edit, changes the nodes it names and
//! prints it again, so every other byte (comments, blank lines, quoting) stays as written. A move or a remove in a
//! block `steps` list moves or removes the item's lines with the comments directly above it. Every edited text is read
//! again by saphyr: one it refuses gives the input text back.

mod inputs;
mod matrix;
mod node;
mod on_fail;
mod steps;
mod with;

use std::str::FromStr;
use yaml_edit::{Mapping, YamlFile};

use crate::dashboard::find_prompt::PromptHead;
use crate::ids::ProjectKey;
use crate::yaml::text::{Value, parse_yaml};

use crate::dashboard::requests::{PromptKey, WorkflowEdit};

use inputs::{add_input, remove_input, rename_input, set_input_field};
use matrix::{rename_matrix_key, set_matrix, set_matrix_values};
use node::{set_raw, set_str};
use on_fail::{set_on_fail, set_on_fail_model, set_on_fail_with, set_tries};
use steps::{add_step, change_step_prompt, move_step, remove_step, set_step_key, set_step_with};

/// An edit that cannot apply: the text stays as it was.
#[derive(Debug)]
pub struct NoEdit;

/// Whether `text`'s first line break is `\r\n`.
fn crlf(text: &str) -> bool {
    matches!(text.find('\n'), Some(at) if at > 0 && text.as_bytes()[at - 1] == b'\r')
}

/// `text` changed by `change`: loaded with yaml-edit, changed, printed; or the text `change` returns itself. A text
/// that does not parse or whose root is not a map, a change that refuses or prints the text unchanged, or a result
/// saphyr does not read, gives `text` back unchanged. On a `\r\n` text every line break of the result is `\r\n`.
pub fn edit_text(
    text: &str,
    change: impl FnOnce(&YamlFile, &Mapping) -> Result<Option<String>, NoEdit>,
) -> String {
    if !matches!(parse_yaml(text), Ok(Value::Map(_))) {
        return text.to_string();
    }
    let Ok(file) = YamlFile::from_str(text) else {
        return text.to_string();
    };
    let Some(root) = file.document().and_then(|d| d.as_mapping()) else {
        return text.to_string();
    };
    let before = file.to_string();
    let out = match change(&file, &root) {
        Err(NoEdit) => return text.to_string(),
        Ok(Some(t)) => t,
        Ok(None) => file.to_string(),
    };
    if out == before || out == text {
        return text.to_string();
    }
    let out = if crlf(text) {
        out.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        out
    };
    if parse_yaml(&out).is_err() {
        return text.to_string();
    }
    out
}

// -------------------------------------------------------------------------------------------------------------------
// Workflow

/// Sets the workflow's `description` (always written, an empty one as `""`) or `runs-on`.
pub fn set_workflow_key(text: &str, key: &str, value: &str) -> String {
    edit_text(text, |_, root| {
        if let Some(held) = root.get(key)
            && (held.as_mapping().is_some() || held.as_sequence().is_some())
        {
            return Err(NoEdit);
        }
        set_str(root, key, value);
        Ok(None)
    })
}

/// Sets the workflow's `default`: `false` removes the key.
pub fn set_default(text: &str, on: bool) -> String {
    edit_text(text, |_, root| {
        if on {
            set_raw(root, "default", "true");
        } else {
            root.remove("default");
        }
        Ok(None)
    })
}

// -------------------------------------------------------------------------------------------------------------------
// The page's edits

/// `text` with `edit` applied: `text` itself when the edit cannot apply. A prompt is named by its row of `prompts`
/// (its name and project); one that is not listed refuses the edit.
pub fn apply_workflow_edit(text: &str, edit: &WorkflowEdit, prompts: &[PromptHead]) -> String {
    let row = |key: &PromptKey| {
        prompts.iter().find(|p| {
            p.name.as_str() == key.name
                && p.project.as_ref().map(ProjectKey::as_str) == key.project.as_deref()
        })
    };
    match edit {
        WorkflowEdit::AddStep { at, prompt } => match row(prompt) {
            None => text.to_string(),
            Some(p) => add_step(text, *at, p),
        },
        WorkflowEdit::MoveStep { index, delta } => move_step(text, *index, *delta),
        WorkflowEdit::RemoveStep { index } => remove_step(text, *index),
        WorkflowEdit::StepPrompt { index, prompt } => match row(prompt) {
            None => text.to_string(),
            Some(p) => change_step_prompt(text, *index, p),
        },
        WorkflowEdit::StepKey { index, key, value } => {
            set_step_key(text, *index, key.as_str(), value.as_deref())
        }
        WorkflowEdit::StepWith {
            index,
            name,
            value,
            required,
        } => set_step_with(text, *index, name, value, *required),
        WorkflowEdit::Matrix { index, on } => set_matrix(text, *index, *on),
        WorkflowEdit::MatrixKey { index, name } => rename_matrix_key(text, *index, name),
        WorkflowEdit::MatrixValues { index, values } => set_matrix_values(text, *index, values),
        WorkflowEdit::OnFail { index, prompt } => match prompt {
            None => set_on_fail(text, *index, None),
            Some(key) => match row(key) {
                None => text.to_string(),
                Some(p) => set_on_fail(text, *index, Some(p)),
            },
        },
        WorkflowEdit::OnFailWith {
            index,
            name,
            value,
            required,
        } => set_on_fail_with(text, *index, name, value, *required),
        WorkflowEdit::OnFailModel { index, value } => {
            set_on_fail_model(text, *index, value.as_deref())
        }
        WorkflowEdit::Tries { index, tries } => set_tries(text, *index, *tries),
        WorkflowEdit::WorkflowKey { key, value } => set_workflow_key(text, key.as_str(), value),
        WorkflowEdit::Default { on } => set_default(text, *on),
        WorkflowEdit::AddInput => add_input(text),
        WorkflowEdit::RenameInput { from, to } => rename_input(text, from, to),
        WorkflowEdit::RemoveInput { name } => remove_input(text, name),
        WorkflowEdit::InputField { name, key, value } => set_input_field(text, name, *key, value),
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

//! A workflow's text as its page shows it (`workflow_view`), and the page's edits as the server reads them from a
//! request body (`workflow_edit_of`).

use serde_json::{Map, Value as Json, json};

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

/// A prompt of the prompts list, by its name and project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptKey {
    pub name: String,
    pub project: Option<String>,
}

/// A step key the step panel sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKey {
    RunsOn,
    Model,
}

impl StepKey {
    pub fn as_str(self) -> &'static str {
        match self {
            StepKey::RunsOn => "runs-on",
            StepKey::Model => "model",
        }
    }
}

/// A workflow key the workflow panel sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowKey {
    Description,
    RunsOn,
}

impl WorkflowKey {
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowKey::Description => "description",
            WorkflowKey::RunsOn => "runs-on",
        }
    }
}

/// A field of an input declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKey {
    Type,
    Description,
    Required,
    Default,
}

/// An `input-field` value: a string, or a switch.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    Text(String),
    Bool(bool),
}

/// One edit the workflow page makes to a workflow's text; steps are named by their 0-based position.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowEdit {
    AddStep {
        at: i64,
        prompt: PromptKey,
    },
    MoveStep {
        index: i64,
        delta: i64,
    },
    RemoveStep {
        index: i64,
    },
    StepPrompt {
        index: i64,
        prompt: PromptKey,
    },
    StepKey {
        index: i64,
        key: StepKey,
        value: Option<String>,
    },
    StepWith {
        index: i64,
        name: String,
        value: String,
        required: bool,
    },
    Matrix {
        index: i64,
        on: bool,
    },
    MatrixKey {
        index: i64,
        name: String,
    },
    MatrixValues {
        index: i64,
        values: Vec<String>,
    },
    OnFail {
        index: i64,
        prompt: Option<PromptKey>,
    },
    OnFailWith {
        index: i64,
        name: String,
        value: String,
        required: bool,
    },
    OnFailModel {
        index: i64,
        value: Option<String>,
    },
    Tries {
        index: i64,
        tries: Option<f64>,
    },
    WorkflowKey {
        key: WorkflowKey,
        value: String,
    },
    Default {
        on: bool,
    },
    AddInput,
    RenameInput {
        from: String,
        to: String,
    },
    RemoveInput {
        name: String,
    },
    InputField {
        name: String,
        key: InputKey,
        value: FieldValue,
    },
}

/// An integer: a JSON number with no fraction, in the range of `i64`.
fn int(v: Option<&Json>) -> Option<i64> {
    let n = v?.as_number()?;
    if let Some(i) = n.as_i64() {
        return Some(i);
    }
    let f = n.as_f64()?;
    (f.is_finite() && f.fract() == 0.0 && f.abs() < i64::MAX as f64).then_some(f as i64)
}

fn string(v: Option<&Json>) -> Option<String> {
    v?.as_str().map(str::to_string)
}

/// A string or null: `Some(None)` for null.
fn string_or_null(v: Option<&Json>) -> Option<Option<String>> {
    match v? {
        Json::Null => Some(None),
        Json::String(s) => Some(Some(s.clone())),
        _ => None,
    }
}

fn boolean(v: Option<&Json>) -> Option<bool> {
    v?.as_bool()
}

fn prompt(v: Option<&Json>) -> Option<PromptKey> {
    let o = v?.as_object()?;
    let name = o.get("name")?.as_str()?.to_string();
    let project = match o.get("project")? {
        Json::Null => None,
        Json::String(s) => Some(s.clone()),
        _ => return None,
    };
    Some(PromptKey { name, project })
}

/// The edit a request body holds: its `kind` and that kind's fields, each of its type; `None` for any other value.
pub fn workflow_edit_of(body: &Json) -> Option<WorkflowEdit> {
    let o: &Map<String, Json> = body.as_object()?;
    let kind = o.get("kind")?.as_str()?;
    let f = |k: &str| o.get(k);
    let index = || int(f("index"));
    Some(match kind {
        "add-step" => WorkflowEdit::AddStep {
            at: int(f("at"))?,
            prompt: prompt(f("prompt"))?,
        },
        "move-step" => {
            let index = index()?;
            let d = f("delta")?.as_f64()?;
            if d != -1.0 && d != 1.0 {
                return None;
            }
            WorkflowEdit::MoveStep {
                index,
                delta: d as i64,
            }
        }
        "remove-step" => WorkflowEdit::RemoveStep { index: index()? },
        "step-prompt" => WorkflowEdit::StepPrompt {
            index: index()?,
            prompt: prompt(f("prompt"))?,
        },
        "step-key" => {
            let index = index()?;
            let key = match f("key")?.as_str()? {
                "runs-on" => StepKey::RunsOn,
                "model" => StepKey::Model,
                _ => return None,
            };
            WorkflowEdit::StepKey {
                index,
                key,
                value: string_or_null(f("value"))?,
            }
        }
        "step-with" | "on-fail-with" => {
            let index = index()?;
            let name = string(f("name"))?;
            let value = string(f("value"))?;
            let required = boolean(f("required"))?;
            if kind == "step-with" {
                WorkflowEdit::StepWith {
                    index,
                    name,
                    value,
                    required,
                }
            } else {
                WorkflowEdit::OnFailWith {
                    index,
                    name,
                    value,
                    required,
                }
            }
        }
        "matrix" => WorkflowEdit::Matrix {
            index: index()?,
            on: boolean(f("on"))?,
        },
        "matrix-key" => WorkflowEdit::MatrixKey {
            index: index()?,
            name: string(f("name"))?,
        },
        "matrix-values" => {
            let index = index()?;
            let values = f("values")?
                .as_array()?
                .iter()
                .map(|v| v.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()?;
            WorkflowEdit::MatrixValues { index, values }
        }
        "on-fail" => {
            let index = index()?;
            let p = match f("prompt")? {
                Json::Null => None,
                v => Some(prompt(Some(v))?),
            };
            WorkflowEdit::OnFail { index, prompt: p }
        }
        "on-fail-model" => WorkflowEdit::OnFailModel {
            index: index()?,
            value: string_or_null(f("value"))?,
        },
        "tries" => {
            let index = index()?;
            let tries = match f("tries")? {
                Json::Null => None,
                Json::Number(n) => Some(n.as_f64().filter(|x| x.is_finite())?),
                _ => return None,
            };
            WorkflowEdit::Tries { index, tries }
        }
        "workflow-key" => {
            let key = match f("key")?.as_str()? {
                "description" => WorkflowKey::Description,
                "runs-on" => WorkflowKey::RunsOn,
                _ => return None,
            };
            WorkflowEdit::WorkflowKey {
                key,
                value: string(f("value"))?,
            }
        }
        "default" => WorkflowEdit::Default {
            on: boolean(f("on"))?,
        },
        "add-input" => WorkflowEdit::AddInput,
        "rename-input" => WorkflowEdit::RenameInput {
            from: string(f("from"))?,
            to: string(f("to"))?,
        },
        "remove-input" => WorkflowEdit::RemoveInput {
            name: string(f("name"))?,
        },
        "input-field" => {
            let name = string(f("name"))?;
            let key = match f("key")?.as_str()? {
                "type" => InputKey::Type,
                "description" => InputKey::Description,
                "required" => InputKey::Required,
                "default" => InputKey::Default,
                _ => return None,
            };
            let value = match f("value")? {
                Json::String(s) => FieldValue::Text(s.clone()),
                Json::Bool(b) => FieldValue::Bool(*b),
                _ => return None,
            };
            WorkflowEdit::InputField { name, key, value }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests;

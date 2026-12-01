//! The `theway.workflow/v1beta1` vocabulary, the rules every reader of a workflow file shares, and the
//! resolved-document types.

use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

use crate::yaml_text::{Value, key_text};

/// A workflow, step or prompt name: lowercase letters and digits in words separated by single hyphens.
static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]+(-[a-z0-9]+)*$").expect("NAME"));

/// Whether `v` is a workflow, step or prompt name.
pub fn is_name(v: &str) -> bool {
    NAME.is_match(v)
}

/// The models an agent or a model config key may name.
pub const MODELS: [&str; 3] = ["opus", "sonnet", "haiku"];

/// A param name: snake_case.
static PARAM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_]*$").expect("PARAM"));

/// Whether `v` is a param name.
pub fn is_param(v: &str) -> bool {
    PARAM.is_match(v)
}

/// The `version` of a workflow file in this language.
pub const VERSION: &str = "theway.workflow/v1beta1";

/// A reference theway may replace: `${{ inputs.<name> }}` or `${{ matrix.<key> }}`, with an optional space inside
/// each brace pair. Any other `${{ … }}` text is plain text.
pub static REF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\$\{\{ ?(inputs|matrix)\.([^\s}]+) ?\}\}").expect("REF"));

/// A `uses`, `on-fail` or value naming a prompt: `prompts/<name>.md`.
static PROMPT_REF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^prompts/([^/]+)\.md$").expect("PROMPT_REF"));

/// Where a step runs: through an agent, or in the session.
pub const RUNS_ON: [&str; 2] = ["agents", "session"];

/// The types of a workflow input: free text, or a change ID.
pub const WORKFLOW_INPUT_TYPES: [&str; 2] = ["text", "change"];

/// The keys of a workflow file's root map.
pub const WORKFLOW_KEYS: [&str; 6] = [
    "version",
    "description",
    "default",
    "inputs",
    "runs-on",
    "steps",
];
/// The keys of a step map.
pub const STEP_KEYS: [&str; 7] = [
    "uses", "with", "matrix", "on-fail", "tries", "runs-on", "model",
];
/// The keys of an on-fail map.
pub const ON_FAIL_KEYS: [&str; 3] = ["uses", "with", "model"];

/// The reference to prompt `name`: `prompts/<name>.md`.
pub fn prompt_uses(name: &str) -> String {
    format!("prompts/{name}.md")
}

/// The name a value names when it is a prompt reference, else `None`.
pub fn prompt_ref(v: Option<&Value>) -> Option<String> {
    let Some(Value::Str(s)) = v else { return None };
    let m = PROMPT_REF.captures(s)?;
    let name = m.get(1)?.as_str();
    is_name(name).then(|| name.to_string())
}

/// Whether a workflow file's `version` and `default` values set the default: only a file of this version can.
pub fn is_default_workflow(version: Option<&Value>, def: Option<&Value>) -> bool {
    matches!(version, Some(Value::Str(v)) if v == VERSION) && matches!(def, Some(Value::Bool(true)))
}

/// Where a step runs from its `runs-on` value: the workflow's (`workflow`) when it is `None` (no `runs-on` key), the
/// value when it is a member of `RUNS_ON`, else `None`.
pub fn step_runs_on(value: Option<&Value>, workflow: Option<&'static str>) -> Option<&'static str> {
    match value {
        None => workflow,
        Some(v) => runs_on_value(v),
    }
}

/// The member of `RUNS_ON` a value names, else `None`.
pub fn runs_on_value(v: &Value) -> Option<&'static str> {
    match v {
        Value::Str(s) => RUNS_ON.iter().find(|r| *r == s).copied(),
        _ => None,
    }
}

/// A step's matrix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Matrix {
    pub key: String,
    pub values: Vec<String>,
}

/// A step's matrix from its map's entries: exactly one entry, its key a param name, its value a non-empty list of
/// strings; else `None`.
pub fn matrix_of(entries: &[(Value, Value)]) -> Option<Matrix> {
    let [(key, value)] = entries else { return None };
    let name = key_text(key);
    if !is_param(&name) {
        return None;
    }
    let Value::Seq(items) = value else {
        return None;
    };
    if items.is_empty() {
        return None;
    }
    let values = items
        .iter()
        .map(|x| match x {
            Value::Str(s) => Some(s.clone()),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Matrix { key: name, values })
}

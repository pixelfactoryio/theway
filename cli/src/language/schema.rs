//! The `theway.workflow/v1beta1` vocabulary, the rules every reader of a workflow file shares, and the
//! resolved-document types.

use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

use crate::ids::PromptName;
use crate::lock::refs::RepoRef;
use crate::yaml::text::{Value, key_text};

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

/// Where a step runs: in the session, or through an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunsOn {
    Session,
    Agents,
}

impl RunsOn {
    /// The value naming it in a workflow file.
    pub fn as_str(self) -> &'static str {
        match self {
            RunsOn::Session => "session",
            RunsOn::Agents => "agents",
        }
    }
}

/// The type of a workflow input: free text, or a change ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    Text,
    Change,
}

impl InputKind {
    /// The type a `type` value names, `None` for any other value.
    pub fn of(v: &Value) -> Option<InputKind> {
        match v.as_str()? {
            "text" => Some(InputKind::Text),
            "change" => Some(InputKind::Change),
            _ => None,
        }
    }
}

/// The keys of a workflow file's root map.
pub const WORKFLOW_KEYS: [&str; 8] = [
    "version",
    "description",
    "default",
    "uses",
    "with",
    "inputs",
    "runs-on",
    "steps",
];
/// The root keys a workflow that points to another one with `uses` refuses: it takes them from its target.
pub const POINTER_REFUSED_KEYS: [&str; 3] = ["inputs", "runs-on", "steps"];
/// The keys of a step map.
pub const STEP_KEYS: [&str; 7] = [
    "uses", "with", "matrix", "on-fail", "tries", "runs-on", "model",
];
/// The keys of an on-fail map.
pub const ON_FAIL_KEYS: [&str; 3] = ["uses", "with", "model"];

/// The reference to prompt `name`: `prompts/<name>.md`.
pub fn prompt_uses(name: &PromptName) -> String {
    format!("prompts/{name}.md")
}

/// The name a value names when it is a prompt reference, else `None`.
pub fn prompt_ref(v: Option<&Value>) -> Option<PromptName> {
    let Some(Value::Str(s)) = v else { return None };
    let m = PROMPT_REF.captures(s)?;
    PromptName::parse(m.get(1)?.as_str()).ok()
}

/// A file of another repository at a ref: `<owner>/<repo>/<path>@<ref>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRef {
    pub repo: RepoRef,
    /// The file's path in the repository, segments joined by `/`.
    pub path: String,
}

impl RemoteRef {
    /// The segments of `path`.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.path.split('/')
    }

    /// The file's name without its extension `ext`.
    pub fn stem(&self, ext: &str) -> &str {
        let name = self
            .path
            .rsplit_once('/')
            .map_or(self.path.as_str(), |(_, n)| n);
        name.strip_suffix(ext).unwrap_or(name)
    }
}

/// A segment of a remote path: letters, digits, `.`, `_` and `-`; neither `.` nor `..`.
fn segment_ok(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// `<owner>/<repo>/<path>@<ref>` parsed, its last segment ending with `ext` and longer than it; `None` when it is off
/// the grammar.
pub fn remote_ref(text: &str, ext: &str) -> Option<RemoteRef> {
    let (left, reference) = text.split_once('@')?;
    let mut parts = left.splitn(3, '/');
    let (owner, repo, path) = (parts.next()?, parts.next()?, parts.next()?);
    let repo = RepoRef::from_parts(owner, repo, reference)?;
    let last = path.rsplit('/').next()?;
    (path.split('/').all(segment_ok) && last.len() > ext.len() && last.ends_with(ext)).then(|| {
        RemoteRef {
            repo,
            path: path.to_string(),
        }
    })
}

/// The remote prompt a value names, `<owner>/<repo>/<path>.md@<ref>`, else `None`.
pub fn remote_prompt_ref(v: Option<&Value>) -> Option<RemoteRef> {
    remote_ref(v?.as_str()?, ".md")
}

/// The remote workflow a text names, `<owner>/<repo>/<path>.yaml@<ref>`, else `None`.
pub fn remote_workflow_ref(text: &str) -> Option<RemoteRef> {
    remote_ref(text, ".yaml")
}

/// Whether a workflow file's `version` and `default` values set the default: only a file of this version can.
pub fn is_default_workflow(version: Option<&Value>, def: Option<&Value>) -> bool {
    matches!(version, Some(Value::Str(v)) if v == VERSION) && matches!(def, Some(Value::Bool(true)))
}

/// Where a step runs from its `runs-on` value: the workflow's (`workflow`) when it is `None` (no `runs-on` key), where
/// the value names, else `None`.
pub fn step_runs_on(value: Option<&Value>, workflow: Option<RunsOn>) -> Option<RunsOn> {
    match value {
        None => workflow,
        Some(v) => runs_on_value(v),
    }
}

/// Where a value names, `None` for any other value.
pub fn runs_on_value(v: &Value) -> Option<RunsOn> {
    match v.as_str()? {
        "session" => Some(RunsOn::Session),
        "agents" => Some(RunsOn::Agents),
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

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

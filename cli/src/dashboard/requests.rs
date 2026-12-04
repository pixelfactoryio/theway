//! What the dashboard's routes read from a request: the JSON bodies of the writes and checks, decoded with serde, and
//! the path parameters of the file routes. A body that is not a JSON object of its route's shape is refused 400
//! `invalid body`.

use regex::Regex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashSet;
use std::sync::LazyLock;

use crate::ids::Kind;

use super::context::Answer;

/// `body` decoded as `T`, or the 400 `invalid body` answer when it is not a JSON object of `T`'s shape. An object is
/// required at the top: serde would also read a struct from a JSON array.
pub fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, Answer> {
    let object = body
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| *b == b'{');
    if !object {
        return Err(invalid());
    }
    serde_json::from_slice(body).map_err(|_| invalid())
}

/// The answer to a body that cannot be read.
pub fn invalid() -> Answer {
    Answer::error(axum::http::StatusCode::BAD_REQUEST, "invalid body")
}

/// A field that must be present and may be `null`. A bare `Option` field would take a missing key as `None`; with
/// `deserialize_with` and no default, serde refuses the missing key.
fn nullable<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d)
}

/// `Kind` as a body names it: `workflows` or `prompts`.
#[derive(Deserialize)]
#[serde(remote = "Kind", rename_all = "lowercase")]
enum KindName {
    Workflows,
    Prompts,
}

/// `POST /api/check`: the draft `text` of the file `name` of `kind` in `project` (`null`: a global file).
#[derive(Debug, Deserialize)]
pub struct CheckBody {
    #[serde(with = "KindName")]
    pub kind: Kind,
    #[serde(deserialize_with = "nullable")]
    pub project: Option<String>,
    pub name: String,
    pub text: String,
}

/// `POST /api/workflows/edit`: `edit` applied to `text`, a draft of the workflow `name` of `project`.
#[derive(Debug, Deserialize)]
pub struct EditBody {
    #[serde(deserialize_with = "nullable")]
    pub project: Option<String>,
    pub name: String,
    pub text: String,
    pub edit: WorkflowEdit,
}

/// `POST /api/new-file-text`: the kind of the new file and its description.
#[derive(Debug, Deserialize)]
pub struct NewFileBody {
    #[serde(with = "KindName")]
    pub kind: Kind,
    pub description: String,
}

/// `POST /api/changes/check`: a draft of a change's `change.yaml`.
#[derive(Debug, Deserialize)]
pub struct TextBody {
    pub text: String,
}

/// `PUT` of a workflow or prompt file: its new text and the version it replaces (`null`: the file is absent).
#[derive(Debug, Deserialize)]
pub struct SaveBody {
    pub text: String,
    #[serde(deserialize_with = "nullable")]
    pub base: Option<String>,
}

/// `POST …/history/:id/restore`: the version the restore replaces (`null`: the file is absent).
#[derive(Debug, Deserialize)]
pub struct RestoreBody {
    #[serde(deserialize_with = "nullable")]
    pub base: Option<String>,
}

/// `PUT` of a change's file: its new text and the version it replaces (`null`: the file is absent, and is created).
#[derive(Debug, Deserialize)]
pub struct ChangeFileBody {
    pub text: String,
    #[serde(deserialize_with = "nullable")]
    pub base: Option<String>,
}

/// The path parameters of a file route: the project (absent on a global route), the file's name and, on a version
/// route, the version id.
#[derive(Debug, Deserialize)]
pub struct FileAt {
    pub key: Option<String>,
    pub name: String,
    pub id: Option<String>,
}

/// A prompt of the prompts list, by its name and project.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PromptKey {
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub project: Option<String>,
}

/// A step key the step panel sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InputKey {
    Type,
    Description,
    Required,
    Default,
}

/// An `input-field` value: a string, or a switch.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum FieldValue {
    Text(String),
    Bool(bool),
}

/// One edit the workflow page makes to a workflow's text, named by its `kind`; steps are named by their 0-based
/// position. Fields an edit does not use are ignored.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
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
        #[serde(deserialize_with = "nullable")]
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
        #[serde(deserialize_with = "nullable")]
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
        #[serde(deserialize_with = "nullable")]
        value: Option<String>,
    },
    Tries {
        index: i64,
        #[serde(deserialize_with = "nullable")]
        tries: Option<i64>,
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

impl EditBody {
    /// The rules serde does not express: a move is one place up or down.
    pub fn checked(self) -> Result<Self, Answer> {
        match self.edit {
            WorkflowEdit::MoveStep { delta, .. } if delta != -1 && delta != 1 => Err(invalid()),
            _ => Ok(self),
        }
    }
}

/// The sidebar's settings, `<home>/dashboard.json`, as the client's settings schema has them: the same fields in
/// the same order, no other field.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub pinned: Vec<String>,
    pub groups: Vec<Group>,
    pub recent: Vec<String>,
    pub dismissed: Vec<String>,
}

/// A sidebar group: its id, its name and the keys of its projects.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub projects: Vec<String>,
}

/// An entry of `pinned` and `recent`: `project:<key>` or `group:<id>`; the id's length is checked by `sidebar_id`.
static SIDEBAR_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:project:[^\n\r\x{2028}\x{2029}]+|group:([^\n\r\x{2028}\x{2029}]+))$")
        .expect("SIDEBAR_ID")
});

/// A text's length in UTF-16 code units. The client validates the settings the server returns with the same rules,
/// counting UTF-16 code units, so a length counted in chars would let the server store settings the client rejects.
fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Whether `s` is an entry of `pinned` and `recent`: a group id of 1 to 80 UTF-16 code units.
fn sidebar_id(s: &str) -> bool {
    SIDEBAR_ID
        .captures(s)
        .is_some_and(|c| c.get(1).is_none_or(|id| utf16_len(id.as_str()) <= 80))
}

/// Whether `items` has at most `max` entries, none twice.
fn distinct(items: &[String], max: usize) -> bool {
    items.len() <= max && items.iter().collect::<HashSet<_>>().len() == items.len()
}

impl Settings {
    /// The settings with their group names trimmed, or `None` when they break a rule: `recent` 10 entries at most,
    /// `pinned` 50, `groups` 50, `dismissed` 200; entries of a kind and ids of 1 to 80 UTF-16 code units; names of
    /// 1 to 80 once trimmed; no entry or group id twice; a project key in one group at most; no empty project key.
    pub fn validate(mut self) -> Option<Self> {
        let entries =
            |list: &[String], max| distinct(list, max) && list.iter().all(|s| sidebar_id(s));
        if !entries(&self.pinned, 50)
            || !entries(&self.recent, 10)
            || self.dismissed.len() > 200
            || self.groups.len() > 50
        {
            return None;
        }
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        for g in &mut self.groups {
            let trimmed = g
                .name
                .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
            if !(1..=80).contains(&utf16_len(&g.id))
                || !(1..=80).contains(&utf16_len(trimmed))
                || !ids.insert(g.id.clone())
            {
                return None;
            }
            g.name = trimmed.to_string();
            for k in &g.projects {
                if k.is_empty() || !keys.insert(k.clone()) {
                    return None;
                }
            }
        }
        Some(self)
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

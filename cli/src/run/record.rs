//! The run document `--out` writes and the event lines `--events` writes, as serde types. No I/O.

use indexmap::IndexMap;
use serde::Serialize;

use crate::run::harness::Verdict;

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Succeeded,
    Blocked,
    Failed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Succeeded => "succeeded",
            Status::Blocked => "blocked",
            Status::Failed => "failed",
        }
    }
}

/// The workflow of a run: its `name`, `file` and `uses`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkflowOf<'a> {
    pub name: &'a str,
    pub file: &'a str,
    pub uses: Option<&'a str>,
}

/// One call made: `result` and `report` are `None` for a call with no result or a throw, `model` for a call that asked
/// for none, `session_id` and `cost_usd` when the harness gave none.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunEntry {
    pub label: String,
    pub round: u32,
    pub result: Option<Verdict>,
    pub report: Option<String>,
    pub harness: &'static str,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub duration_ms: u64,
    pub cost_usd: Option<f64>,
}

/// The run document: its keys in this order.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunDocument<'a> {
    pub workflow: WorkflowOf<'a>,
    pub commit: Option<&'a str>,
    pub inputs: &'a IndexMap<String, String>,
    pub status: Status,
    pub error: Option<&'a str>,
    pub runs: &'a [RunEntry],
}

/// One event line: `event` first, then the keys of the event.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum Event<'a> {
    /// A step starts a round: `index` is the step's 0-based index, `label` its name.
    Step {
        index: usize,
        label: &'a str,
        round: u32,
    },
    /// A call starts.
    Call {
        label: &'a str,
        round: u32,
        model: Option<&'a str>,
    },
    /// A call ended: the keys of its entry of `runs`.
    Report(&'a RunEntry),
    /// The run ended.
    End {
        status: Status,
        error: Option<&'a str>,
    },
}

impl Event<'_> {
    /// The event as one JSON line, ending with a newline.
    pub fn line(&self) -> String {
        let mut text = serde_json::to_string(self).unwrap_or_default();
        text.push('\n');
        text
    }
}

impl RunDocument<'_> {
    /// The document as pretty JSON, ending with a newline.
    pub fn text(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).unwrap_or_default();
        text.push('\n');
        text
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

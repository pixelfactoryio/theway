//! The harness a run calls: the `Harness` trait, a call and its outcome. No I/O.

use serde::Serialize;
use std::path::PathBuf;

/// The result a call answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Fail,
    Blocked,
}

impl Verdict {
    /// The verdict `text` names, `None` for any other text.
    pub fn parse(text: &str) -> Option<Verdict> {
        match text {
            "pass" => Some(Verdict::Pass),
            "fail" => Some(Verdict::Fail),
            "blocked" => Some(Verdict::Blocked),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Fail => "fail",
            Verdict::Blocked => "blocked",
        }
    }
}

/// What a call gave, as the flow takes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// A result with its report.
    Answered { verdict: Verdict, report: String },
    /// No result.
    NoResult,
    /// The call threw, with its reason.
    Threw(String),
}

/// One call: the prompt text, the model asked for (`None` for the harness's default) and the working directory.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub prompt: String,
    pub model: Option<String>,
    pub cwd: PathBuf,
}

/// The outcome of a call, with the session ID and the cost when the harness gave them.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub outcome: Outcome,
    pub session_id: Option<String>,
    pub cost_usd: Option<f64>,
}

/// What runs a call. Its calls may run on several threads at once.
pub trait Harness: Sync {
    /// The harness's name, as the run document records it.
    fn name(&self) -> &'static str;

    /// Runs `call` and gives its outcome.
    fn call(&self, call: &Call) -> Answer;
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

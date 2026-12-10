//! The resolved workflow document, and its compact JSON form.

use indexmap::IndexMap;
use serde::Serialize;
use std::path::PathBuf;

use crate::language::schema::{Matrix, RunsOn};
use crate::yaml::text::Value;

/// A workflow input as declared, with its value: set when the document is resolved, else `None`. `pattern` is the
/// pattern as written, `None` when the input sets none.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResolvedInput {
    pub description: String,
    pub required: bool,
    pub default: Option<String>,
    pub pattern: Option<String>,
    pub each: bool,
    pub value: Option<String>,
}

/// One run of a step: its label, every prompt input with its final value, and the prompt's body substituted.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StepRun {
    pub label: String,
    pub with: IndexMap<String, String>,
    pub prompt: String,
}

/// The prompt a failed step runs before it runs again. `root` is the folder of a remote prompt's repository, `None`
/// for a prompt of the project or the home.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResolvedOnFail {
    pub uses: String,
    pub file: String,
    pub root: Option<String>,
    pub description: String,
    pub model: Option<String>,
    pub with: IndexMap<String, String>,
    pub label: String,
    pub prompt: String,
}

/// One step of a resolved workflow. `root` is the folder of a remote prompt's repository, `None` for a prompt of the
/// project or the home.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResolvedStep {
    pub index: usize,
    pub uses: String,
    pub file: String,
    pub root: Option<String>,
    pub description: String,
    pub runs_on: RunsOn,
    pub model: Option<String>,
    pub matrix: Option<Matrix>,
    pub with: IndexMap<String, Value>,
    pub runs: Vec<StepRun>,
    pub on_fail: Option<ResolvedOnFail>,
    pub tries: Option<i64>,
}

/// The version of the rules of a run: what a run does with a step's result, and the text an agent gets. It is the
/// `version` of `test/fixtures/run/rules.json`, raised with the cases there.
pub const RULES: u32 = 1;

/// The document `theway workflow <name>` prints for a `theway.workflow/v1beta1` file. `name` is the workflow's name,
/// or the ref as written for a workflow of a repository; `uses` is the ref a workflow that points to another one
/// names, `None` for any other workflow. `commit` is the commit the lock records for the repository of a workflow by
/// ref, or of the workflow a pointer names; `None` for a workflow of the project or the home with no `uses`, and for a
/// lock entry that holds a folder. `rules` is always `RULES`. `folders` is not printed: the key and the folder of each
/// lock entry that holds a folder its resolution read, in the order first read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResolvedWorkflow {
    pub name: String,
    /// Always `theway.workflow/v1beta1`.
    pub version: &'static str,
    pub description: String,
    pub file: String,
    pub uses: Option<String>,
    pub commit: Option<String>,
    pub inputs: IndexMap<String, ResolvedInput>,
    pub runs_on: RunsOn,
    pub resolved: bool,
    pub rules: u32,
    pub steps: Vec<ResolvedStep>,
    #[serde(skip)]
    pub folders: Vec<(String, PathBuf)>,
}

/// The document without its bulky text, for a session to pass on: no prompt text, no description, no `with` as
/// written.
#[derive(Serialize)]
pub struct CompactWorkflow<'a> {
    name: &'a str,
    file: &'a str,
    uses: Option<&'a str>,
    commit: Option<&'a str>,
    resolved: bool,
    rules: u32,
    runs_on: RunsOn,
    inputs: &'a IndexMap<String, ResolvedInput>,
    steps: Vec<CompactStep<'a>>,
}

/// A step of the compact document: its `index`, `uses`, `file`, `root`, `runs_on`, `model`, `matrix`, runs, on-fail
/// and `tries`.
#[derive(Serialize)]
struct CompactStep<'a> {
    index: usize,
    uses: &'a str,
    file: &'a str,
    root: Option<&'a str>,
    runs_on: RunsOn,
    model: Option<&'a str>,
    matrix: Option<&'a Matrix>,
    runs: Vec<CompactRun<'a>>,
    on_fail: Option<CompactOnFail<'a>>,
    tries: Option<i64>,
}

/// A run of the compact document: its `label` and `with`.
#[derive(Serialize)]
struct CompactRun<'a> {
    label: &'a str,
    with: &'a IndexMap<String, String>,
}

/// An on-fail of the compact document: its `uses`, `file`, `root`, `model`, `label` and `with`.
#[derive(Serialize)]
struct CompactOnFail<'a> {
    uses: &'a str,
    file: &'a str,
    root: Option<&'a str>,
    model: Option<&'a str>,
    label: &'a str,
    with: &'a IndexMap<String, String>,
}

impl ResolvedWorkflow {
    /// The document without its bulky text (see `CompactWorkflow`).
    pub fn compact(&self) -> CompactWorkflow<'_> {
        CompactWorkflow {
            name: &self.name,
            file: &self.file,
            uses: self.uses.as_deref(),
            commit: self.commit.as_deref(),
            resolved: self.resolved,
            rules: self.rules,
            runs_on: self.runs_on,
            inputs: &self.inputs,
            steps: self
                .steps
                .iter()
                .map(|s| CompactStep {
                    index: s.index,
                    uses: &s.uses,
                    file: &s.file,
                    root: s.root.as_deref(),
                    runs_on: s.runs_on,
                    model: s.model.as_deref(),
                    matrix: s.matrix.as_ref(),
                    runs: s
                        .runs
                        .iter()
                        .map(|r| CompactRun {
                            label: &r.label,
                            with: &r.with,
                        })
                        .collect(),
                    on_fail: s.on_fail.as_ref().map(|o| CompactOnFail {
                        uses: &o.uses,
                        file: &o.file,
                        root: o.root.as_deref(),
                        model: o.model.as_deref(),
                        label: &o.label,
                        with: &o.with,
                    }),
                    tries: s.tries,
                })
                .collect(),
        }
    }
}

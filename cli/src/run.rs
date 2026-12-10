//! `theway run <name>`: a workflow resolved as `theway workflow` resolves it, then every step run through a harness,
//! Claude Code started headless, with the control flow of `theway-agents.js`.

pub mod claude;
pub mod flow;
pub mod harness;
pub mod prompt;
pub mod record;

use indexmap::IndexMap;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crate::authority::AUTHORITY;
use crate::commands::workflow::resolve_named;
use crate::error::CliError;
use crate::io::{Appender, Env, PathError, resolve_path, shown, write_atomic};
use crate::language::ResolvedWorkflow;
use crate::output::{detail, info, print};
use crate::project::{checkout_root, project_dir};
use claude::ClaudeCode;
use flow::{Flow, Next, Pending};
use harness::{Call, Harness, Outcome};
use prompt::{Context, prompt_of};
use record::{Event, RunDocument, RunEntry, Status, WorkflowOf};

/// A run of a step: its label and its inputs' values.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Run {
    pub label: String,
    pub with: IndexMap<String, String>,
}

/// The on-fail of a step: its label, model, prompt file, prompt repository and inputs' values.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct OnFail {
    pub label: String,
    pub model: Option<String>,
    pub file: String,
    pub root: Option<String>,
    pub with: IndexMap<String, String>,
}

/// A step of a run: its runs, model, prompt file and prompt repository, its on-fail and `tries`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Step {
    pub runs: Vec<Run>,
    pub model: Option<String>,
    pub file: String,
    pub root: Option<String>,
    pub on_fail: Option<OnFail>,
    pub tries: Option<i64>,
}

/// The steps of a run, read from the compact document's field names.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Steps {
    pub steps: Vec<Step>,
}

/// What a call reads: its prompt file, its prompt repository, its inputs' values and its model.
pub struct CallOf<'s> {
    pub file: &'s str,
    pub root: Option<&'s str>,
    pub with: &'s IndexMap<String, String>,
    pub model: Option<&'s str>,
}

/// No inputs, for a call the steps do not hold.
static NO_INPUTS: std::sync::LazyLock<IndexMap<String, String>> =
    std::sync::LazyLock::new(IndexMap::new);

impl Steps {
    /// The steps of a resolved workflow.
    pub fn of(doc: &ResolvedWorkflow) -> Steps {
        Steps {
            steps: doc
                .steps
                .iter()
                .map(|s| Step {
                    runs: s
                        .runs
                        .iter()
                        .map(|r| Run {
                            label: r.label.clone(),
                            with: r.with.clone(),
                        })
                        .collect(),
                    model: s.model.clone(),
                    file: s.file.clone(),
                    root: s.root.clone(),
                    on_fail: s.on_fail.as_ref().map(|o| OnFail {
                        label: o.label.clone(),
                        model: o.model.clone(),
                        file: o.file.clone(),
                        root: o.root.clone(),
                        with: o.with.clone(),
                    }),
                    tries: s.tries,
                })
                .collect(),
        }
    }

    /// What the call `p` reads: its step's on-fail, or the run of its step with its label.
    pub fn call_of(&self, p: &Pending) -> CallOf<'_> {
        let none = CallOf {
            file: "",
            root: None,
            with: &NO_INPUTS,
            model: None,
        };
        let Some(step) = self.steps.get(p.step) else {
            return none;
        };
        if p.on_fail
            && let Some(o) = &step.on_fail
        {
            return CallOf {
                file: &o.file,
                root: o.root.as_deref(),
                with: &o.with,
                model: o.model.as_deref(),
            };
        }
        CallOf {
            file: &step.file,
            root: step.root.as_deref(),
            with: step
                .runs
                .iter()
                .find(|r| r.label == p.label)
                .map_or(&NO_INPUTS, |r| &r.with),
            model: step.model.as_deref(),
        }
    }

    /// The name of step `index`: the label of its first run without a matrix suffix.
    pub fn name_of(&self, index: usize) -> &str {
        let label = self
            .steps
            .get(index)
            .and_then(|s| s.runs.first())
            .map_or("", |r| r.label.as_str());
        match label.find('[') {
            Some(at) if label.ends_with(']') => &label[..at],
            _ => label,
        }
    }
}

/// Where the event lines go.
enum Events {
    None,
    Stdout,
    File(Mutex<Appender>),
}

impl Events {
    /// Writes `event` as one line where the events go.
    fn emit(&self, event: &Event<'_>) {
        match self {
            Events::None => {}
            Events::Stdout => print(&event.line()),
            Events::File(file) => {
                if let Ok(mut f) = file.lock() {
                    f.append(&event.line());
                }
            }
        }
    }
}

/// A call of a batch, ready to start: its pending call and what the harness takes.
struct Ready {
    pending: Pending,
    call: Call,
}

/// The `theway: <label>: <result>` line of a call that gave a result, `(round <n>)` after the label past round 1.
fn result_line(label: &str, round: u32, result: &str) -> String {
    if round == 1 {
        format!("{label}: {result}")
    } else {
        format!("{label} (round {round}): {result}")
    }
}

/// Runs one call: its `call` event, the harness, its `report` event and its result line.
fn run_one(harness: &dyn Harness, ready: &Ready, events: &Events) -> (Outcome, RunEntry) {
    let p = &ready.pending;
    events.emit(&Event::Call {
        label: &p.label,
        round: p.round,
        model: ready.call.model.as_deref(),
    });
    let started = Instant::now();
    let answer = harness.call(&ready.call);
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let (result, report) = match &answer.outcome {
        Outcome::Answered { verdict, report } => (Some(*verdict), Some(report.clone())),
        Outcome::NoResult | Outcome::Threw(_) => (None, None),
    };
    let entry = RunEntry {
        label: p.label.clone(),
        round: p.round,
        result,
        report,
        harness: harness.name(),
        model: ready.call.model.clone(),
        session_id: answer.session_id,
        duration_ms,
        cost_usd: answer.cost_usd,
    };
    events.emit(&Event::Report(&entry));
    if let Some(v) = result {
        info(&result_line(&p.label, p.round, v.as_str()));
    }
    (answer.outcome, entry)
}

/// Runs the calls of a batch on scoped threads, at most `limit` at a time, and gives their outcomes and entries in
/// the order of the batch.
fn run_batch(
    harness: &dyn Harness,
    batch: &[Ready],
    limit: usize,
    events: &Events,
) -> Vec<(Outcome, RunEntry)> {
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Option<(Outcome, RunEntry)>>> = Mutex::new(vec![None; batch.len()]);
    std::thread::scope(|s| {
        for _ in 0..limit.clamp(1, batch.len().max(1)) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(ready) = batch.get(i) else {
                        break;
                    };
                    let ended = run_one(harness, ready, events);
                    if let Ok(mut d) = done.lock()
                        && let Some(slot) = d.get_mut(i)
                    {
                        *slot = Some(ended);
                    }
                }
            });
        }
    });
    let done = done.into_inner().unwrap_or_default();
    batch
        .iter()
        .zip(done)
        .map(|(ready, ended)| {
            ended.unwrap_or_else(|| {
                (
                    Outcome::NoResult,
                    RunEntry {
                        label: ready.pending.label.clone(),
                        round: ready.pending.round,
                        result: None,
                        report: None,
                        harness: harness.name(),
                        model: ready.call.model.clone(),
                        session_id: None,
                        duration_ms: 0,
                        cost_usd: None,
                    },
                )
            })
        })
        .collect()
}

/// How a run ended, with every call made in the order their outcomes were given to the flow.
struct Ended {
    status: Status,
    error: Option<String>,
    runs: Vec<RunEntry>,
}

/// Drives the flow of `steps` with `harness` until it ends: each batch's prompts built from the reports so far, its
/// calls run in `repo`, the progress on stderr and the events where they go.
fn drive(
    harness: &dyn Harness,
    steps: &Steps,
    ctx: &Context<'_>,
    repo: &Path,
    limit: usize,
    events: &Events,
) -> Ended {
    let mut flow = Flow::new(steps);
    let mut runs = Vec::new();
    loop {
        let batch: Vec<Ready> = match flow.next() {
            Next::End(end) => {
                return Ended {
                    status: end.status,
                    error: end.error.clone(),
                    runs,
                };
            }
            Next::Batch(batch) => batch
                .iter()
                .map(|p| Ready {
                    pending: p.clone(),
                    call: Call {
                        prompt: prompt_of(ctx, steps, p, flow.reports()),
                        model: steps.call_of(p).model.map(str::to_string),
                        cwd: repo.to_path_buf(),
                    },
                })
                .collect(),
        };
        if let Some(first) = batch.first().map(|r| &r.pending)
            && !first.on_fail
        {
            let name = steps.name_of(first.step);
            if first.round == 1 {
                info(&format!("▸ {name}"));
            } else {
                info(&format!("▸ {name} (round {})", first.round));
            }
            events.emit(&Event::Step {
                index: first.step,
                label: name,
                round: first.round,
            });
        }
        let ended = run_batch(harness, &batch, limit, events);
        let mut outcomes = Vec::with_capacity(ended.len());
        for (outcome, entry) in ended {
            outcomes.push(outcome);
            runs.push(entry);
        }
        flow.give(outcomes);
    }
}

/// The error of a workflow whose required inputs were not given: one line per such input.
fn missing_inputs(doc: &ResolvedWorkflow) -> Option<CliError> {
    if doc.resolved {
        return None;
    }
    let errors: Vec<String> = doc
        .inputs
        .iter()
        .filter(|(_, i)| i.required)
        .map(|(n, _)| format!("--input {n}: required input is not given"))
        .collect();
    Some(CliError::Lines {
        errors,
        details: Vec::new(),
    })
}

/// `theway run <name> [--input <name>=<value>]… [--project <key>] [--concurrency <n>] [--out <file>]
/// [--events <file>|-]`: the workflow resolved as `theway workflow` resolves it, the project key resolved for a
/// workflow by ref too, then every step run through Claude Code in the top level of the current checkout. Gives the
/// run's status; the error when it stops before the first call, or when `--out` cannot be written.
pub fn cmd_run(
    env: &Env,
    wanted: &str,
    over: Option<&str>,
    given: &[String],
    concurrency: usize,
    out: Option<&str>,
    events: Option<&str>,
) -> Result<Status, CliError> {
    let (doc, key) = resolve_named(env, wanted, over, given, true)?;
    if let Some(e) = missing_inputs(&doc) {
        return Err(e);
    }
    let Some(key) = key else {
        return Err(CliError::Message(
            "the project key is not resolved".to_string(),
        ));
    };
    let repo = checkout_root(env)?;
    let cwd = env.cwd_if_read();
    let out: Option<PathBuf> = out.map(|o| resolve_path(Path::new(o), cwd));
    let events = match events {
        None => Events::None,
        Some("-") => Events::Stdout,
        Some(file) => Events::File(Mutex::new(Appender::create(&resolve_path(
            Path::new(file),
            cwd,
        ))?)),
    };
    let inputs: IndexMap<String, String> = doc
        .inputs
        .iter()
        .map(|(n, i)| (n.clone(), i.value.clone().unwrap_or_default()))
        .collect();
    let (repo_text, home_text) = (shown(&repo), shown(&env.home));
    let dir_text = shown(&project_dir(&env.home, &key));
    let ctx = Context {
        repo: &repo_text,
        home: &home_text,
        project_dir: &dir_text,
        authority: AUTHORITY,
        workflow: &doc.name,
        inputs: inputs
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect(),
    };
    let steps = Steps::of(&doc);
    let ended = drive(&ClaudeCode, &steps, &ctx, &repo, concurrency, &events);
    events.emit(&Event::End {
        status: ended.status,
        error: ended.error.as_deref(),
    });
    info(&format!("run {}", ended.status.as_str()));
    if let Some(e) = &ended.error {
        detail(e);
    }
    if let Some(out) = out {
        let document = RunDocument {
            workflow: WorkflowOf {
                name: &doc.name,
                file: &doc.file,
                uses: doc.uses.as_deref(),
            },
            commit: doc.commit.as_deref(),
            inputs: &inputs,
            status: ended.status,
            error: ended.error.as_deref(),
            runs: &ended.runs,
        };
        write_atomic(&out, document.text().as_bytes(), None)
            .map_err(|e| PathError::new(&out, e.error))?;
    }
    Ok(ended.status)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

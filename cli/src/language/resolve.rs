//! A workflow file resolved: its errors and the resolved document.

use indexmap::IndexMap;
use std::collections::HashMap;
use std::path::Path;

use crate::change::text::non_empty;
use crate::ids::{ChangeId, Kind, ProjectKey, StepFileName, WorkflowName};
use crate::io::{Overlay, read_text_in, shown};
use crate::language::document::{
    ResolvedInput, ResolvedOnFail, ResolvedStep, ResolvedWorkflow, StepRun,
};
use crate::language::prompt::{Decl, declarations};
use crate::language::rule;
use crate::language::schema::{InputKind, REF, RunsOn, VERSION, WORKFLOW_KEYS, runs_on_value};
use crate::language::step::{ByKey, Ctx, Prompt, Step, check_step, lines_of};
use crate::step_files::{file_of, searched};
use crate::text::escaped;
use crate::yaml::text::{Value, key_text, parse_yaml, scalar_text};

/// The version of the language this one replaces.
const V1: &str = "theway.workflow/v1";

/// Why a workflow file does not resolve.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowError {
    /// A `theway.workflow/v1` file, at its home-relative path.
    V1(String),
    /// Every error line, `<rel>: <where>: <message>`, in file order.
    Lines(Vec<String>),
}

impl WorkflowError {
    /// The error lines.
    pub fn lines(self) -> Vec<String> {
        match self {
            WorkflowError::V1(rel) => {
                vec![format!(
                    "{rel}: {V1} is no longer read: rewrite it as {VERSION}"
                )]
            }
            WorkflowError::Lines(lines) => lines,
        }
    }
}

/// Replaces each reference in `text` in one pass: `f` gives its value, or `None` to keep it as written.
fn substitute(text: &str, f: &dyn Fn(&str, &str) -> Option<String>) -> String {
    REF.replace_all(text, |c: &regex::Captures<'_>| {
        f(&c[1], &c[2]).unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

/// A prompt's inputs with their final values, and its body substituted with them.
fn run(
    prompt: &Prompt,
    set: &IndexMap<String, String>,
    value: &dyn Fn(&str, &str) -> Option<String>,
) -> (IndexMap<String, String>, String) {
    let w: IndexMap<String, String> = prompt
        .header
        .inputs
        .iter()
        .map(|(name, decl)| {
            let text = match set.get(name) {
                None => decl.default.clone().unwrap_or_default(),
                Some(given) => substitute(given, value),
            };
            (name.clone(), text)
        })
        .collect();
    let body = substitute(&prompt.body, &|kind, name| {
        if kind == "inputs" {
            w.get(name).cloned()
        } else {
            None
        }
    });
    (w, body)
}

/// The workflow `name` of a project, checked and resolved: found in the project folder, then the home (the overlay
/// first), every rule checked and every error collected in file order as `<rel>: <where>: <message>`. `inputs` holds
/// the `--input` values; empty means none given. The `None` key reads the home's global folders only.
pub fn resolve_workflow_file(
    home: &Path,
    key: Option<&ProjectKey>,
    name: &WorkflowName,
    inputs: &IndexMap<String, String>,
    overlay: Option<&Overlay>,
) -> Result<ResolvedWorkflow, WorkflowError> {
    let rel = format!("workflows/{name}.yaml");
    let line = |text: String| WorkflowError::Lines(vec![text]);
    let Some(file) = file_of(home, key, &StepFileName::Workflow(name.clone()), overlay) else {
        return Err(line(format!(
            "{rel}: not found in {}",
            searched(home, key, Kind::Workflows)
        )));
    };
    let text =
        read_text_in(&file, overlay).map_err(|e| line(format!("{rel}: cannot be read: {e}")))?;
    let root = parse_yaml(&text).map_err(|e| line(format!("{rel}: {}", e.reason)))?;
    let version = root.get("version");
    if version.and_then(Value::as_str) == Some(V1) {
        return Err(WorkflowError::V1(rel));
    }
    let Some(entries) = root.entries() else {
        return Err(line(format!("{rel}: version: must be {VERSION}")));
    };
    if version.and_then(Value::as_str) != Some(VERSION) {
        return Err(line(format!("{rel}: version: must be {VERSION}")));
    }

    let mut ctx = Ctx {
        home,
        key,
        overlay,
        rel: rel.clone(),
        inputs: IndexMap::new(),
        prompts: HashMap::new(),
        lock: None,
    };
    let mut by_key = ByKey::new();

    let description = root.get("description");
    if root.has("description") && !non_empty(description) {
        by_key
            .entry("description".to_string())
            .or_default()
            .push(format!("{rel}: description: {}", rule::NON_EMPTY));
    }
    if root.has("default") && !matches!(root.get("default"), Some(Value::Bool(_))) {
        by_key
            .entry("default".to_string())
            .or_default()
            .push(format!("{rel}: default: {}", rule::BOOL));
    }
    if let Some(v) = root.get("inputs") {
        let mut decl = Vec::new();
        ctx.inputs = declarations(v, "inputs", &mut decl, true);
        by_key
            .entry("inputs".to_string())
            .or_default()
            .extend(decl.into_iter().map(|l| format!("{rel}: {l}")));
    }
    let mut runs_on = None;
    if let Some(v) = root.get("runs-on") {
        runs_on = runs_on_value(v);
        if runs_on.is_none() {
            by_key
                .entry("runs-on".to_string())
                .or_default()
                .push(format!("{rel}: runs-on: {}", rule::RUNS_ON));
        }
    }
    let mut steps: Vec<Option<Step>> = Vec::new();
    if let Some(list) = root.get("steps") {
        match list {
            Value::Seq(items) if !items.is_empty() => {
                let mut lines = Vec::new();
                for (i, raw) in items.iter().enumerate() {
                    steps.push(check_step(&mut ctx, raw, i, runs_on, &mut lines));
                }
                by_key.entry("steps".to_string()).or_default().extend(lines);
            }
            _ => by_key
                .entry("steps".to_string())
                .or_default()
                .push(format!("{rel}: steps: must be a non-empty list")),
        }
    }
    for (k, _) in entries {
        let k = key_text(k);
        if !WORKFLOW_KEYS.contains(&k.as_str()) {
            by_key
                .entry(k.clone())
                .or_default()
                .push(format!("{rel}: {}: unknown key", escaped(&k)));
        }
    }
    let mut errors: Vec<String> = Vec::new();
    for (k, _) in entries {
        errors.extend(lines_of(&by_key, &key_text(k)).iter().cloned());
    }
    if !root.has("description") {
        errors.push(format!("{rel}: description: {}", rule::NON_EMPTY));
    }
    if !root.has("runs-on") {
        errors.push(format!("{rel}: runs-on: {}", rule::RUNS_ON));
    }
    if !root.has("steps") {
        errors.push(format!("{rel}: steps: must be a non-empty list"));
    }

    // A required input given as `--input <name>=` counts as not given.
    let missing =
        |n: &str, decl: &Decl| decl.input.required && inputs.get(n).is_none_or(String::is_empty);
    for (n, v) in inputs {
        match ctx.inputs.get(n) {
            None => errors.push(format!(
                "--input {}: {rel} declares no such input",
                escaped(n)
            )),
            Some(decl) => {
                // The change-ID check first; the pattern only on a given value that passed it.
                if decl.kind == InputKind::Change
                    && !missing(n, decl)
                    && let Err(reason) = ChangeId::parse(v)
                {
                    errors.push(format!("--input {n}: {reason}"));
                } else if !v.is_empty()
                    && let Some(re) = &decl.pattern
                    && !re.is_match(v)
                {
                    errors.push(format!("--input {n}: must match {}", escaped(re.as_str())));
                }
            }
        }
    }
    if !inputs.is_empty() {
        for (n, decl) in &ctx.inputs {
            if missing(n, decl) {
                errors.push(format!("--input {n}: required input is not given"));
            }
        }
    }
    if !errors.is_empty() {
        return Err(WorkflowError::Lines(errors));
    }

    let resolved = ctx.inputs.iter().all(|(_, d)| !d.input.required) || !inputs.is_empty();
    let mut values: IndexMap<String, String> = IndexMap::new();
    let mut doc_inputs: IndexMap<String, ResolvedInput> = IndexMap::new();
    for (n, d) in &ctx.inputs {
        let value = inputs
            .get(n)
            .cloned()
            .or_else(|| d.input.default.clone())
            .unwrap_or_default();
        if resolved {
            values.insert(n.clone(), value.clone());
        }
        doc_inputs.insert(
            n.clone(),
            ResolvedInput {
                description: d.input.description.clone(),
                required: d.input.required,
                default: d.input.default.clone(),
                kind: d.kind,
                pattern: d.pattern.as_ref().map(|re| re.as_str().to_string()),
                each: d.each,
                value: resolved.then_some(value),
            },
        );
    }
    let input_value = |n: &str| {
        if resolved {
            values.get(n).cloned()
        } else {
            None
        }
    };

    let doc_steps: Vec<ResolvedStep> = steps
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, s)| {
            let n = i + 1;
            let values: Vec<Option<String>> = match &s.matrix {
                None => vec![None],
                Some(m) => m.values.iter().cloned().map(Some).collect(),
            };
            let runs = values
                .into_iter()
                .map(|mv| {
                    let label = match &mv {
                        None => format!("{n}.{}", s.prompt.name),
                        Some(v) => format!("{n}.{}[{v}]", s.prompt.name),
                    };
                    let (with, prompt) = run(&s.prompt, &s.set, &|kind, name| {
                        if kind == "matrix" {
                            mv.clone()
                        } else {
                            input_value(name)
                        }
                    });
                    StepRun {
                        label,
                        with,
                        prompt,
                    }
                })
                .collect();
            let on_fail = s.on_fail.as_ref().map(|o| {
                let (with, prompt) = run(&o.prompt, &o.set, &|kind, name| {
                    if kind == "inputs" {
                        input_value(name)
                    } else {
                        None
                    }
                });
                ResolvedOnFail {
                    uses: o.prompt.uses.clone(),
                    file: shown(&o.prompt.file),
                    root: o.prompt.root.as_deref().map(shown),
                    description: o.prompt.header.description.clone(),
                    model: o.model.clone(),
                    with,
                    label: format!("{n}.{}", o.prompt.name),
                    prompt,
                }
            });
            ResolvedStep {
                index: i,
                uses: s.prompt.uses.clone(),
                file: shown(&s.prompt.file),
                root: s.prompt.root.as_deref().map(shown),
                description: s.prompt.header.description.clone(),
                runs_on: s.runs_on,
                model: s.model.clone(),
                matrix: s.matrix.clone(),
                with: s.written.clone(),
                runs,
                on_fail,
                tries: s.tries,
            }
        })
        .collect();
    Ok(ResolvedWorkflow {
        name: name.clone(),
        version: VERSION,
        description: description.map(scalar_text).unwrap_or_default(),
        file: shown(&file),
        default: matches!(root.get("default"), Some(Value::Bool(true))),
        inputs: doc_inputs,
        runs_on: runs_on.unwrap_or(RunsOn::Agents),
        resolved,
        steps: doc_steps,
    })
}

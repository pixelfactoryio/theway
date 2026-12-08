//! The prompts list of `GET /api/prompts`, the uses of each prompt by the workflows, and a prompt's check lines.

use serde::Serialize;
use serde_json::{Value as Json, json};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::ids::{ProjectKey, PromptName, StepFileName, WorkflowName};
use crate::io::{Overlay, read_bytes};
use crate::language::schema::{VERSION, matrix_of, prompt_ref};
use crate::language::{
    Scope, WorkflowFileItem, list_prompt_files, parse_prompt_file, workflow_names,
};
use crate::project::project_keys;
use crate::text::{path_segments, split_header};
use crate::yaml::text::{Doc, Value, parse_yaml};

use crate::dashboard::context::Ctx;
use crate::dashboard::context::tilde;
use crate::dashboard::find_prompt::PromptInputRow;

use super::workflows::list;
use super::{abs_path, by_file, file_error, own};

/// The order of a use: as a step, as an on-fail, as a value.
const AS_ORDER: [&str; 3] = ["step", "on-fail", "value"];

/// `items` without repeats, the first occurrence's order kept.
fn unique(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|i| seen.insert(i.clone()))
        .collect()
}

/// One use of a prompt by a workflow file, as written.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct Use {
    workflow: WorkflowName,
    project: Option<ProjectKey>,
    step: usize,
    #[serde(rename = "as")]
    as_: &'static str,
}

/// The prompts a workflow's text uses, as written: a step's `uses` (`step`), its `on-fail` or its on-fail map's
/// `uses` (`on-fail`), a value of its `with`, of its on-fail map's `with` or of its valid `matrix` (`value`). Nothing
/// when the root is not a `theway.workflow/v1beta1` map with a `steps` list.
fn uses_of(text: &str) -> Vec<(PromptName, usize, &'static str)> {
    let Ok(root) = parse_yaml(text) else {
        return Vec::new();
    };
    if !root.is_map() || root.get("version").and_then(Value::as_str) != Some(VERSION) {
        return Vec::new();
    }
    let Some(Value::Seq(steps)) = root.get("steps") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, raw) in steps.iter().enumerate() {
        if !raw.is_map() {
            continue;
        }
        let step = i + 1;
        let mut add = |v: Option<&Value>, as_: &'static str| {
            if let Some(name) = prompt_ref(v) {
                out.push((name, step, as_));
            }
        };
        add(raw.get("uses"), "step");
        let values = |w: Option<&Value>, add: &mut dyn FnMut(Option<&Value>, &'static str)| {
            if let Some(entries) = w.and_then(Value::entries) {
                for (_, v) in entries {
                    add(Some(v), "value");
                }
            }
        };
        match raw.get("on-fail") {
            Some(of) if of.is_map() => {
                add(of.get("uses"), "on-fail");
                values(of.get("with"), &mut add);
            }
            other => add(other, "on-fail"),
        }
        values(raw.get("with"), &mut add);
        let entries = raw
            .get("matrix")
            .and_then(Value::entries)
            .unwrap_or_default();
        if let Some(m) = matrix_of(entries) {
            for v in m.values {
                add(Some(&Value::Str(v)), "value");
            }
        }
    }
    out
}

fn by_use(a: &Use, b: &Use) -> Ordering {
    by_file(
        (
            a.workflow.as_str(),
            a.project.as_ref().map(ProjectKey::as_str),
        ),
        (
            b.workflow.as_str(),
            b.project.as_ref().map(ProjectKey::as_str),
        ),
    )
    .then_with(|| a.step.cmp(&b.step))
    .then_with(|| {
        let at = |s: &str| AS_ORDER.iter().position(|x| *x == s).unwrap_or(0);
        at(a.as_).cmp(&at(b.as_))
    })
}

/// A prompt file's id in the uses map: `<project>/<name>`, `/<name>` for a global one.
pub(super) fn prompt_id(project: Option<&ProjectKey>, name: &PromptName) -> String {
    format!("{}/{name}", project.map_or("", ProjectKey::as_str))
}

/// Every workflow file of the home, the global ones then each project's own, by name and project, with its path;
/// none is read.
fn workflow_paths(ctx: &Ctx) -> Vec<(WorkflowName, Option<ProjectKey>, PathBuf)> {
    let mut out: Vec<(WorkflowName, Option<ProjectKey>, PathBuf)> =
        workflow_names(&ctx.home, None, None)
            .into_iter()
            .filter_map(|w| Some((w.name.workflow()?.clone(), None, w.path)))
            .collect();
    for key in project_keys(&ctx.home) {
        for w in workflow_names(&ctx.home, Some(&key), None) {
            if w.scope == Scope::Project
                && let Some(name) = w.name.workflow()
            {
                out.push((name.clone(), Some(key.clone()), w.path));
            }
        }
    }
    out
}

/// The uses of every prompt file, by its id: a global workflow counts for the global prompt of that name, a
/// project's workflow for its project's own prompt of that name, else the global one. Each workflow file is read once.
pub(super) fn uses_by_prompt(
    ctx: &Ctx,
    prompts: &[(PromptName, Option<ProjectKey>)],
) -> HashMap<String, Vec<Use>> {
    let listed: HashSet<String> = prompts
        .iter()
        .map(|(n, p)| prompt_id(p.as_ref(), n))
        .collect();
    let mut out: HashMap<String, Vec<Use>> = HashMap::new();
    for (name, project, path) in workflow_paths(ctx) {
        let Some(bytes) = read_bytes(&path) else {
            continue;
        };
        for (prompt, step, as_) in uses_of(&String::from_utf8_lossy(&bytes)) {
            let own_id = prompt_id(project.as_ref(), &prompt);
            let target = if project.is_some() && listed.contains(&own_id) {
                own_id
            } else {
                prompt_id(None, &prompt)
            };
            if !listed.contains(&target) {
                continue;
            }
            let list = out.entry(target).or_default();
            let u = Use {
                workflow: name.clone(),
                project: project.clone(),
                step,
                as_,
            };
            if !list.contains(&u) {
                list.push(u);
            }
        }
    }
    for list in out.values_mut() {
        list.sort_by(by_use);
    }
    out
}

/// The workflows whose lines count for a prompt: the global ones for a global prompt, the project's own for a
/// project's.
fn context_workflows(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    overlay: Option<&Overlay>,
) -> Vec<WorkflowFileItem> {
    match project {
        None => list(ctx, None, overlay),
        Some(p) => list(ctx, Some(p), overlay)
            .into_iter()
            .filter(|w| w.scope == Scope::Project)
            .collect(),
    }
}

/// A prompt's check lines: its header errors, then every line of `workflows` about it, its own prefix removed,
/// deduplicated.
fn prompt_lines(name: &PromptName, text: &str, workflows: &[WorkflowFileItem]) -> Vec<String> {
    let prefix = format!("prompts/{name}.md: ");
    let mut lines = parse_prompt_file(text).header_errors;
    for w in workflows {
        lines.extend(
            w.errors
                .iter()
                .filter(|l| l.starts_with(&prefix))
                .map(|l| own(l, &prefix)),
        );
    }
    unique(lines)
}

/// Every prompt file of the home: the global ones, then each project's own, sorted.
pub(super) fn prompt_files(ctx: &Ctx) -> Vec<(PromptName, Option<ProjectKey>)> {
    let mut out: Vec<(PromptName, Option<ProjectKey>)> = list_prompt_files(&ctx.home, None, None)
        .into_iter()
        .map(|p| (p.name, None))
        .collect();
    for key in project_keys(&ctx.home) {
        for p in list_prompt_files(&ctx.home, Some(&key), None) {
            if p.scope == Scope::Project {
                out.push((p.name, Some(key.clone())));
            }
        }
    }
    out.sort_by(|a, b| {
        by_file(
            (a.0.as_str(), a.1.as_ref().map(ProjectKey::as_str)),
            (b.0.as_str(), b.1.as_ref().map(ProjectKey::as_str)),
        )
    });
    out
}

/// The header fields a row of `GET /api/prompts` gives for a prompt holding `text`.
pub(super) struct Head {
    pub(super) header: bool,
    pub(super) description: Option<String>,
    pub(super) model: Option<String>,
    pub(super) inputs: Vec<PromptInputRow>,
}

pub(super) fn prompt_header(text: &str) -> Head {
    match parse_prompt_file(text).header {
        None => Head {
            header: false,
            description: None,
            model: None,
            inputs: Vec::new(),
        },
        Some(h) => Head {
            header: true,
            description: (!h.description.is_empty()).then_some(h.description),
            model: h.model,
            inputs: h
                .inputs
                .into_iter()
                .map(|(name, d)| PromptInputRow {
                    name,
                    required: d.required,
                    default: d.default,
                    description: d.description,
                })
                .collect(),
        },
    }
}

pub(super) fn inputs_json(inputs: &[PromptInputRow]) -> Json {
    json!(inputs)
}

/// The body of `GET /api/prompts`.
pub fn list_prompts(ctx: &Ctx) -> Json {
    let files = prompt_files(ctx);
    let uses = uses_by_prompt(ctx, &files);
    let mut workflows: HashMap<Option<ProjectKey>, Vec<WorkflowFileItem>> = HashMap::new();
    let prompts: Vec<Json> = files
        .iter()
        .map(|(name, project)| {
            let used_by: Vec<Json> = uses
                .get(&prompt_id(project.as_ref(), name))
                .map(|l| l.iter().map(|u| json!(u)).collect())
                .unwrap_or_default();
            let file = StepFileName::Prompt(name.clone());
            let Some(bytes) = read_bytes(&abs_path(ctx, project.as_ref(), &file)) else {
                return json!({
                    "name": name, "project": project, "description": null, "model": null, "header": false,
                    "inputs": [], "errors": ["cannot be read"], "usedBy": used_by,
                });
            };
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let h = prompt_header(&text);
            let context = workflows
                .entry(project.clone())
                .or_insert_with(|| context_workflows(ctx, project.as_ref(), None));
            json!({
                "name": name,
                "project": project,
                "description": h.description,
                "model": h.model,
                "header": h.header,
                "inputs": inputs_json(&h.inputs),
                "errors": prompt_lines(name, &text, context),
                "usedBy": used_by,
            })
        })
        .collect();
    json!({ "folder": tilde(ctx, &ctx.home.join("prompts")), "prompts": prompts })
}

/// The line of a prompt's check line, its own prefix already removed: a header key's line in the whole file.
fn prompt_line(text: &str, line: &str) -> Option<usize> {
    if line == "cannot be read" || line.starts_with("body:") || line.starts_with("header:") {
        return None;
    }
    let at = line.find(": ")?;
    let h = split_header(text);
    let end = h.end?;
    Doc::parse(&h.lines[1..end].join("\n"))
        .line_of_path(&path_segments(&line[..at]))
        .map(|l| l + 1)
}

/// The check lines of the prompt `name` of `project` if it held `text`, each with its line.
pub(super) fn prompt_errors(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &PromptName,
    text: &str,
    overlay: Option<&Overlay>,
) -> Vec<Json> {
    prompt_lines(name, text, &context_workflows(ctx, project, overlay))
        .into_iter()
        .map(|l| {
            let at = prompt_line(text, &l);
            file_error(l, at)
        })
        .collect()
}

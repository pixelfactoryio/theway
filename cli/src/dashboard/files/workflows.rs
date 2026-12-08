//! The workflows list of `GET /api/workflows`, and a workflow's check lines with their lines.

use indexmap::IndexMap;
use serde_json::{Value as Json, json};

use crate::ids::{ProjectKey, WorkflowName};
use crate::io::Overlay;
use crate::language::{Scope, WorkflowFileItem, list_workflow_files, resolve_workflow_file};
use crate::output::warn_quiet;
use crate::project::project_keys;
use crate::text::path_segments;
use crate::yaml::text::Doc;

use crate::dashboard::context::Ctx;
use crate::dashboard::context::tilde;
use crate::dashboard::draw::FILE_PREFIX;

use super::{by_file, own};

/// A workflow file of the home with its check lines.
struct Listed {
    name: WorkflowName,
    project: Option<ProjectKey>,
    item: WorkflowFileItem,
}

pub(super) fn list(
    ctx: &Ctx,
    key: Option<&ProjectKey>,
    overlay: Option<&Overlay>,
) -> Vec<WorkflowFileItem> {
    list_workflow_files(&ctx.home, key, &mut warn_quiet, overlay)
}

/// Every workflow file of the home: the global ones, then each project's own, each with its check lines.
fn workflow_files(ctx: &Ctx) -> Vec<Listed> {
    let mut out: Vec<Listed> = list(ctx, None, None)
        .into_iter()
        .map(|item| Listed {
            name: item.name.clone(),
            project: None,
            item,
        })
        .collect();
    for key in project_keys(&ctx.home) {
        for item in list(ctx, Some(&key), None)
            .into_iter()
            .filter(|i| i.scope == Scope::Project)
        {
            out.push(Listed {
                name: item.name.clone(),
                project: Some(key.clone()),
                item,
            });
        }
    }
    out.sort_by(|a, b| {
        by_file(
            (a.name.as_str(), a.project.as_ref().map(ProjectKey::as_str)),
            (b.name.as_str(), b.project.as_ref().map(ProjectKey::as_str)),
        )
    });
    out
}

/// Where the steps of a resolved workflow run: one place, `mixed`, or null without steps.
fn runs_on_of(places: &[&str]) -> Json {
    let mut set: Vec<&str> = Vec::new();
    for p in places {
        if !set.contains(p) {
            set.push(p);
        }
    }
    match set.as_slice() {
        [] => Json::Null,
        [one] => json!(one),
        _ => json!("mixed"),
    }
}

/// The body of `GET /api/workflows`.
pub fn list_workflows(ctx: &Ctx) -> Json {
    let workflows: Vec<Json> = workflow_files(ctx)
        .into_iter()
        .map(
            |Listed {
                 name,
                 project,
                 item,
             }| {
                let prefix = format!("workflows/{name}.yaml: ");
                let errors: Vec<String> = item.errors.iter().map(|l| own(l, &prefix)).collect();
                let (steps, runs_on) = match &item.doc {
                    None => (Json::Null, Json::Null),
                    Some(doc) => {
                        let places: Vec<&str> =
                            doc.steps.iter().map(|s| s.runs_on.as_str()).collect();
                        (json!(doc.steps.len()), runs_on_of(&places))
                    }
                };
                json!({
                    "name": name,
                    "project": project,
                    "description": item.description,
                    "steps": steps,
                    "runsOn": runs_on,
                    "errors": errors,
                })
            },
        )
        .collect();
    json!({ "folder": tilde(ctx, &ctx.home.join("workflows")), "workflows": workflows })
}

/// The line of a workflow's check line in its parsed text, the line's own prefix already removed.
fn workflow_line(doc: &Doc<'_>, line: &str) -> Option<usize> {
    if FILE_PREFIX.is_match(line) || line.starts_with("version: ") {
        return None;
    }
    if line.starts_with("invalid YAML") {
        return doc.error().map(|e| e.line);
    }
    let at = line.find(": ")?;
    doc.line_of_path(&path_segments(&line[..at]))
}

/// The check lines of the workflow `name` of `project` if it held `text`, each with its line: the lines of
/// `resolve_workflow_file` without the file's own prefix. `text` is parsed once for every line. With `overlay`, the files it holds are read from it.
pub(super) fn workflow_errors(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &WorkflowName,
    text: &str,
    overlay: Option<&Overlay>,
) -> Vec<(String, Option<usize>)> {
    let prefix = format!("workflows/{name}.yaml: ");
    let resolved = resolve_workflow_file(&ctx.home, project, name, &IndexMap::new(), overlay, None);
    let lines: Vec<String> = match resolved {
        Err(e) => e.lines().iter().map(|l| own(l, &prefix)).collect(),
        Ok(_) => Vec::new(),
    };
    let doc = Doc::parse(text);
    lines
        .into_iter()
        .map(|l| {
            let at = workflow_line(&doc, &l);
            (l, at)
        })
        .collect()
}

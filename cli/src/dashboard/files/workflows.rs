//! The workflows list of `GET /api/workflows`, and a workflow's check lines with their lines.

use indexmap::IndexMap;
use serde_json::{Value as Json, json};

use crate::ids::{ProjectKey, WorkflowName};
use crate::io::{Overlay, read_text_in};
use crate::language::schema::is_default_workflow;
use crate::language::{
    Scope, WorkflowFileItem, list_workflow_files, marked_path, resolve_workflow_file,
    workflow_names,
};
use crate::output::warn_quiet;
use crate::project::project_keys;
use crate::text::{Segment, join_and, path_segments};
use crate::yaml::text::{Doc, parse_yaml};

use crate::dashboard::context::Ctx;
use crate::dashboard::context::tilde;
use crate::dashboard::draw::FILE_PREFIX;

use super::{by_file, own};

/// A workflow file of the home with its check lines, and the workflows of its own context (see `second_default`).
struct Listed {
    name: WorkflowName,
    project: Option<ProjectKey>,
    item: WorkflowFileItem,
    context: std::rc::Rc<Vec<WorkflowFileItem>>,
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
    let global = std::rc::Rc::new(list(ctx, None, None));
    let mut out: Vec<Listed> = global
        .iter()
        .map(|item| Listed {
            name: item.name.clone(),
            project: None,
            item: item.clone(),
            context: global.clone(),
        })
        .collect();
    for key in project_keys(&ctx.home) {
        let listed = std::rc::Rc::new(list(ctx, Some(&key), None));
        for item in listed.iter().filter(|i| i.scope == Scope::Project) {
            out.push(Listed {
                name: item.name.clone(),
                project: Some(key.clone()),
                item: item.clone(),
                context: listed.clone(),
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

/// The line `theway workflow` prints when the file `name` of `project` (`None`: a global file) sets `default: true`
/// and so does another workflow of its own context, without its `theway: ` prefix; `None` otherwise. `marked` are
/// the workflows of that context that set it, by name and scope.
fn second_default(
    marked: &[(&WorkflowName, Scope)],
    project: Option<&ProjectKey>,
    name: &WorkflowName,
) -> Option<String> {
    let scope = if project.is_none() {
        Scope::Global
    } else {
        Scope::Project
    };
    if marked.len() < 2 || !marked.contains(&(name, scope)) {
        return None;
    }
    let paths: Vec<String> = marked
        .iter()
        .map(|(n, s)| marked_path(project, n, *s))
        .collect();
    Some(format!("{} both set default: true", join_and(&paths)))
}

/// The workflows of the context of `project` (`None`: the global one) that set `default: true`, by name and scope:
/// each file's `version` and `default` read, nothing resolved. With `overlay`, the files it holds are read from it.
fn default_workflows(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    overlay: Option<&Overlay>,
) -> Vec<(WorkflowName, Scope)> {
    workflow_names(&ctx.home, project, overlay)
        .into_iter()
        .filter(|w| {
            read_text_in(&w.path, overlay)
                .ok()
                .and_then(|t| parse_yaml(&t).ok())
                .is_some_and(|r| {
                    r.is_map() && is_default_workflow(r.get("version"), r.get("default"))
                })
        })
        .filter_map(|w| Some((w.name.workflow()?.clone(), w.scope)))
        .collect()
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
                 context,
             }| {
                let marked: Vec<(&WorkflowName, Scope)> = context
                    .iter()
                    .filter(|w| w.default)
                    .map(|w| (&w.name, w.scope))
                    .collect();
                let second = second_default(&marked, project.as_ref(), &name);
                let prefix = format!("workflows/{name}.yaml: ");
                let mut errors: Vec<String> = item.errors.iter().map(|l| own(l, &prefix)).collect();
                errors.extend(second);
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
                    "default": item.default,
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
/// `resolve_workflow_file` without the file's own prefix, then the second-default line on the `default` key's line.
/// `text` is parsed once for every line. With `overlay`, the files it holds are read from it.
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
    let mut out: Vec<(String, Option<usize>)> = lines
        .into_iter()
        .map(|l| {
            let at = workflow_line(&doc, &l);
            (l, at)
        })
        .collect();
    let defaults = default_workflows(ctx, project, overlay);
    let marked: Vec<(&WorkflowName, Scope)> = defaults.iter().map(|(n, s)| (n, *s)).collect();
    if let Some(second) = second_default(&marked, project, name) {
        out.push((
            second,
            doc.line_of_path(&[Segment::Key("default".to_string())]),
        ));
    }
    out
}

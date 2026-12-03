//! The home's workflow and prompt files as the dashboard reads them: `GET /api/workflows`, `GET /api/prompts` and
//! each file's route, the check of a draft and a workflow's edit. A global file is read with the global folders only;
//! a project's file as that project resolves it.

use axum::http::StatusCode;
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Map, Value as Json, json};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::ids::{Kind, ProjectKey, PromptName, StepFileName, WorkflowName};
use crate::io::{Overlay, PathError, is_file, read_bytes, read_text_in};
use crate::language::schema::{VERSION, is_default_workflow, matrix_of, prompt_ref};
use crate::language::{
    Scope, WorkflowFileItem, list_prompt_files, list_workflow_files, marked_path,
    parse_prompt_file, resolve_workflow_file, workflow_names,
};
use crate::output::warn_quiet;
use crate::project::project_dir;
use crate::store::ChangeStore;
use crate::store::files::sha256;
use crate::text::{Segment, join_and, path_segments, split_header};
use crate::yaml::text::{Doc, Value, parse_yaml};

use super::changes::tilde;
use super::context::{Answer, Ctx, listed_project};
use super::draw::FILE_PREFIX;
use super::edit::apply_workflow_edit;
use super::find_prompt::{PromptHead, PromptInputRow};
use super::requests::WorkflowEdit;
use super::view::workflow_view;

/// The order of a use: as a step, as an on-fail, as a value.
const AS_ORDER: [&str; 3] = ["step", "on-fail", "value"];

/// The home-relative path of a file: `<kind>/<name>.<ext>` or `projects/<key>/<kind>/<name>.<ext>`.
fn rel_path(project: Option<&ProjectKey>, name: &StepFileName) -> String {
    let kind = name.kind();
    match project {
        None => format!("{}/{name}{}", kind.folder(), kind.ext()),
        Some(p) => format!("projects/{p}/{}/{name}{}", kind.folder(), kind.ext()),
    }
}

/// The absolute path of a file of the global folder (`None`) or of the project's own.
pub fn abs_path(ctx: &Ctx, project: Option<&ProjectKey>, name: &StepFileName) -> PathBuf {
    let kind = name.kind();
    let dir = match project {
        None => ctx.home.join(kind.folder()),
        Some(p) => project_dir(&ctx.home, p).join(kind.folder()),
    };
    dir.join(format!("{name}{}", kind.ext()))
}

/// A line without the prefix naming its own file.
fn own(line: &str, prefix: &str) -> String {
    line.strip_prefix(prefix).unwrap_or(line).to_string()
}

/// `items` without repeats, the first occurrence's order kept.
fn unique(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|i| seen.insert(i.clone()))
        .collect()
}

/// Files by name, then a global file before a project's, then by project key.
fn by_file(a: (&str, Option<&str>), b: (&str, Option<&str>)) -> Ordering {
    a.0.cmp(b.0).then_with(|| match (a.1, b.1) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(x), Some(y)) => x.cmp(y),
    })
}

/// A workflow file of the home with its check lines, and the workflows of its own context (see `second_default`).
struct Listed {
    name: WorkflowName,
    project: Option<ProjectKey>,
    item: WorkflowFileItem,
    context: std::rc::Rc<Vec<WorkflowFileItem>>,
}

fn list(ctx: &Ctx, key: Option<&ProjectKey>, overlay: Option<&Overlay>) -> Vec<WorkflowFileItem> {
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
    for key in ctx.store.project_keys() {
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

/// One use of a prompt by a workflow file, as written.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Use {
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
fn prompt_id(project: Option<&ProjectKey>, name: &PromptName) -> String {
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
    for key in ctx.store.project_keys() {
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
fn uses_by_prompt(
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
fn prompt_files(ctx: &Ctx) -> Vec<(PromptName, Option<ProjectKey>)> {
    let mut out: Vec<(PromptName, Option<ProjectKey>)> = list_prompt_files(&ctx.home, None, None)
        .into_iter()
        .map(|p| (p.name, None))
        .collect();
    for key in ctx.store.project_keys() {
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
struct Head {
    header: bool,
    description: Option<String>,
    model: Option<String>,
    inputs: Vec<PromptInputRow>,
}

fn prompt_header(text: &str) -> Head {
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

fn inputs_json(inputs: &[PromptInputRow]) -> Json {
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

/// The project (`None`: the global folder) and the name of `kind` a request names, parsed: the project first, then
/// the name. Else the answer refusing them: an invalid or unlisted project, then an invalid name.
pub fn refused(
    ctx: &Ctx,
    kind: Kind,
    project: Option<&str>,
    name: &str,
) -> Result<(Option<ProjectKey>, StepFileName), Answer> {
    let project = project.map(|p| listed_project(ctx, p)).transpose()?;
    let name = StepFileName::parse(kind, name)
        .map_err(|_| Answer::error(StatusCode::NOT_FOUND, "unknown file"))?;
    Ok((project, name))
}

/// The 500 answer to a file that cannot be read, its error kept for the error log.
pub fn cannot_read(path: &Path, e: std::io::Error) -> Answer {
    Answer::failed(
        "cannot be read",
        format!("cannot be read: {}", PathError::new(path, e)),
    )
}

/// The bytes of the file `name` in the global folder (`None`) or in the project's own folder.
fn read_listed(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &StepFileName,
) -> Result<Vec<u8>, Answer> {
    let path = abs_path(ctx, project, name);
    if !is_file(&path) {
        return Err(Answer::error(StatusCode::NOT_FOUND, "unknown file"));
    }
    fs::read(&path).map_err(|e| cannot_read(&path, e))
}

/// A check line with the line of the file it names.
fn file_error(text: String, line: Option<usize>) -> Json {
    json!({ "text": text, "line": line })
}

/// The check lines of the workflow `name` of `project` if it held `text`, each with its line: the lines of
/// `resolve_workflow_file` without the file's own prefix, then the second-default line on the `default` key's line.
/// `text` is parsed once for every line. With `overlay`, the files it holds are read from it.
fn workflow_errors(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &WorkflowName,
    text: &str,
    overlay: Option<&Overlay>,
) -> Vec<(String, Option<usize>)> {
    let prefix = format!("workflows/{name}.yaml: ");
    let resolved = resolve_workflow_file(&ctx.home, project, name, &IndexMap::new(), overlay);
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

/// The check lines of the prompt `name` of `project` if it held `text`, each with its line.
fn prompt_errors(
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

/// Every prompt of every scope with its header fields: what a workflow's view and edits read of the prompts.
fn prompt_heads(ctx: &Ctx) -> Vec<PromptHead> {
    prompt_files(ctx)
        .into_iter()
        .map(|(name, project)| {
            let file = StepFileName::Prompt(name.clone());
            let h = read_bytes(&abs_path(ctx, project.as_ref(), &file))
                .map(|b| prompt_header(&String::from_utf8_lossy(&b)));
            let (description, model, inputs) = match h {
                None => (None, None, Vec::new()),
                Some(h) => (h.description, h.model, h.inputs),
            };
            PromptHead {
                name,
                project,
                description,
                model,
                inputs,
            }
        })
        .collect()
}

/// The view of the workflow of `project` holding `text`, with its check lines `errors`.
fn view_of(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    text: &str,
    errors: &[(String, Option<usize>)],
) -> Json {
    let lines: Vec<String> = errors.iter().map(|(t, _)| t.clone()).collect();
    workflow_view(text, &lines, &prompt_heads(ctx), project)
}

fn errors_json(errors: &[(String, Option<usize>)]) -> Json {
    Json::Array(
        errors
            .iter()
            .map(|(t, l)| file_error(t.clone(), *l))
            .collect(),
    )
}

/// `GET /api/workflows/global/:name` and `…/projects/:key/:name`, once `refused` parsed them.
pub fn workflow_file(ctx: &Ctx, project: Option<&ProjectKey>, name: &WorkflowName) -> Answer {
    let file = StepFileName::Workflow(name.clone());
    let bytes = match read_listed(ctx, project, &file) {
        Ok(b) => b,
        Err(a) => return a,
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let errors = workflow_errors(ctx, project, name, &text, None);
    Answer::ok(json!({
        "name": name,
        "project": project,
        "path": rel_path(project, &file),
        "text": text,
        "version": sha256(&bytes),
        "errors": errors_json(&errors),
        "view": view_of(ctx, project, &text, &errors),
    }))
}

/// `GET /api/prompts/global/:name` and `…/projects/:key/:name`, once `refused` parsed them.
pub fn prompt_file(ctx: &Ctx, project: Option<&ProjectKey>, name: &PromptName) -> Answer {
    let file = StepFileName::Prompt(name.clone());
    let bytes = match read_listed(ctx, project, &file) {
        Ok(b) => b,
        Err(a) => return a,
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let used_by: Vec<Json> = uses_by_prompt(ctx, &prompt_files(ctx))
        .get(&prompt_id(project, name))
        .map(|l| l.iter().map(|u| json!(u)).collect())
        .unwrap_or_default();
    Answer::ok(json!({
        "name": name,
        "project": project,
        "path": rel_path(project, &file),
        "text": text,
        "version": sha256(&bytes),
        "errors": prompt_errors(ctx, project, name, &text, None),
        "usedBy": used_by,
    }))
}

/// An overlay holding `text` at the path of the file `name`.
fn overlay_of(ctx: &Ctx, project: Option<&ProjectKey>, name: &StepFileName, text: &str) -> Overlay {
    Overlay::from([(abs_path(ctx, project, name), Some(text.to_string()))])
}

/// `POST /api/check`, once `refused` parsed it: the lines the file route would give if the file `name` held `text`,
/// read through an overlay that holds it at the file's path; nothing is written.
pub fn check_draft(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &StepFileName,
    text: &str,
) -> Answer {
    let overlay = overlay_of(ctx, project, name, text);
    let name = match name {
        StepFileName::Workflow(w) => {
            let errors = workflow_errors(ctx, project, w, text, Some(&overlay));
            return Answer::ok(json!({
                "errors": errors_json(&errors),
                "view": view_of(ctx, project, text, &errors),
            }));
        }
        StepFileName::Prompt(p) => p,
    };
    let h = prompt_header(text);
    let mut body = Map::new();
    body.insert(
        "errors".into(),
        Json::Array(prompt_errors(ctx, project, name, text, Some(&overlay))),
    );
    body.insert("header".into(), json!(h.header));
    body.insert("description".into(), json!(h.description));
    body.insert("model".into(), json!(h.model));
    body.insert("inputs".into(), inputs_json(&h.inputs));
    Answer::ok(Json::Object(body))
}

/// `POST /api/workflows/edit`, once `refused` parsed it: `text`, a draft of the workflow `name` of `project`, with
/// `edit` applied (`text` itself when the edit cannot apply), and the lines and view of the result, checked as
/// `check_draft` checks; nothing is written.
pub fn edit_workflow(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &WorkflowName,
    text: &str,
    edit: &WorkflowEdit,
) -> Answer {
    let edited = apply_workflow_edit(text, edit, &prompt_heads(ctx));
    let file = StepFileName::Workflow(name.clone());
    let overlay = overlay_of(ctx, project, &file, &edited);
    let errors = workflow_errors(ctx, project, name, &edited, Some(&overlay));
    Answer::ok(json!({
        "text": edited,
        "errors": errors_json(&errors),
        "view": view_of(ctx, project, &edited, &errors),
    }))
}

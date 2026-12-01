//! The home's workflow and prompt files as the dashboard reads them: `GET /api/workflows`, `GET /api/prompts` and
//! each file's route, the check of a draft and a workflow's edit. A global file is read with the global folders only;
//! a project's file as that project resolves it.

use serde_json::{Map, Value as Json, json};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::ids::is_name;
use crate::io::{Overlay, is_file, read_bytes};
use crate::language::{
    Scope, WorkflowFileItem, list_prompt_files, list_workflow_files, parse_prompt_file,
    resolve_workflow_file,
};
use crate::language_schema::{VERSION, matrix_of, prompt_ref};
use crate::output::warn_quiet;
use crate::project::project_dir;
use crate::step_files::Kind;
use crate::store::ChangeStore;
use crate::store::files::sha256;
use crate::text::{Segment, path_segments, split_header};
use crate::workflow::{join_and, marked_path};
use crate::yaml_text::{Value, parse_yaml, yaml_error_line};

use super::changes::tilde;
use super::context::{Answer, Ctx, known_project, unknown_project};
use super::draw::FILE_PREFIX;
use super::edit::apply_workflow_edit;
use super::find_prompt::{PromptHead, PromptInputRow};
use super::view::{WorkflowEdit, workflow_view};
use super::yaml_nodes::{Doc, Node};

/// The order of a use: as a step, as an on-fail, as a value.
const AS_ORDER: [&str; 3] = ["step", "on-fail", "value"];

/// The home-relative path of a file: `<kind>/<name>.<ext>` or `projects/<key>/<kind>/<name>.<ext>`.
fn rel_path(kind: Kind, project: Option<&str>, name: &str) -> String {
    match project {
        None => format!("{}/{name}{}", kind.folder(), kind.ext()),
        Some(p) => format!("projects/{p}/{}/{name}{}", kind.folder(), kind.ext()),
    }
}

/// The absolute path of a file of the global folder (`None`) or of the project's own.
pub fn abs_path(ctx: &Ctx, kind: Kind, project: Option<&str>, name: &str) -> PathBuf {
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
    name: String,
    project: Option<String>,
    item: WorkflowFileItem,
    context: std::rc::Rc<Vec<WorkflowFileItem>>,
}

fn list(ctx: &Ctx, key: Option<&str>, overlay: Option<&Overlay>) -> Vec<WorkflowFileItem> {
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
            (&a.name, a.project.as_deref()),
            (&b.name, b.project.as_deref()),
        )
    });
    out
}

/// The line `theway workflow` prints when the file `name` of `project` (`None`: a global file) sets `default: true`
/// and so does another workflow of its own context, without its `theway: ` prefix; `None` otherwise.
fn second_default(
    context: &[WorkflowFileItem],
    project: Option<&str>,
    name: &str,
) -> Option<String> {
    let marked: Vec<&WorkflowFileItem> = context.iter().filter(|w| w.default).collect();
    let scope = if project.is_none() {
        Scope::Global
    } else {
        Scope::Project
    };
    if marked.len() < 2 || !marked.iter().any(|w| w.name == name && w.scope == scope) {
        return None;
    }
    let paths: Vec<String> = marked
        .iter()
        .map(|w| marked_path(project, &w.name, w.scope))
        .collect();
    Some(format!("{} both set default: true", join_and(&paths)))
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
                let second = second_default(&context, project.as_deref(), &name);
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
    json!({ "folder": tilde(&ctx.home.join("workflows")), "workflows": workflows })
}

/// One use of a prompt by a workflow file, as written.
#[derive(Clone, Debug, PartialEq)]
struct Use {
    workflow: String,
    project: Option<String>,
    step: usize,
    as_: &'static str,
}

impl Use {
    fn to_json(&self) -> Json {
        json!({ "workflow": self.workflow, "project": self.project, "step": self.step, "as": self.as_ })
    }
}

/// The prompts a workflow's text uses, as written: a step's `uses` (`step`), its `on-fail` or its on-fail map's
/// `uses` (`on-fail`), a value of its `with`, of its on-fail map's `with` or of its valid `matrix` (`value`). Nothing
/// when the root is not a `theway.workflow/v1beta1` map with a `steps` list.
fn uses_of(text: &str) -> Vec<(String, usize, &'static str)> {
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
        (&a.workflow, a.project.as_deref()),
        (&b.workflow, b.project.as_deref()),
    )
    .then_with(|| a.step.cmp(&b.step))
    .then_with(|| {
        let at = |s: &str| AS_ORDER.iter().position(|x| *x == s).unwrap_or(0);
        at(a.as_).cmp(&at(b.as_))
    })
}

/// A prompt file's id in the uses map: `<project>/<name>`, `/<name>` for a global one.
fn prompt_id(project: Option<&str>, name: &str) -> String {
    format!("{}/{name}", project.unwrap_or(""))
}

/// The uses of every prompt file, by its id: a global workflow counts for the global prompt of that name, a
/// project's workflow for its project's own prompt of that name, else the global one.
fn uses_by_prompt(ctx: &Ctx, prompts: &[(String, Option<String>)]) -> HashMap<String, Vec<Use>> {
    let listed: HashSet<String> = prompts
        .iter()
        .map(|(n, p)| prompt_id(p.as_deref(), n))
        .collect();
    let mut out: HashMap<String, Vec<Use>> = HashMap::new();
    for Listed { name, project, .. } in workflow_files(ctx) {
        let Some(bytes) = read_bytes(&abs_path(ctx, Kind::Workflows, project.as_deref(), &name))
        else {
            continue;
        };
        for (prompt, step, as_) in uses_of(&String::from_utf8_lossy(&bytes)) {
            let own_id = prompt_id(project.as_deref(), &prompt);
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
    project: Option<&str>,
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
fn prompt_lines(name: &str, text: &str, workflows: &[WorkflowFileItem]) -> Vec<String> {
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
fn prompt_files(ctx: &Ctx) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = list_prompt_files(&ctx.home, None, None)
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
    out.sort_by(|a, b| by_file((&a.0, a.1.as_deref()), (&b.0, b.1.as_deref())));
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
    Json::Array(inputs.iter().map(PromptInputRow::to_json).collect())
}

/// The body of `GET /api/prompts`.
pub fn list_prompts(ctx: &Ctx) -> Json {
    let files = prompt_files(ctx);
    let uses = uses_by_prompt(ctx, &files);
    let mut workflows: HashMap<Option<String>, Vec<WorkflowFileItem>> = HashMap::new();
    let prompts: Vec<Json> = files
        .iter()
        .map(|(name, project)| {
            let used_by: Vec<Json> = uses
                .get(&prompt_id(project.as_deref(), name))
                .map(|l| l.iter().map(Use::to_json).collect())
                .unwrap_or_default();
            let Some(bytes) = read_bytes(&abs_path(ctx, Kind::Prompts, project.as_deref(), name)) else {
                return json!({
                    "name": name, "project": project, "description": null, "model": null, "header": false,
                    "inputs": [], "errors": ["cannot be read"], "usedBy": used_by,
                });
            };
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let h = prompt_header(&text);
            let context = workflows
                .entry(project.clone())
                .or_insert_with(|| context_workflows(ctx, project.as_deref(), None));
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
    json!({ "folder": tilde(&ctx.home.join("prompts")), "prompts": prompts })
}

/// The line of a list item's `-`: the first `-` found going back from the item's start, over white space and
/// comments.
fn dash_line(doc: &Doc<'_>, start: usize) -> usize {
    let text = doc.text;
    let bytes = text.as_bytes();
    let mut i = start as isize - 1;
    loop {
        while i >= 0 && bytes[i as usize].is_ascii_whitespace() {
            i -= 1;
        }
        if i < 0 || bytes[i as usize] == b'-' {
            break;
        }
        // On a comment's text: go back to before its `#` (at the line's start or after white space).
        let line_start = text[..=i as usize].rfind('\n').map_or(0, |p| p + 1);
        let line = &text[line_start..=i as usize];
        let hash = line
            .char_indices()
            .find(|&(at, c)| c == '#' && (at == 0 || line[..at].ends_with(char::is_whitespace)));
        let Some((at, _)) = hash else { break };
        i = (line_start + at) as isize - 1;
    }
    let at = if i >= 0 && bytes[i as usize] == b'-' {
        i as usize
    } else {
        start
    };
    doc.line_of(at)
}

/// The line (from 1) of the deepest segment of `segments` present in `text`'s YAML: a key's line, or for a list index
/// the line of that item's `-`; `None` when not even the first segment is present.
pub fn line_of_path(text: &str, segments: &[Segment]) -> Option<usize> {
    let doc = Doc::parse(text)?;
    let mut node: Option<&Node> = doc.root.as_ref();
    let mut line = None;
    for seg in segments {
        let Some(n) = node else { break };
        match seg {
            Segment::Key(k) if n.is_map() => {
                let Some((key, value)) = n.pairs().iter().find(|(key, _)| {
                    key.scalar()
                        .is_some_and(|v| crate::yaml_text::key_text(v) == *k)
                }) else {
                    break;
                };
                line = Some(doc.line_of(key.start));
                node = Some(value);
            }
            Segment::Index(i) if n.is_seq() => {
                let Some(item) = n.items().get(*i) else { break };
                line = Some(dash_line(&doc, item.start));
                node = Some(item);
            }
            _ => break,
        }
    }
    line
}

/// The line of a workflow's check line, its own prefix already removed.
fn workflow_line(text: &str, line: &str) -> Option<usize> {
    if FILE_PREFIX.is_match(line) || line.starts_with("version: ") {
        return None;
    }
    if line.starts_with("invalid YAML") {
        return yaml_error_line(text);
    }
    let at = line.find(": ")?;
    line_of_path(text, &path_segments(&line[..at]))
}

/// The line of a prompt's check line, its own prefix already removed: a header key's line in the whole file.
fn prompt_line(text: &str, line: &str) -> Option<usize> {
    if line == "cannot be read" || line.starts_with("body:") || line.starts_with("header:") {
        return None;
    }
    let at = line.find(": ")?;
    let h = split_header(text);
    let end = h.end?;
    line_of_path(&h.lines[1..end].join("\n"), &path_segments(&line[..at])).map(|l| l + 1)
}

/// The answer refusing an unlisted project or an invalid name, `None` when both are valid.
pub fn refused(ctx: &Ctx, project: Option<&str>, name: &str) -> Option<Answer> {
    if let Some(p) = project
        && !known_project(ctx, p)
    {
        return Some(unknown_project());
    }
    if !is_name(name) {
        return Some(Answer::error(404, "unknown file"));
    }
    None
}

/// The bytes of the file `name` of `kind` in the global folder (`None`) or in the project's own folder.
fn read_listed(
    ctx: &Ctx,
    kind: Kind,
    project: Option<&str>,
    name: &str,
) -> Result<Vec<u8>, Answer> {
    if let Some(r) = refused(ctx, project, name) {
        return Err(r);
    }
    let path = abs_path(ctx, kind, project, name);
    if !is_file(&path) {
        return Err(Answer::error(404, "unknown file"));
    }
    read_bytes(&path).ok_or_else(|| Answer::error(500, "cannot be read"))
}

/// A check line with the line of the file it names.
fn file_error(text: String, line: Option<usize>) -> Json {
    json!({ "text": text, "line": line })
}

/// The check lines of the workflow `name` of `project` if it held `text`, each with its line: the lines of
/// `resolve_workflow_file` without the file's own prefix, then the second-default line on the `default` key's line.
/// With `overlay`, the files it holds are read from it.
fn workflow_errors(
    ctx: &Ctx,
    project: Option<&str>,
    name: &str,
    text: &str,
    overlay: Option<&Overlay>,
) -> Vec<(String, Option<usize>)> {
    let prefix = format!("workflows/{name}.yaml: ");
    let lines: Vec<String> = match resolve_workflow_file(&ctx.home, project, name, &[], overlay) {
        Err(errors) => errors.iter().map(|l| own(l, &prefix)).collect(),
        Ok(_) => Vec::new(),
    };
    let mut out: Vec<(String, Option<usize>)> = lines
        .into_iter()
        .map(|l| {
            let at = workflow_line(text, &l);
            (l, at)
        })
        .collect();
    if let Some(second) = second_default(&list(ctx, project, overlay), project, name) {
        out.push((
            second,
            line_of_path(text, &[Segment::Key("default".to_string())]),
        ));
    }
    out
}

/// The check lines of the prompt `name` of `project` if it held `text`, each with its line.
fn prompt_errors(
    ctx: &Ctx,
    project: Option<&str>,
    name: &str,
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
            let h = read_bytes(&abs_path(ctx, Kind::Prompts, project.as_deref(), &name))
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
    project: Option<&str>,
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

/// `GET /api/workflows/global/:name` and `…/projects/:key/:name`.
pub fn workflow_file(ctx: &Ctx, project: Option<&str>, name: &str) -> Answer {
    let bytes = match read_listed(ctx, Kind::Workflows, project, name) {
        Ok(b) => b,
        Err(a) => return a,
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let errors = workflow_errors(ctx, project, name, &text, None);
    Answer::ok(json!({
        "name": name,
        "project": project,
        "path": rel_path(Kind::Workflows, project, name),
        "text": text,
        "version": sha256(&bytes),
        "errors": errors_json(&errors),
        "view": view_of(ctx, project, &text, &errors),
    }))
}

/// `GET /api/prompts/global/:name` and `…/projects/:key/:name`.
pub fn prompt_file(ctx: &Ctx, project: Option<&str>, name: &str) -> Answer {
    let bytes = match read_listed(ctx, Kind::Prompts, project, name) {
        Ok(b) => b,
        Err(a) => return a,
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let used_by: Vec<Json> = uses_by_prompt(ctx, &prompt_files(ctx))
        .get(&prompt_id(project, name))
        .map(|l| l.iter().map(Use::to_json).collect())
        .unwrap_or_default();
    Answer::ok(json!({
        "name": name,
        "project": project,
        "path": rel_path(Kind::Prompts, project, name),
        "text": text,
        "version": sha256(&bytes),
        "errors": prompt_errors(ctx, project, name, &text, None),
        "usedBy": used_by,
    }))
}

/// An overlay holding `text` at the path of the file `name` of `kind`.
fn overlay_of(ctx: &Ctx, kind: Kind, project: Option<&str>, name: &str, text: &str) -> Overlay {
    Overlay::from([(abs_path(ctx, kind, project, name), Some(text.to_string()))])
}

/// `POST /api/check`: the lines the file route would give if the file `name` of `kind` held `text`, read through an
/// overlay that holds it at the file's path; nothing is written.
pub fn check_draft(ctx: &Ctx, kind: Kind, project: Option<&str>, name: &str, text: &str) -> Answer {
    if let Some(r) = refused(ctx, project, name) {
        return r;
    }
    let overlay = overlay_of(ctx, kind, project, name, text);
    if kind == Kind::Workflows {
        let errors = workflow_errors(ctx, project, name, text, Some(&overlay));
        return Answer::ok(json!({
            "errors": errors_json(&errors),
            "view": view_of(ctx, project, text, &errors),
        }));
    }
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

/// `POST /api/workflows/edit`: `text`, a draft of the workflow `name` of `project`, with `edit` applied (`text` itself
/// when the edit cannot apply), and the lines and view of the result, checked as `check_draft` checks; nothing is
/// written.
pub fn edit_workflow(
    ctx: &Ctx,
    project: Option<&str>,
    name: &str,
    text: &str,
    edit: &WorkflowEdit,
) -> Answer {
    if let Some(r) = refused(ctx, project, name) {
        return r;
    }
    let edited = apply_workflow_edit(text, edit, &prompt_heads(ctx));
    let overlay = overlay_of(ctx, Kind::Workflows, project, name, &edited);
    let errors = workflow_errors(ctx, project, name, &edited, Some(&overlay));
    Answer::ok(json!({
        "text": edited,
        "errors": errors_json(&errors),
        "view": view_of(ctx, project, &edited, &errors),
    }))
}

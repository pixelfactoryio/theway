//! One file's routes: a workflow or prompt file read with its check lines, a draft's check and a workflow's edit.

use axum::http::StatusCode;
use serde_json::{Map, Value as Json, json};
use std::fs;

use crate::ids::{ProjectKey, PromptName, StepFileName, WorkflowName};
use crate::io::{Overlay, is_file, read_bytes};
use crate::language::RemoteFiles;
use crate::language::schema::remote_ref;
use crate::store::files::sha256;
use crate::yaml::text::{Doc, Node};

use crate::dashboard::context::{Answer, Ctx};
use crate::dashboard::edit::apply_workflow_edit;
use crate::dashboard::find_prompt::{PromptHead, RemoteHead, RemoteHeads};
use crate::dashboard::requests::WorkflowEdit;
use crate::dashboard::view::workflow_view;

use super::prompts::{
    inputs_json, prompt_errors, prompt_files, prompt_header, prompt_id, uses_by_prompt,
};
use super::workflows::workflow_errors;
use super::{abs_path, cannot_read, file_error};

/// The home-relative path of a file: `<kind>/<name>.<ext>` or `projects/<key>/<kind>/<name>.<ext>`.
fn rel_path(project: Option<&ProjectKey>, name: &StepFileName) -> String {
    let kind = name.kind();
    match project {
        None => format!("{}/{name}{}", kind.folder(), kind.ext()),
        Some(p) => format!("projects/{p}/{}/{name}{}", kind.folder(), kind.ext()),
    }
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

/// The header fields of each remote prompt a workflow's steps and on-fails name that the lock resolves, by its `uses`
/// as written; nothing is fetched.
fn remote_heads(ctx: &Ctx, text: &str) -> RemoteHeads {
    let doc = Doc::parse(text);
    let Some(steps) = doc.root.as_ref().and_then(|r| r.get("steps")) else {
        return RemoteHeads::new();
    };
    let mut files = RemoteFiles::new(&ctx.home);
    let mut heads = RemoteHeads::new();
    for step in steps.items() {
        let on_fail = step.get("on-fail");
        let named = [
            step.get("uses"),
            on_fail.and_then(|o| if o.is_map() { o.get("uses") } else { Some(o) }),
        ];
        for uses in named.into_iter().flatten().filter_map(Node::str) {
            if heads.contains_key(uses) {
                continue;
            }
            let Some(r) = remote_ref(uses, ".md") else {
                continue;
            };
            let Some(bytes) = files.file(&r).and_then(|f| read_bytes(&f)) else {
                continue;
            };
            let h = prompt_header(&String::from_utf8_lossy(&bytes));
            heads.insert(
                uses.to_string(),
                RemoteHead {
                    description: h.description,
                    model: h.model,
                },
            );
        }
    }
    heads
}

/// The view of the workflow of `project` holding `text`, with its check lines `errors`.
fn view_of(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    text: &str,
    errors: &[(String, Option<usize>)],
) -> Json {
    let lines: Vec<String> = errors.iter().map(|(t, _)| t.clone()).collect();
    workflow_view(
        text,
        &lines,
        &prompt_heads(ctx),
        &remote_heads(ctx, text),
        project,
    )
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

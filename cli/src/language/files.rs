//! The workflow and prompt files of the home and of a project, by scope.

use indexmap::IndexMap;
use std::path::{Path, PathBuf};

use crate::change::text::non_empty;
use crate::ids::{Kind, ProjectKey, PromptName, StepFileName, WorkflowName};
use crate::io::{Overlay, read_text_in, shown};
use crate::language::document::ResolvedWorkflow;
use crate::language::prompt::parse_prompt_file;
use crate::language::resolve::{WorkflowError, resolve_workflow_file};
use crate::language::schema::is_default_workflow;
use crate::step_files::{dirs_of, names_in};
use crate::yaml::text::{parse_yaml, scalar_text};

/// Whether a file is a project's own or a global one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Project,
    Global,
}

/// The home-relative path of a workflow file of the project `key`'s context: `workflows/<name>.yaml` for a global
/// row (whatever the key, `None` included), or `projects/<key>/workflows/<name>.yaml`.
pub fn marked_path(key: Option<&ProjectKey>, name: &WorkflowName, scope: Scope) -> String {
    match (scope, key) {
        (Scope::Project, Some(k)) => format!("projects/{k}/workflows/{name}.yaml"),
        _ => format!("workflows/{name}.yaml"),
    }
}

/// A named file of a scope.
pub struct Scoped {
    pub name: StepFileName,
    pub scope: Scope,
    pub path: PathBuf,
}

/// The names of `kind` files in the project folder and the home, a project file hiding the global one, sorted; the
/// `None` key lists the home's global folder only, every row with scope `Global`.
fn scoped_names(
    home: &Path,
    key: Option<&ProjectKey>,
    kind: Kind,
    overlay: Option<&Overlay>,
    mut rejected: Option<&mut dyn FnMut(&Path)>,
) -> Vec<Scoped> {
    let dirs = dirs_of(home, key, kind);
    let global_dir = dirs[dirs.len() - 1].clone();
    let own_dir = (dirs.len() > 1).then(|| dirs[0].clone());
    let own = match &own_dir {
        None => Vec::new(),
        Some(d) => names_in(
            d,
            kind,
            rejected.as_mut().map(|r| &mut **r as &mut dyn FnMut(&Path)),
            overlay,
        ),
    };
    let globals = names_in(
        &global_dir,
        kind,
        rejected.as_mut().map(|r| &mut **r as &mut dyn FnMut(&Path)),
        overlay,
    );
    let mut out: Vec<Scoped> = Vec::new();
    if let Some(d) = &own_dir {
        for name in &own {
            out.push(Scoped {
                path: d.join(format!("{name}{}", kind.ext())),
                name: name.clone(),
                scope: Scope::Project,
            });
        }
    }
    for name in globals.into_iter().filter(|n| !own.contains(n)) {
        out.push(Scoped {
            path: global_dir.join(format!("{name}{}", kind.ext())),
            name,
            scope: Scope::Global,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The workflow files `list_workflow_files` lists, without reading them: each one's name, scope and path. A `.yaml`
/// file whose stem is not a valid name is left out.
pub fn workflow_names(
    home: &Path,
    key: Option<&ProjectKey>,
    overlay: Option<&Overlay>,
) -> Vec<Scoped> {
    scoped_names(home, key, Kind::Workflows, overlay, None)
}

/// One workflow file of a project, as `list_workflow_files` lists it: `errors` holds every error line of its resolve
/// (empty when it resolves), `error` the first one, `v1` whether it is a `theway.workflow/v1` file, and `doc` the
/// resolved document (`None` when it does not resolve).
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowFileItem {
    pub name: WorkflowName,
    pub scope: Scope,
    pub description: Option<String>,
    pub default: bool,
    pub v1: bool,
    pub error: Option<String>,
    pub errors: Vec<String>,
    pub doc: Option<ResolvedWorkflow>,
}

/// One prompt file of a project, as `list_prompt_files` lists it; `error` is its first header rule error.
#[derive(Clone, Debug, PartialEq)]
pub struct PromptFileItem {
    pub name: PromptName,
    pub scope: Scope,
    pub description: Option<String>,
    pub step: bool,
    pub error: Option<String>,
}

/// Every workflow file of a project and of the home, a project file hiding the global one of the same name, sorted
/// by name: its description (`None` when unreadable), its `default` (false for a file of another version), every
/// error line of `resolve_workflow_file` (the first also as `error`) and its resolved document. A `.yaml` file whose
/// stem is not a valid name is warned about and left out. The `None` key lists and checks the home's global files
/// with the global folders only.
pub fn list_workflow_files(
    home: &Path,
    key: Option<&ProjectKey>,
    warn: &mut dyn FnMut(&str, &str),
    overlay: Option<&Overlay>,
) -> Vec<WorkflowFileItem> {
    let mut rejected = |path: &Path| {
        let rel = path.strip_prefix(home).map_or_else(|_| shown(path), shown);
        warn(&rel, "not a valid workflow name");
    };
    let found = scoped_names(home, key, Kind::Workflows, overlay, Some(&mut rejected));
    found
        .into_iter()
        .filter_map(|s| Some((s.name.workflow()?.clone(), s.scope, s.path)))
        .map(|(name, scope, path)| {
            let root = read_text_in(&path, overlay)
                .ok()
                .and_then(|t| parse_yaml(&t).ok());
            let description = root
                .as_ref()
                .filter(|r| r.is_map() && non_empty(r.get("description")))
                .and_then(|r| r.get("description"))
                .map(scalar_text);
            let default = root.as_ref().is_some_and(|r| {
                r.is_map() && is_default_workflow(r.get("version"), r.get("default"))
            });
            let result = resolve_workflow_file(home, key, &name, &IndexMap::new(), overlay, None);
            let v1 = matches!(result, Err(WorkflowError::V1(_)));
            let (doc, errors) = match result {
                Ok(doc) => (Some(doc), Vec::new()),
                Err(e) => (None, e.lines()),
            };
            WorkflowFileItem {
                name,
                scope,
                description,
                default,
                v1,
                error: errors.first().cloned(),
                errors,
                doc,
            }
        })
        .collect()
}

/// Every `.md` file of the project's and the home's `prompts/` folders, `.default.md` copies left out, a project
/// file hiding the global one, sorted by name: its header's description (else `None`), `step`: whether it has a
/// header that passes the header rules, and `error`: the first header rule error.
pub fn list_prompt_files(
    home: &Path,
    key: Option<&ProjectKey>,
    overlay: Option<&Overlay>,
) -> Vec<PromptFileItem> {
    scoped_names(home, key, Kind::Prompts, overlay, None)
        .into_iter()
        .filter_map(|s| Some((s.name.prompt()?.clone(), s.scope, s.path)))
        .map(|(name, scope, path)| {
            let parsed = read_text_in(&path, overlay)
                .ok()
                .map(|t| parse_prompt_file(&t));
            let (header, errors) = match parsed {
                Some(p) => (p.header, p.header_errors),
                None => (None, Vec::new()),
            };
            let description = header
                .as_ref()
                .filter(|h| !h.description.is_empty())
                .map(|h| h.description.clone());
            PromptFileItem {
                name,
                scope,
                description,
                step: header.is_some() && errors.is_empty(),
                error: errors.first().cloned(),
            }
        })
        .collect()
}

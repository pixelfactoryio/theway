//! A workflow file resolved: its errors and the resolved document.

use indexmap::IndexMap;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::change::text::non_empty;
use crate::ids::{Kind, ProjectKey, StepFileName, WorkflowName};
use crate::io::{Overlay, read_text_in, shown};
use crate::language::document::{
    ResolvedInput, ResolvedOnFail, ResolvedStep, ResolvedWorkflow, StepRun,
};
use crate::language::prompt::{Decl, Failed, declarations};
use crate::language::rule;
use crate::language::schema::{
    POINTER_REFUSED_KEYS, REF, RemoteRef, RunsOn, VERSION, WORKFLOW_KEYS, remote_workflow_ref,
    runs_on_value,
};
use crate::language::step::{
    ByKey, Ctx, FirstUse, LockSlot, Prompt, Step, check_step, lines_of, locate,
};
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

/// A workflow file's text parsed and its `version` checked: its root map, or the line that refuses it, prefixed with
/// `rel`.
fn parse_root(rel: &str, text: &str) -> Result<Value, WorkflowError> {
    let line = |text: String| WorkflowError::Lines(vec![text]);
    let root = parse_yaml(text).map_err(|e| line(format!("{rel}: {}", e.reason)))?;
    let version = root.get("version").and_then(Value::as_str);
    if version == Some(V1) {
        return Err(WorkflowError::V1(rel.to_string()));
    }
    if !root.is_map() || version != Some(VERSION) {
        return Err(line(format!("{rel}: version: must be {VERSION}")));
    }
    Ok(root)
}

/// The lines of the root keys `description` and `default`, grouped under their key.
fn head_lines(rel: &str, root: &Value, by_key: &mut ByKey) {
    if root.has("description") && !non_empty(root.get("description")) {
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
}

/// The `unknown key` line of each root key that is not a workflow key, grouped under its key.
fn unknown_lines(rel: &str, entries: &[(Value, Value)], by_key: &mut ByKey) {
    for (k, _) in entries {
        let k = key_text(k);
        if !WORKFLOW_KEYS.contains(&k.as_str()) {
            by_key
                .entry(k.clone())
                .or_default()
                .push(format!("{rel}: {}: unknown key", escaped(&k)));
        }
    }
}

/// The lines of `by_key` in the order of the root's keys.
fn in_key_order(entries: &[(Value, Value)], by_key: &ByKey) -> Vec<String> {
    entries
        .iter()
        .flat_map(|(k, _)| lines_of(by_key, &key_text(k)).iter().cloned())
        .collect()
}

/// A workflow with steps, checked: its error lines in file order, then its missing keys; where it runs and its
/// steps. Its inputs go to `ctx.inputs`.
struct Checked {
    lines: Vec<String>,
    runs_on: Option<RunsOn>,
    steps: Vec<Option<Step>>,
}

/// Checks the root map of a workflow with steps, read from the project, the home or a repository (`ctx.repo`).
fn check_workflow(ctx: &mut Ctx<'_>, root: &Value) -> Checked {
    let rel = ctx.rel.clone();
    let entries = root.entries().unwrap_or_default();
    let mut by_key = ByKey::new();
    head_lines(&rel, root, &mut by_key);
    // A workflow of a repository that points to another one is refused on its `uses` alone: the `runs-on` and
    // `steps` it leaves out, as a pointer does, are not reported as missing.
    let refused_pointer = root.has("uses") && ctx.repo.is_some();
    if refused_pointer {
        by_key.entry("uses".to_string()).or_default().push(format!(
            "{rel}: uses: a workflow of a repository cannot use another workflow"
        ));
    }
    if root.has("with") && !root.has("uses") {
        by_key
            .entry("with".to_string())
            .or_default()
            .push(format!("{rel}: with: needs uses"));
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
                    steps.push(check_step(ctx, raw, i, runs_on, &mut lines));
                }
                by_key.entry("steps".to_string()).or_default().extend(lines);
            }
            _ => by_key
                .entry("steps".to_string())
                .or_default()
                .push(format!("{rel}: steps: must be a non-empty list")),
        }
    }
    unknown_lines(&rel, entries, &mut by_key);
    let mut lines = in_key_order(entries, &by_key);
    if !root.has("description") {
        lines.push(format!("{rel}: description: {}", rule::NON_EMPTY));
    }
    if !root.has("runs-on") && !refused_pointer {
        lines.push(format!("{rel}: runs-on: {}", rule::RUNS_ON));
    }
    if !root.has("steps") && !refused_pointer {
        lines.push(format!("{rel}: steps: must be a non-empty list"));
    }
    Checked {
        lines,
        runs_on,
        steps,
    }
}

/// The `--input` lines of a workflow whose inputs are `decls`, `rel` naming it: an input it does not declare, a
/// value that fails the change-ID rule or the pattern, and, when any input is given, each required input not given.
/// An empty value is an input not given: no rule checks it.
fn input_lines(
    rel: &str,
    decls: &IndexMap<String, Decl>,
    inputs: &IndexMap<String, String>,
) -> Vec<String> {
    let mut errors = Vec::new();
    // A required input given as `--input <name>=` counts as not given.
    let missing =
        |n: &str, decl: &Decl| decl.input.required && inputs.get(n).is_none_or(String::is_empty);
    for (n, v) in inputs {
        match decls.get(n) {
            None => errors.push(format!(
                "--input {}: {rel} declares no such input",
                escaped(n)
            )),
            Some(_) if v.is_empty() => {}
            Some(decl) => match decl.failed(v) {
                Some(Failed::ChangeId(reason)) => errors.push(format!("--input {n}: {reason}")),
                Some(Failed::Pattern(re)) => {
                    errors.push(format!("--input {n}: must match {}", escaped(re.as_str())));
                }
                None => {}
            },
        }
    }
    if !inputs.is_empty() {
        for (n, decl) in decls {
            if missing(n, decl) {
                errors.push(format!("--input {n}: required input is not given"));
            }
        }
    }
    errors
}

/// The workflow `name` of a project, checked and resolved: found in the project folder, then the home (the overlay
/// first), every rule checked and every error collected in file order as `<rel>: <where>: <message>`. A workflow
/// whose root holds `uses` points to a workflow of a repository and resolves as it, its `with` presets applied.
/// `inputs` holds the `--input` values; empty means none given. The `None` key reads the home's global folders only.
/// Nothing is fetched or written. A `first_use` collects the refs to lock before the workflow is resolved again.
pub fn resolve_workflow_file(
    home: &Path,
    key: Option<&ProjectKey>,
    name: &WorkflowName,
    inputs: &IndexMap<String, String>,
    overlay: Option<&Overlay>,
    first_use: Option<&FirstUse>,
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
    let root = parse_root(&rel, &text)?;
    let mut ctx = Ctx {
        home,
        key,
        overlay,
        rel: rel.clone(),
        inputs: IndexMap::new(),
        prompts: HashMap::new(),
        lock: LockSlot::new(first_use),
        repo: None,
    };
    if root.has("uses") {
        return resolve_pointer(ctx, name, &file, &root, inputs);
    }
    let checked = check_workflow(&mut ctx, &root);
    resolved(
        &rel,
        ctx,
        checked,
        Head {
            name: name.to_string(),
            file: &file,
            uses: None,
            root: &root,
        },
        inputs,
    )
}

/// The file of a workflow of a repository, found through the lock and the cache, and the context it is checked in:
/// `rel` the ref as written, prompts of the local form read from the repository, the lock `lock`. `None` when it
/// cannot be found, its lines in `out`, `prefix` heading them.
fn locate_remote<'a>(
    home: &'a Path,
    written: &str,
    r: &RemoteRef,
    prefix: &str,
    mut lock: LockSlot,
    out: &mut Vec<String>,
) -> Option<(PathBuf, Ctx<'a>)> {
    let (file, repo) = locate(home, &mut lock, r, prefix, out)?;
    let ctx = Ctx {
        home,
        key: None,
        overlay: None,
        rel: written.to_string(),
        inputs: IndexMap::new(),
        prompts: HashMap::new(),
        lock,
        repo: Some(repo),
    };
    Some((file, ctx))
}

/// A workflow of a repository, read and checked: its file, its root map, the context it was checked in and what the
/// check found.
struct Remote<'a> {
    file: PathBuf,
    root: Value,
    ctx: Ctx<'a>,
    checked: Checked,
}

/// How reading a workflow of a repository ended.
enum RemoteRead<'a> {
    /// The ref could not be located: its lines, headed with the prefix given.
    Unlocated(Vec<String>),
    /// The file could not be read, or its root could not be parsed.
    Unreadable(WorkflowError),
    /// The workflow, checked.
    Checked(Box<Remote<'a>>),
}

/// The workflow of a repository `written` names (`r` parsed), located through the lock and the cache with `lock`,
/// read, parsed with the ref as written as the prefix of its lines, and checked.
fn read_remote<'a>(
    home: &'a Path,
    written: &str,
    r: &RemoteRef,
    prefix: &str,
    lock: LockSlot,
) -> RemoteRead<'a> {
    let mut lines = Vec::new();
    let Some((file, mut ctx)) = locate_remote(home, written, r, prefix, lock, &mut lines) else {
        return RemoteRead::Unlocated(lines);
    };
    let root = match read_text_in(&file, None)
        .map_err(|e| WorkflowError::Lines(vec![format!("{written}: cannot be read: {e}")]))
        .and_then(|text| parse_root(written, &text))
    {
        Ok(root) => root,
        Err(e) => return RemoteRead::Unreadable(e),
    };
    let checked = check_workflow(&mut ctx, &root);
    RemoteRead::Checked(Box::new(Remote {
        file,
        root,
        ctx,
        checked,
    }))
}

/// The workflow of a repository `written` names, `<owner>/<repo>/<path>.yaml@<ref>`, read through the lock and the
/// cache, checked as a workflow of the project is with the ref as written as the prefix of its lines, and resolved.
/// Nothing is fetched, and nothing of the project folder or the home but the lock and the cache is read. A
/// `first_use` collects the refs to lock, as for a workflow of the project.
pub fn resolve_workflow_ref(
    home: &Path,
    written: &str,
    inputs: &IndexMap<String, String>,
    first_use: Option<&FirstUse>,
) -> Result<ResolvedWorkflow, WorkflowError> {
    let Some(r) = remote_workflow_ref(written) else {
        return Err(WorkflowError::Lines(vec![format!(
            "invalid workflow '{}': must be a workflow name or <owner>/<repo>/<path>.yaml@<ref>",
            escaped(written)
        )]));
    };
    let Remote {
        file,
        root,
        ctx,
        checked,
    } = match read_remote(home, written, &r, written, LockSlot::new(first_use)) {
        RemoteRead::Unlocated(lines) => return Err(WorkflowError::Lines(lines)),
        RemoteRead::Unreadable(e) => return Err(e),
        RemoteRead::Checked(remote) => *remote,
    };
    resolved(
        written,
        ctx,
        checked,
        Head {
            name: written.to_string(),
            file: &file,
            uses: None,
            root: &root,
        },
        inputs,
    )
}

/// The `with` map of a workflow that points to `target` (its ref as written and its inputs, `None` when it could not
/// be read): its lines go to `out`, and each value that passes, written out as text, is returned by input name.
fn preset_lines(
    rel: &str,
    v: Option<&Value>,
    target: Option<(&str, &IndexMap<String, Decl>)>,
    out: &mut Vec<String>,
) -> IndexMap<String, String> {
    let mut presets = IndexMap::new();
    if let Some(v) = v
        && *v != Value::Null
        && !v.is_map()
    {
        out.push(format!(
            "{rel}: with: must be a map of input name to a value"
        ));
    }
    for (rk, value) in v.and_then(Value::entries).unwrap_or_default() {
        let k = key_text(rk);
        let at = format!("with.{}", escaped(&k));
        let decl = match target {
            Some((uses, decls)) => {
                let decl = decls.get(&k);
                if decl.is_none() {
                    out.push(format!(
                        "{rel}: with: {uses} declares no input {}",
                        escaped(&k)
                    ));
                }
                decl
            }
            None => None,
        };
        let text = match value {
            Value::Null | Value::Seq(_) | Value::Map(_) => None,
            Value::Str(s) if s.trim().is_empty() => None,
            other => Some(scalar_text(other)),
        };
        let Some(text) = text else {
            out.push(format!("{rel}: {at}: {}", rule::WITH_VALUE));
            continue;
        };
        if REF.is_match(&text) {
            out.push(format!("{rel}: {at}: a reference is not allowed here"));
            continue;
        }
        if let Some(failed) = decl.and_then(|d| d.failed(&text)) {
            out.push(match failed {
                Failed::ChangeId(reason) => format!("{rel}: {at}: {reason}"),
                Failed::Pattern(re) => format!("{rel}: {at}: must match {}", escaped(re.as_str())),
            });
            continue;
        }
        presets.insert(k, text);
    }
    presets
}

/// A workflow whose root holds `uses`, checked and resolved as the workflow of a repository it names: its own lines
/// when it has any; else the lines of its target, then the `--input` lines against the target's inputs with the
/// presets of `with` as their defaults, named with its own file; a target that could not be read or parsed gives
/// only its lines. Its `name`, `file`, `description` and `default` are its own.
fn resolve_pointer(
    ctx: Ctx<'_>,
    name: &WorkflowName,
    file: &Path,
    root: &Value,
    inputs: &IndexMap<String, String>,
) -> Result<ResolvedWorkflow, WorkflowError> {
    let rel = ctx.rel.clone();
    let entries = root.entries().unwrap_or_default();
    let mut by_key = ByKey::new();
    head_lines(&rel, root, &mut by_key);

    // The target's context and its check, or the lines it gives when it could not be read.
    let mut target: Result<(Ctx<'_>, Checked), Vec<String>> = Err(Vec::new());
    let written = root.get("uses").and_then(Value::as_str).unwrap_or_default();
    match remote_workflow_ref(written) {
        None => by_key
            .entry("uses".to_string())
            .or_default()
            .push(format!("{rel}: uses: {}", rule::WORKFLOW_REF)),
        Some(r) => match read_remote(ctx.home, written, &r, &format!("{rel}: uses"), ctx.lock) {
            RemoteRead::Unlocated(lines) => {
                by_key.entry("uses".to_string()).or_default().extend(lines);
            }
            // A target of another version gives its line, never the error of a v1 file of this home.
            RemoteRead::Unreadable(e) => target = Err(e.lines()),
            RemoteRead::Checked(remote) => {
                let Remote { ctx, checked, .. } = *remote;
                target = Ok((ctx, checked));
            }
        },
    }
    for k in POINTER_REFUSED_KEYS {
        if root.has(k) {
            by_key
                .entry(k.to_string())
                .or_default()
                .push(format!("{rel}: {k}: refused together with uses"));
        }
    }
    let mut lines = Vec::new();
    let presets = preset_lines(
        &rel,
        root.get("with"),
        target
            .as_ref()
            .ok()
            .map(|(tctx, _)| (written, &tctx.inputs)),
        &mut lines,
    );
    by_key.entry("with".to_string()).or_default().extend(lines);
    unknown_lines(&rel, entries, &mut by_key);
    let mut errors = in_key_order(entries, &by_key);
    if !root.has("description") {
        errors.push(format!("{rel}: description: {}", rule::NON_EMPTY));
    }
    if !errors.is_empty() {
        return Err(WorkflowError::Lines(errors));
    }
    let (mut tctx, checked) = target.map_err(WorkflowError::Lines)?;
    for (k, text) in presets {
        if let Some(decl) = tctx.inputs.get_mut(&k) {
            decl.input.default = Some(text);
            decl.input.required = false;
        }
    }
    resolved(
        &rel,
        tctx,
        checked,
        Head {
            name: name.to_string(),
            file,
            uses: Some(written.to_string()),
            root,
        },
        inputs,
    )
}

/// The root fields of a resolved document that are not its target's: its name, its file, the ref it points to and
/// the root map its `description` and `default` come from.
struct Head<'r> {
    name: String,
    file: &'r Path,
    uses: Option<String>,
    root: &'r Value,
}

/// A checked workflow's lines, or its document: the check's lines, then the `--input` lines of the workflow `rel`
/// names against the inputs of `ctx`; the document when there is none, with the folders the lock of `ctx` read.
fn resolved(
    rel: &str,
    ctx: Ctx<'_>,
    checked: Checked,
    head: Head<'_>,
    inputs: &IndexMap<String, String>,
) -> Result<ResolvedWorkflow, WorkflowError> {
    let mut errors = checked.lines;
    errors.extend(input_lines(rel, &ctx.inputs, inputs));
    if !errors.is_empty() {
        return Err(WorkflowError::Lines(errors));
    }
    Ok(document(
        head,
        ctx.lock.folders.into_iter().collect(),
        &ctx.inputs,
        checked.runs_on,
        checked.steps,
        inputs,
    ))
}

/// The resolved document of a checked workflow: `folders` the lock entries that hold a folder its resolution read,
/// `decls` its inputs, `runs_on` and `steps` as checked (with no error line), `inputs` the `--input` values.
fn document(
    head: Head<'_>,
    folders: Vec<(String, PathBuf)>,
    decls: &IndexMap<String, Decl>,
    runs_on: Option<RunsOn>,
    steps: Vec<Option<Step>>,
    inputs: &IndexMap<String, String>,
) -> ResolvedWorkflow {
    let resolved = decls.iter().all(|(_, d)| !d.input.required) || !inputs.is_empty();
    let mut values: IndexMap<String, String> = IndexMap::new();
    let mut doc_inputs: IndexMap<String, ResolvedInput> = IndexMap::new();
    for (n, d) in decls {
        // An empty `--input` value is an input not given: the default stands.
        let value = inputs
            .get(n)
            .filter(|v| !v.is_empty())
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
    ResolvedWorkflow {
        name: head.name,
        version: VERSION,
        description: head
            .root
            .get("description")
            .map(scalar_text)
            .unwrap_or_default(),
        file: shown(head.file),
        uses: head.uses,
        default: matches!(head.root.get("default"), Some(Value::Bool(true))),
        inputs: doc_inputs,
        runs_on: runs_on.unwrap_or(RunsOn::Agents),
        resolved,
        steps: doc_steps,
        folders,
    }
}

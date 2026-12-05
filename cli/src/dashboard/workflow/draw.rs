//! A workflow file drawn as cards: read from its text as written (so a file that does not resolve is still drawn),
//! with the prompts list for each card's description and model.

use regex::Regex;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::dashboard::find_prompt::{PromptHead, RemoteHeads, find_prompt};
use crate::ids::ProjectKey;
use crate::language::schema::{
    RunsOn, VERSION, is_default_workflow, matrix_of, prompt_ref, remote_prompt_ref, step_runs_on,
};
use crate::yaml::text::{Doc, Node, Value, key_text};

/// A line naming another file: `workflows/<name>.yaml: ` or `prompts/<name>.md: `.
pub static FILE_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:workflows/[^/:\s]+\.yaml|prompts/[^/:\s]+\.md): ").expect("FILE_PREFIX")
});

/// The step a line is about (0-based), and whether it is about its on-fail: `steps[N]` then `.on-fail` not followed
/// by a word character or `-`.
fn step_line(line: &str) -> Option<(usize, bool)> {
    let rest = line.strip_prefix("steps[")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let after = rest[digits.len()..].strip_prefix(']')?;
    let n = digits.parse::<usize>().ok()?;
    let on_fail = after.strip_prefix(".on-fail").is_some_and(|tail| {
        !tail
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-')
    });
    Some((n, on_fail))
}

/// Whether a line is the workflow's own: it starts neither with `steps[` nor with another file's prefix.
fn is_workflow_line(line: &str) -> bool {
    !line.starts_with("steps[") && !FILE_PREFIX.is_match(line)
}

/// The badge of a step or on-fail card: `session`, `agents · <model>` or `agents`, from the runs-on given.
fn badge_of(runs_on: Option<&str>, model: Option<&str>) -> Option<String> {
    match runs_on {
        Some("session") => Some("session".to_string()),
        Some("agents") => Some(match model {
            Some(m) if !m.is_empty() => format!("agents · {m}"),
            _ => "agents".to_string(),
        }),
        _ => None,
    }
}

/// A map's `runs-on` as `step_runs_on` reads it: `None` without the key, the value of a scalar node, the resolved
/// value of an alias (null when it cannot be resolved), null for any other node.
fn runs_on_input(doc: &Doc<'_>, map: &Node) -> Option<Value> {
    let node = map.get("runs-on")?;
    if let Some(v) = node.scalar() {
        return Some(v.clone());
    }
    if !node.is_alias() {
        return Some(Value::Null);
    }
    Some(doc.resolve(node).unwrap_or(Value::Null))
}

/// A matrix node's entries with aliases resolved: none for a node that is not a map, or when a key or a value cannot
/// be resolved.
fn matrix_entries(doc: &Doc<'_>, node: &Node) -> Vec<(Value, Value)> {
    if !node.is_map() {
        return Vec::new();
    }
    node.pairs()
        .iter()
        .map(|(k, v)| {
            let key = match k.scalar() {
                Some(s) => s.clone(),
                None => doc.resolve(k)?,
            };
            Some((key, doc.resolve(v)?))
        })
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// A value as a panel shows it: a prompt reference, or its YAML source text.
fn shown_prompt(name: &str) -> Json {
    json!({ "prompt": name })
}

fn shown_source(source: &str) -> Json {
    json!({ "source": source })
}

/// A `with` value as the panel shows it: one row per key with its source text, or the whole source text.
fn with_of(doc: &Doc<'_>, node: Option<&Node>) -> Json {
    let Some(node) = node else {
        return Json::Null;
    };
    if !node.is_map() {
        return shown_source(&doc.source(Some(node)));
    }
    Json::Array(
        node.pairs()
            .iter()
            .map(|(k, v)| {
                let key = match k.scalar() {
                    Some(s) => key_text(s),
                    None => doc.source(Some(k)),
                };
                json!({ "key": key, "value": doc.source(Some(v)) })
            })
            .collect(),
    )
}

/// The name, code flag, prompt and shown value of a `uses`-like node: the prompt's name, or the YAML source text; and
/// the value as written when it names a remote prompt.
struct Named {
    name: String,
    code: bool,
    prompt: Option<String>,
    remote: Option<String>,
    shown: Json,
}

fn named(doc: &Doc<'_>, node: Option<&Node>, missing: &str) -> Named {
    let Some(node) = node else {
        return Named {
            name: missing.to_string(),
            code: false,
            prompt: None,
            remote: None,
            shown: Json::Null,
        };
    };
    if let Some(r) = prompt_ref(node.scalar()) {
        return Named {
            shown: shown_prompt(r.as_str()),
            name: r.to_string(),
            code: false,
            prompt: Some(r.to_string()),
            remote: None,
        };
    }
    let source = doc.source(Some(node));
    Named {
        shown: shown_source(&source),
        name: source,
        code: true,
        prompt: None,
        remote: remote_prompt_ref(node.scalar())
            .and(node.str())
            .map(str::to_string),
    }
}

/// What a card shows of the prompt it names: its description and model.
#[derive(Clone, Copy, Default)]
struct Head<'a> {
    description: Option<&'a str>,
    model: Option<&'a str>,
}

/// The step and on-fail lines of each step, and the workflow's own lines.
struct Split {
    workflow: Vec<String>,
    step: HashMap<usize, Vec<String>>,
    on_fail: HashMap<usize, Vec<String>>,
}

fn split_lines(lines: &[String]) -> Split {
    let mut s = Split {
        workflow: Vec::new(),
        step: HashMap::new(),
        on_fail: HashMap::new(),
    };
    for line in lines {
        if let Some((n, on_fail)) = step_line(line) {
            let target = if on_fail { &mut s.on_fail } else { &mut s.step };
            target.entry(n).or_default().push(line.clone());
        } else if is_workflow_line(line) {
            s.workflow.push(line.clone());
        }
    }
    s
}

/// Whether a workflow's parsed text sets the default, as the Workflows table reads it: its YAML parses, its root is a map,
/// its `version` is `theway.workflow/v1beta1` and its `default` is `true`, whatever its `steps`.
pub fn is_default_text(doc: &Doc<'_>) -> bool {
    if doc.error().is_some() {
        return false;
    }
    match &doc.root {
        Some(root) if root.is_map() => is_default_workflow(
            root.get("version").and_then(Node::scalar),
            root.get("default").and_then(Node::scalar),
        ),
        _ => false,
    }
}

/// The drawing of a workflow's parsed text as JSON, or the reason it cannot be drawn: its YAML does not parse, its root is
/// not a map, its `version` is not `theway.workflow/v1beta1`, or its `steps` is present and neither null nor a list.
/// `lines` are the file's check lines (each without its own file's prefix); `prompts` the prompts list, `remote` the
/// remote prompts the lock resolves, `project` the workflow's project (`None` for a global one).
pub fn draw_workflow(
    doc: &Doc<'_>,
    lines: &[String],
    prompts: &[PromptHead],
    remote: &RemoteHeads,
    project: Option<&ProjectKey>,
) -> Result<Json, String> {
    let first = lines.first().cloned();
    if let Some(e) = doc.error() {
        return Err(first.unwrap_or_else(|| e.reason.clone()));
    }
    let version_error = || {
        first
            .clone()
            .unwrap_or_else(|| format!("version: must be {VERSION}"))
    };
    let Some(root) = doc.root.as_ref().filter(|r| r.is_map()) else {
        return Err(version_error());
    };
    if root.get("version").and_then(Node::str) != Some(VERSION) {
        return Err(version_error());
    }
    let steps_node = root.get("steps");
    if let Some(s) = steps_node
        && !s.is_null()
        && !s.is_seq()
    {
        return Err(first.unwrap_or_else(|| "steps: must be a non-empty list".to_string()));
    }

    let split = split_lines(lines);
    let workflow_runs_on = step_runs_on(runs_on_input(doc, root).as_ref(), None);
    let project = project.map(ProjectKey::as_str);
    // A card's prompt: a local one of the prompts list, else a remote one the lock resolves.
    let head = |n: &Named| -> Head<'_> {
        if let Some(p) = n
            .prompt
            .as_deref()
            .and_then(|x| find_prompt(prompts, project, x))
        {
            return Head {
                description: p.description.as_deref(),
                model: p.model.as_deref(),
            };
        }
        n.remote
            .as_ref()
            .and_then(|u| remote.get(u))
            .map_or_else(Head::default, |r| Head {
                description: r.description.as_deref(),
                model: r.model.as_deref(),
            })
    };
    let src = |n: Option<&Node>| doc.source(n);

    let input_fields: Vec<Json> = match root.get("inputs") {
        Some(inputs) if inputs.is_map() => inputs
            .pairs()
            .iter()
            .map(|(k, d)| {
                let name = match k.scalar() {
                    Some(s) => key_text(s),
                    None => src(Some(k)),
                };
                let field = |key: &str| if d.is_map() { d.get(key) } else { None };
                json!({
                    "name": name,
                    "type": field("type").and_then(Node::str).unwrap_or("text"),
                    "required": matches!(field("required").and_then(Node::scalar), Some(Value::Bool(true))),
                    "default": field("default").and_then(Node::str),
                    "description": field("description").and_then(Node::str).unwrap_or(""),
                })
            })
            .collect(),
        _ => Vec::new(),
    };

    let lines_of =
        |m: &HashMap<usize, Vec<String>>, i: usize| m.get(&i).cloned().unwrap_or_default();
    let items: &[Node] = steps_node.map_or(&[], |s| s.items());
    let steps: Vec<Json> = items
        .iter()
        .enumerate()
        .map(|(index, raw)| {
            let errors = lines_of(&split.step, index);
            if !raw.is_map() {
                let mut all = errors;
                all.extend(lines_of(&split.on_fail, index));
                return json!({
                    "index": index,
                    "valid": false,
                    "name": format!("Step {}", index + 1),
                    "code": false,
                    "description": null,
                    "badge": null,
                    "target": null,
                    "matrix": null,
                    "errors": all,
                    "onFail": null,
                    "tries": null,
                    "fields": {
                        "uses": null, "runsOn": null, "model": null, "with": null, "matrix": null,
                        "onFail": null, "tries": null,
                    },
                });
            }
            let uses = named(doc, raw.get("uses"), "No prompt");
            let p = head(&uses);
            let step_runs_on_raw = raw.get("runs-on").and_then(Node::str);
            let runs_on = step_runs_on(runs_on_input(doc, raw).as_ref(), workflow_runs_on)
                .map(RunsOn::as_str);
            let step_model = raw.get("model").and_then(Node::str);

            let mut matrix = Json::Null;
            let mut matrix_field = Json::Null;
            if let Some(m) = raw.get("matrix") {
                match matrix_of(&matrix_entries(doc, m)) {
                    Some(valid) => {
                        matrix = Json::String(format!("matrix · {}", valid.values.len()));
                        matrix_field = json!({ "key": valid.key, "values": valid.values });
                    }
                    None => {
                        matrix = Json::String("matrix".to_string());
                        matrix_field = shown_source(&src(Some(m)));
                    }
                }
            }

            let mut on_fail = Json::Null;
            let mut on_fail_shown = Json::Null;
            if let Some(of) = raw.get("on-fail") {
                let mut of_with = Json::Null;
                let mut of_model: Option<&str> = None;
                let card = if prompt_ref(of.scalar()).is_some()
                    || remote_prompt_ref(of.scalar()).is_some()
                {
                    let card = named(doc, Some(of), "No prompt");
                    on_fail_shown = card.shown.clone();
                    card
                } else if of.is_map() && of.has("uses") {
                    let card = named(doc, of.get("uses"), "No prompt");
                    of_with = with_of(doc, of.get("with"));
                    of_model = of.get("model").and_then(Node::str);
                    on_fail_shown = card.shown.clone();
                    card
                } else {
                    let source = src(Some(of));
                    on_fail_shown = shown_source(&source);
                    if of.is_map() {
                        of_with = with_of(doc, of.get("with"));
                        of_model = of.get("model").and_then(Node::str);
                    }
                    Named {
                        shown: shown_source(&source),
                        name: source,
                        code: true,
                        prompt: None,
                        remote: None,
                    }
                };
                let op = head(&card);
                let model = of_model.or(op.model);
                on_fail = json!({
                    "name": card.name,
                    "code": card.code,
                    "description": op.description,
                    "badge": badge_of(runs_on, model),
                    "errors": lines_of(&split.on_fail, index),
                    "uses": card.shown,
                    "with": of_with,
                    "model": of_model,
                });
            }
            let tries = raw.get("tries").map(|t| src(Some(t)));
            let model = step_model.or(p.model);
            let mut errs = errors;
            if on_fail.is_null() {
                errs.extend(lines_of(&split.on_fail, index));
            }
            let field_text = |key: &str, raw_str: Option<&str>| -> Json {
                match raw.get(key) {
                    None => Json::Null,
                    Some(n) => Json::String(raw_str.map_or_else(|| src(Some(n)), str::to_string)),
                }
            };
            json!({
                "index": index,
                "valid": true,
                "name": uses.name,
                "code": uses.code,
                "description": p.description,
                "badge": badge_of(runs_on, model),
                "target": runs_on,
                "matrix": matrix,
                "errors": errs,
                "onFail": on_fail,
                "tries": tries,
                "fields": {
                    "uses": uses.shown,
                    "runsOn": field_text("runs-on", step_runs_on_raw),
                    "model": field_text("model", step_model),
                    "with": with_of(doc, raw.get("with")),
                    "matrix": matrix_field,
                    "onFail": on_fail_shown,
                    "tries": tries,
                },
            })
        })
        .collect();

    let text_of = |key: &str| -> Json {
        match root.get(key) {
            None => Json::Null,
            Some(n) => Json::String(n.str().map_or_else(|| src(Some(n)), str::to_string)),
        }
    };
    let names: Vec<Json> = input_fields.iter().map(|f| f["name"].clone()).collect();
    Ok(json!({
        "inputs": names,
        "errors": split.workflow,
        "steps": steps,
        "description": text_of("description"),
        "runsOn": text_of("runs-on"),
        "default": matches!(root.get("default").and_then(Node::scalar), Some(Value::Bool(true))),
        "inputFields": input_fields,
    }))
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

//! What the workflow page's panels read from a workflow's text: the step form and the workflow form.

use serde_json::{Value as Json, json};

use crate::dashboard::find_prompt::{PromptHead, find_prompt};
use crate::ids::ProjectKey;
use crate::language::schema::{prompt_ref, remote_prompt_ref};
use crate::yaml::text::{Doc, Node, Value, key_text, scalar_text};

/// The text of a map key: a scalar's text, an alias's value's, else the key's source (a key that is not a scalar
/// makes the YAML invalid).
fn key_string(key: &Node, doc: &Doc<'_>) -> String {
    match key.scalar() {
        Some(v) => key_text(v),
        None if key.is_alias() => doc.resolve(key).map(|v| key_text(&v)).unwrap_or_default(),
        None => doc.source(Some(key)),
    }
}

/// A select's value: `None` when absent, else the value as written (a scalar's text, or the node's source).
fn select_value(doc: &Doc<'_>, node: Option<&Node>, present: bool) -> Option<String> {
    if !present {
        return None;
    }
    match node.and_then(Node::scalar) {
        Some(Value::Null) | None => Some(doc.source(node)),
        Some(v) => Some(scalar_text(v)),
    }
}

/// A text field's value: a scalar's text (`""` for none or null), `null` for a map, a list or an alias.
fn text_value(node: Option<&Node>) -> Json {
    match node {
        None => Json::String(String::new()),
        Some(n) => match n.scalar() {
            Some(Value::Null) => Json::String(String::new()),
            Some(v) => Json::String(scalar_text(v)),
            None => Json::Null,
        },
    }
}

fn with_form(doc: &Doc<'_>, map: &Node) -> Json {
    let w = map.get("with");
    if let Some(w) = w
        && !w.is_map()
        && !w.is_null()
    {
        return json!({ "editable": false });
    }
    let values: Vec<Json> = match w {
        Some(w) if w.is_map() => w
            .pairs()
            .iter()
            .map(|(k, v)| json!({ "key": key_string(k, doc), "value": text_value(Some(v)) }))
            .collect(),
        _ => Vec::new(),
    };
    json!({ "editable": true, "values": values })
}

fn matrix_form(step: &Node) -> Json {
    let Some(m) = step.get("matrix") else {
        return json!({ "state": "off" });
    };
    let other = json!({ "state": "other" });
    let [(k, v)] = m.pairs() else {
        return other;
    };
    let Some(key) = k.scalar() else {
        return other;
    };
    let key = scalar_text(key);
    if v.is_null() {
        return json!({ "state": "edit", "key": key, "values": [] });
    }
    if v.is_seq() {
        let values: Option<Vec<&str>> = v.items().iter().map(Node::str).collect();
        if let Some(values) = values {
            return json!({ "state": "edit", "key": key, "values": values });
        }
    }
    other
}

/// The prompt a value names, found in the workflow's context, as `{name, project}`.
fn found(prompts: &[PromptHead], project: Option<&ProjectKey>, v: Option<&Value>) -> Json {
    prompt_ref(v)
        .and_then(|name| find_prompt(prompts, project.map(ProjectKey::as_str), name.as_str()))
        .map_or(
            Json::Null,
            |p| json!({ "name": p.name, "project": p.project }),
        )
}

/// Step `index` of a workflow's parsed text as the step panel shows it; `None` when the text has no such step.
pub fn step_form(
    doc: &Doc<'_>,
    index: usize,
    prompts: &[PromptHead],
    project: Option<&ProjectKey>,
) -> Option<Json> {
    let root = doc.root.as_ref().filter(|r| r.is_map())?;
    let seq = root.get("steps").filter(|s| s.is_seq())?;
    let step = seq.items().get(index)?;
    if !step.is_map() {
        return Some(json!({ "valid": false }));
    }
    let uses_node = step.get("uses");
    let uses = uses_node.map(|u| match u.scalar() {
        Some(Value::Null) | None => doc.source(Some(u)),
        Some(v) => scalar_text(v),
    });

    let on_fail = step.get("on-fail").map(|of| {
        if of.is_map() {
            let u = of.get("uses");
            let raw = u.and_then(Node::scalar);
            let value = if !of.has("uses") {
                String::new()
            } else {
                prompt_ref(raw)
                    .map(|n| n.to_string())
                    .or_else(|| select_value(doc, u, true))
                    .unwrap_or_default()
            };
            json!({
                "value": value,
                "prompt": found(prompts, project, raw),
                "remote": remote_prompt_ref(raw).is_some(),
                "with": with_form(doc, of),
                "model": select_value(doc, of.get("model"), of.has("model")),
            })
        } else {
            let raw = of.scalar();
            let value = prompt_ref(raw)
                .map(|n| n.to_string())
                .or_else(|| select_value(doc, Some(of), true))
                .unwrap_or_default();
            json!({
                "value": value,
                "prompt": found(prompts, project, raw),
                "remote": remote_prompt_ref(raw).is_some(),
                "with": { "editable": true, "values": [] },
                "model": null,
            })
        }
    });
    let tries = match step.get("tries") {
        None => Json::Null,
        Some(t) => match t.scalar() {
            Some(Value::Int(n)) => json!(n),
            // A whole number written as a float (`2.0`) shows as that integer.
            Some(Value::Float(n)) if n.fract() == 0.0 && n.abs() < i64::MAX as f64 => {
                json!(*n as i64)
            }
            Some(Value::Float(n)) if n.is_finite() => json!(n),
            _ => Json::String("bad".to_string()),
        },
    };
    Some(json!({
        "valid": true,
        "uses": uses,
        "prompt": found(prompts, project, uses_node.and_then(Node::scalar)),
        "remote": remote_prompt_ref(uses_node.and_then(Node::scalar)).is_some(),
        "runsOn": select_value(doc, step.get("runs-on"), step.has("runs-on")),
        "model": select_value(doc, step.get("model"), step.has("model")),
        "with": with_form(doc, step),
        "matrix": matrix_form(step),
        "onFail": on_fail,
        "tries": tries,
    }))
}

/// A workflow's parsed text as the workflow panel shows it; `None` when its root is not a map.
pub fn workflow_form(doc: &Doc<'_>) -> Option<Json> {
    let root = doc.root.as_ref().filter(|r| r.is_map())?;
    let inputs = root.get("inputs");
    let inputs_editable = inputs.is_none_or(|i| i.is_map() || i.is_null());
    let list: Vec<Json> = match inputs {
        Some(i) if i.is_map() => i
            .pairs()
            .iter()
            .map(|(k, d)| {
                let name = key_string(k, doc);
                if !d.is_map() {
                    let editable = d.is_null();
                    return json!({
                        "name": name,
                        "editable": editable,
                        "type": "text",
                        "description": if editable { json!("") } else { Json::Null },
                        "required": if editable { json!(false) } else { Json::Null },
                        "default": if editable { json!("") } else { Json::Null },
                    });
                }
                let required = if !d.has("required") {
                    json!(false)
                } else {
                    match d.get("required").and_then(Node::scalar) {
                        Some(Value::Bool(b)) => json!(b),
                        _ => Json::Null,
                    }
                };
                let kind = if d.has("type") {
                    select_value(doc, d.get("type"), true).map_or(Json::Null, Json::String)
                } else {
                    json!("text")
                };
                json!({
                    "name": name,
                    "editable": true,
                    "type": kind,
                    "description": text_value(d.get("description")),
                    "required": required,
                    "default": text_value(d.get("default")),
                })
            })
            .collect(),
        _ => Vec::new(),
    };
    let default = if !root.has("default") {
        json!(false)
    } else {
        match root.get("default").and_then(Node::scalar) {
            Some(Value::Bool(b)) => json!(b),
            _ => Json::Null,
        }
    };
    Some(json!({
        "description": text_value(root.get("description")),
        "runsOn": select_value(doc, root.get("runs-on"), root.has("runs-on")),
        "default": default,
        "inputsEditable": inputs_editable,
        "inputs": list,
    }))
}

//! The edits of the workflow's `inputs`: add, rename and remove an input, and set its fields.

use yaml_edit::{Mapping, ScalarStyle, ScalarValue, YamlNode};

use crate::dashboard::requests::{FieldValue, InputKey};
use crate::language::schema::REF;
use crate::yaml::text::Value;

use super::node::{is_null, key_string, mapping, sequence, set_raw, set_str, styled, value_of};
use super::{NoEdit, edit_text};

/// The name "Add input" gives: `input`, then `input2`, `input3`… the first no input has.
pub(super) fn next_input_name(taken: &[String]) -> String {
    if !taken.iter().any(|t| t == "input") {
        return "input".to_string();
    }
    let mut n = 2;
    while taken.iter().any(|t| *t == format!("input{n}")) {
        n += 1;
    }
    format!("input{n}")
}

/// Adds an input named by `next_input_name`, with an empty description; a missing or null `inputs` becomes a block
/// map, any other value is refused.
pub(super) fn add_input(text: &str) -> String {
    edit_text(text, |_, root| {
        let current = root.get("inputs");
        let decl = Mapping::new();
        decl.set("description", ScalarValue::double_quoted(""));
        match mapping(current.clone()) {
            Some(inputs) => {
                let taken: Vec<String> = inputs.keys().map(|k| key_string(&k)).collect();
                inputs.set(next_input_name(&taken).as_str(), decl);
            }
            None if root.contains_key("inputs") && !is_null(current.as_ref()) => {
                return Err(NoEdit);
            }
            None => {
                let inputs = Mapping::new();
                inputs.set("input", decl);
                root.set("inputs", inputs);
            }
        }
        Ok(None)
    })
}

/// Each string value of a `with` map with `${{ inputs.<from> }}` written `${{ inputs.<to> }}`, spaces and quoting
/// kept; a block scalar keeps its block style.
fn rename_refs(with: Option<YamlNode>, from: &str, to: &str) {
    let Some(w) = mapping(with) else { return };
    let flow = w.is_flow_style();
    let pairs: Vec<(YamlNode, YamlNode)> = w.iter().collect();
    for (key, value) in pairs {
        let YamlNode::Scalar(s) = value else { continue };
        let raw = s.value();
        let Value::Str(current) = value_of(&raw) else {
            continue;
        };
        let next = REF
            .replace_all(&current, |c: &regex::Captures<'_>| {
                if &c[1] == "inputs" && &c[2] == from {
                    c[0].replacen(&format!("inputs.{from}"), &format!("inputs.{to}"), 1)
                } else {
                    c[0].to_string()
                }
            })
            .into_owned();
        if next == current {
            continue;
        }
        if s.is_block() {
            let style = if raw.starts_with('|') {
                ScalarStyle::Literal
            } else {
                ScalarStyle::Folded
            };
            w.set(
                key_string(&key).as_str(),
                ScalarValue::with_style(&next, style),
            );
            continue;
        }
        s.set_value(&styled(&raw, &next, flow));
    }
}

/// Renames input `from` to `to` in place, a non-empty name no other input has, and every `${{ inputs.<from> }}` of
/// the steps' and their on-fails' `with` values with it.
pub(super) fn rename_input(text: &str, from: &str, to: &str) -> String {
    edit_text(text, |_, root| {
        let inputs = mapping(root.get("inputs")).ok_or(NoEdit)?;
        if to.is_empty() || (to != from && inputs.contains_key(to)) {
            return Err(NoEdit);
        }
        let key = inputs
            .keys()
            .find(|k| key_string(k) == from)
            .ok_or(NoEdit)?;
        if !key.is_scalar() {
            return Err(NoEdit);
        }
        if to == from {
            return Ok(None);
        }
        if !inputs.rename_key(from, to) {
            return Err(NoEdit);
        }
        let Some(steps) = sequence(root.get("steps")) else {
            return Ok(None);
        };
        for item in steps.values() {
            let Some(step) = item.as_mapping() else {
                continue;
            };
            rename_refs(step.get("with"), from, to);
            if let Some(on_fail) = mapping(step.get("on-fail")) {
                rename_refs(on_fail.get("with"), from, to);
            }
        }
        Ok(None)
    })
}

/// Removes input `name`; removing the last one removes `inputs`.
pub(super) fn remove_input(text: &str, name: &str) -> String {
    edit_text(text, |_, root| {
        let inputs = mapping(root.get("inputs")).ok_or(NoEdit)?;
        if !inputs.contains_key(name) {
            return Err(NoEdit);
        }
        inputs.remove(name);
        if inputs.is_empty() {
            root.remove("inputs");
        }
        Ok(None)
    })
}

/// Sets a field of input `name`: `type: text`, `required: false` and an empty `default` remove their key,
/// `description` is always written, and turning `required` on removes `default`. A null declaration becomes a block
/// map.
pub(super) fn set_input_field(text: &str, name: &str, key: InputKey, value: &FieldValue) -> String {
    edit_text(text, |_, root| {
        let inputs = mapping(root.get("inputs")).ok_or(NoEdit)?;
        if !inputs.contains_key(name) {
            return Err(NoEdit);
        }
        let current = inputs.get(name);
        let decl = match mapping(current.clone()) {
            Some(d) => d,
            None if !is_null(current.as_ref()) => return Err(NoEdit),
            None => {
                // A null declaration: the fields it gets, as a new block map.
                let fresh = Mapping::new();
                set_field(&fresh, key, value)?;
                if fresh.is_empty() {
                    inputs.set(name, Mapping::new_flow());
                } else {
                    inputs.set(name, fresh);
                }
                return Ok(None);
            }
        };
        set_field(&decl, key, value)?;
        Ok(None)
    })
}

/// Sets one field of a declaration map, as `set_input_field` says.
fn set_field(d: &Mapping, key: InputKey, value: &FieldValue) -> Result<(), NoEdit> {
    let field = match key {
        InputKey::Type => "type",
        InputKey::Description => "description",
        InputKey::Required => "required",
        InputKey::Default => "default",
    };
    if let Some(held) = d.get(field)
        && (held.as_mapping().is_some() || held.as_sequence().is_some())
    {
        return Err(NoEdit);
    }
    let write = |k: &str| match value {
        FieldValue::Text(s) => set_str(d, k, s),
        FieldValue::Bool(b) => set_raw(d, k, if *b { "true" } else { "false" }),
    };
    match key {
        InputKey::Required => {
            if *value == FieldValue::Bool(true) {
                set_raw(d, "required", "true");
                d.remove("default");
            } else {
                d.remove("required");
            }
        }
        InputKey::Type => {
            if *value == FieldValue::Text("text".to_string()) {
                d.remove("type");
            } else {
                write("type");
            }
        }
        InputKey::Default => {
            if *value == FieldValue::Text(String::new()) {
                d.remove("default");
            } else {
                write("default");
            }
        }
        InputKey::Description => write("description"),
    }
    Ok(())
}

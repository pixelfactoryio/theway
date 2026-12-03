//! The `with` maps of a step and of an on-fail: written from a prompt's required inputs, and edited input by input.

use yaml_edit::{Mapping, YamlNode};

use crate::dashboard::find_prompt::PromptHead;

use super::NoEdit;
use super::node::{is_null, key_string, mapping, scalar_of, set_str};

/// The names of the workflow's inputs, as written.
fn input_names(root: &Mapping) -> Vec<String> {
    mapping(root.get("inputs"))
        .map(|m| m.keys().map(|k| key_string(&k)).collect())
        .unwrap_or_default()
}

/// The value a required input of a prompt is written with: `${{ inputs.<name> }}` when the workflow declares it,
/// else `""`.
fn required_value(root: &Mapping, name: &str) -> String {
    if input_names(root).iter().any(|n| n == name) {
        format!("${{{{ inputs.{name} }}}}")
    } else {
        String::new()
    }
}

/// The `with` a new step or on-fail writes: its prompt's required inputs, in declaration order; `None` for none.
pub(super) fn required_with(root: &Mapping, prompt: &PromptHead) -> Option<Mapping> {
    let required: Vec<&str> = prompt
        .inputs
        .iter()
        .filter(|i| i.required)
        .map(|i| i.name.as_str())
        .collect();
    if required.is_empty() {
        return None;
    }
    let w = Mapping::new();
    for name in required {
        w.set(name, scalar_of(&required_value(root, name), false));
    }
    Some(w)
}

/// The Change rule on the `with` of `map` (a step or an on-fail map): the keys the prompt declares are kept, its
/// required inputs that are missing are added, the other keys are removed, and a `with` left empty is removed. A
/// `with` that is neither a map nor null is left untouched.
pub(super) fn change_with(root: &Mapping, map: &Mapping, prompt: &PromptHead) {
    let current = map.get("with");
    if map.contains_key("with")
        && current.as_ref().is_some_and(|w| w.as_mapping().is_none())
        && !is_null(current.as_ref())
    {
        return;
    }
    let declared: Vec<&str> = prompt.inputs.iter().map(|i| i.name.as_str()).collect();
    let w = mapping(current);
    if let Some(w) = &w {
        let gone: Vec<YamlNode> = w
            .keys()
            .filter(|k| !declared.contains(&key_string(k).as_str()))
            .collect();
        for k in gone {
            w.remove(k);
        }
    }
    let missing: Vec<&str> = prompt
        .inputs
        .iter()
        .filter(|i| i.required && !w.as_ref().is_some_and(|w| w.contains_key(i.name.as_str())))
        .map(|i| i.name.as_str())
        .collect();
    match &w {
        Some(w) => {
            for name in &missing {
                w.set(
                    *name,
                    scalar_of(&required_value(root, name), w.is_flow_style()),
                );
            }
            if w.is_empty() {
                map.remove("with");
            }
        }
        None if !missing.is_empty() => {
            let fresh = Mapping::new();
            for name in &missing {
                fresh.set(*name, scalar_of(&required_value(root, name), false));
            }
            map.set("with", fresh);
        }
        None => {}
    }
}

/// Sets input `name` of the `with` of `map` to `value`: an empty optional value removes its key, and a `with` left
/// empty is removed; a missing or null `with` becomes a block map. A `with` that holds another value, or a key holding
/// a map or a list, is refused.
pub(super) fn set_with(
    map: &Mapping,
    name: &str,
    value: &str,
    required: bool,
) -> Result<(), NoEdit> {
    let current = map.get("with");
    if map.contains_key("with")
        && current.as_ref().is_some_and(|w| w.as_mapping().is_none())
        && !is_null(current.as_ref())
    {
        return Err(NoEdit);
    }
    let w = mapping(current);
    if let Some(held) = w.as_ref().and_then(|w| w.get(name))
        && (held.as_mapping().is_some() || held.as_sequence().is_some())
    {
        return Err(NoEdit);
    }
    if value.is_empty() && !required {
        if let Some(w) = &w {
            w.remove(name);
            if w.is_empty() {
                map.remove("with");
            }
        }
        return Ok(());
    }
    match &w {
        Some(w) => set_str(w, name, value),
        None => {
            let fresh = Mapping::new();
            fresh.set(name, scalar_of(value, false));
            map.set("with", fresh);
        }
    }
    Ok(())
}

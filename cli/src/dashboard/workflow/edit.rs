//! Editing a workflow's text from its page: each edit loads the text with yaml-edit, changes the nodes it names and
//! prints it again, so every other byte (comments, blank lines, quoting) stays as written. A move or a remove in a
//! block `steps` list moves or removes the item's lines with the comments directly above it. Every edited text is read
//! again by saphyr: one it refuses gives the input text back.

use std::str::FromStr;
use yaml_edit::{Mapping, Scalar, ScalarStyle, ScalarValue, Sequence, YamlFile, YamlNode};

use crate::dashboard::find_prompt::PromptHead;
use crate::ids::ProjectKey;
use crate::language::schema::{REF, prompt_uses};
use crate::yaml::splice::{block_spans, comment_ranges, dash_before, line_start, moved, removed};
use crate::yaml::text::{Value, json_string, parse_yaml, quoted_unless_plain, reads_plain};

use crate::dashboard::requests::{FieldValue, InputKey, PromptKey, WorkflowEdit};

/// An edit that cannot apply: the text stays as it was.
#[derive(Debug)]
pub struct NoEdit;

/// Whether `text`'s first line break is `\r\n`.
fn crlf(text: &str) -> bool {
    matches!(text.find('\n'), Some(at) if at > 0 && text.as_bytes()[at - 1] == b'\r')
}

/// `text` changed by `change`: loaded with yaml-edit, changed, printed; or the text `change` returns itself. A text
/// that does not parse or whose root is not a map, a change that refuses or prints the text unchanged, or a result
/// saphyr does not read, gives `text` back unchanged. On a `\r\n` text every line break of the result is `\r\n`.
pub fn edit_text(
    text: &str,
    change: impl FnOnce(&YamlFile, &Mapping) -> Result<Option<String>, NoEdit>,
) -> String {
    if !matches!(parse_yaml(text), Ok(Value::Map(_))) {
        return text.to_string();
    }
    let Ok(file) = YamlFile::from_str(text) else {
        return text.to_string();
    };
    let Some(root) = file.document().and_then(|d| d.as_mapping()) else {
        return text.to_string();
    };
    let before = file.to_string();
    let out = match change(&file, &root) {
        Err(NoEdit) => return text.to_string(),
        Ok(Some(t)) => t,
        Ok(None) => file.to_string(),
    };
    if out == before || out == text {
        return text.to_string();
    }
    let out = if crlf(text) {
        out.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        out
    };
    if parse_yaml(&out).is_err() {
        return text.to_string();
    }
    out
}

/// The value a scalar's source text reads as.
fn value_of(raw: &str) -> Value {
    parse_yaml(raw).unwrap_or(Value::Null)
}

/// Whether a scalar holds nothing.
fn is_null_scalar(s: &Scalar) -> bool {
    value_of(&s.value()) == Value::Null
}

/// Whether a node is absent or holds nothing.
fn is_null(node: Option<&YamlNode>) -> bool {
    match node {
        None => true,
        Some(YamlNode::Scalar(s)) => is_null_scalar(s),
        Some(_) => false,
    }
}

fn mapping(node: Option<YamlNode>) -> Option<Mapping> {
    node.and_then(|n| n.as_mapping().cloned())
}

fn sequence(node: Option<YamlNode>) -> Option<Sequence> {
    node.and_then(|n| n.as_sequence().cloned())
}

/// A new string scalar: plain when it reads back as itself, else double-quoted.
fn scalar_of(value: &str, flow: bool) -> ScalarValue {
    if reads_plain(value, flow) {
        ScalarValue::plain(value)
    } else {
        ScalarValue::double_quoted(value)
    }
}

/// The source text of `value` in the style of the scalar `raw`: single- or double-quoted as it is, plain when it reads
/// back as itself (else double-quoted).
fn styled(raw: &str, value: &str, flow: bool) -> String {
    if raw.starts_with('\'') && !value.contains(['\n', '\r']) {
        format!("'{}'", value.replace('\'', "''"))
    } else if raw.starts_with('"') {
        json_string(value)
    } else {
        quoted_unless_plain(value, flow)
    }
}

/// Sets `key` of `map` to the string `value`: an existing scalar that holds a value keeps its style (a block scalar
/// its block style); any other value, or a new key at the map's end, is written plain or double-quoted.
fn set_str(map: &Mapping, key: &str, value: &str) {
    let flow = map.is_flow_style();
    if let Some(YamlNode::Scalar(s)) = map.get(key)
        && !is_null_scalar(&s)
    {
        if s.is_block() && !value.is_empty() {
            let style = if s.value().starts_with('|') {
                ScalarStyle::Literal
            } else {
                ScalarStyle::Folded
            };
            map.set(key, ScalarValue::with_style(value, style));
        } else if s.is_block() {
            map.set(key, ScalarValue::double_quoted(value));
        } else {
            s.set_value(&styled(&s.value(), value, flow));
        }
        return;
    }
    map.set(key, scalar_of(value, flow));
}

/// Sets `key` of `map` to a boolean or a number written as `raw`: an existing scalar that is written is replaced in
/// place, its trailing comment kept; a key with no value written is set whole, and a new key goes at the map's end.
fn set_raw(map: &Mapping, key: &str, raw: &str) {
    if let Some(YamlNode::Scalar(s)) = map.get(key)
        && !s.is_block()
        && !s.value().is_empty()
    {
        s.set_value(raw);
        return;
    }
    match raw {
        "true" => map.set(key, true),
        "false" => map.set(key, false),
        _ => match raw.parse::<i64>() {
            Ok(n) => map.set(key, n),
            Err(_) => map.set(key, ScalarValue::plain(raw)),
        },
    }
}

/// The names of the workflow's inputs, as written.
fn input_names(root: &Mapping) -> Vec<String> {
    mapping(root.get("inputs"))
        .map(|m| m.keys().map(|k| key_string(&k)).collect())
        .unwrap_or_default()
}

/// A map key as text.
fn key_string(key: &YamlNode) -> String {
    match key {
        YamlNode::Scalar(s) => match value_of(&s.value()) {
            Value::Str(v) => v,
            v => crate::yaml::text::key_text(&v),
        },
        other => other.to_string(),
    }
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
fn required_with(root: &Mapping, prompt: &PromptHead) -> Option<Mapping> {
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
fn change_with(root: &Mapping, map: &Mapping, prompt: &PromptHead) {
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
fn set_with(map: &Mapping, name: &str, value: &str, required: bool) -> Result<(), NoEdit> {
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

/// The steps list of the workflow, refused when it has none.
fn steps_of(root: &Mapping) -> Result<Sequence, NoEdit> {
    sequence(root.get("steps")).ok_or(NoEdit)
}

/// Step `index` as a map, refused for any other node or position.
fn step_of(root: &Mapping, index: i64) -> Result<Mapping, NoEdit> {
    let seq = steps_of(root)?;
    let i = usize::try_from(index).map_err(|_| NoEdit)?;
    mapping(seq.get(i)).ok_or(NoEdit)
}

/// The line break of a text.
fn line_break(text: &str) -> &'static str {
    if crlf(text) { "\r\n" } else { "\n" }
}

// -------------------------------------------------------------------------------------------------------------------
// Steps

/// A new step running `prompt`: `uses` then `with` holding the prompt's required inputs (no `with` when it has none).
fn new_step(root: &Mapping, prompt: &PromptHead, flow: bool) -> Mapping {
    let item = if flow {
        Mapping::new_flow()
    } else {
        Mapping::new()
    };
    item.set("uses", scalar_of(&prompt_uses(&prompt.name), flow));
    if let Some(w) = required_with(root, prompt) {
        item.set("with", w);
    }
    item
}

/// Adds a step running `prompt` at `at` (0 is before the first step). With `steps: []`, a null `steps` or no `steps`
/// key, the step goes in a new block list. In a block list, the comments above the step the new one goes before stay
/// above that step.
pub fn add_step(text: &str, at: i64, prompt: &PromptHead) -> String {
    edit_text(text, |file, root| {
        let current = root.get("steps");
        let seq = match &current {
            Some(YamlNode::Sequence(s)) => Some(s.clone()),
            _ if root.contains_key("steps") && !is_null(current.as_ref()) => return Err(NoEdit),
            _ => None,
        };
        let len = seq.as_ref().map_or(0, Sequence::len) as i64;
        if at < 0 || at > len {
            return Err(NoEdit);
        }
        let at = at as usize;
        let Some(seq) = seq.filter(|s| !s.is_empty()) else {
            let fresh = Sequence::new();
            fresh.push(new_step(root, prompt, false));
            root.set("steps", fresh);
            return Ok(None);
        };
        let flow = seq.is_flow_style();
        seq.insert(at, new_step(root, prompt, flow));
        if flow || at == 0 || at == seq.len() - 1 {
            return Ok(None);
        }
        // yaml-edit puts the new item below the comments that sat above the old one: move them back above it.
        let out = file.to_string();
        Ok(Some(comments_back(&out, at).unwrap_or(out)))
    })
}

/// `out` with the full-line comments directly above item `at` of its `steps` list moved to directly above item
/// `at + 1`.
fn comments_back(out: &str, at: usize) -> Option<String> {
    let file = YamlFile::from_str(out).ok()?;
    let root = file.document()?.as_mapping()?;
    let seq = root.get_sequence("steps")?;
    let comments = comment_ranges(&file);
    let spans = block_spans(out, &seq, &comments)?;
    let new_dash = dash_before(out, seq.get(at)?.byte_range().start as usize, &comments)?;
    let old_dash = dash_before(out, seq.get(at + 1)?.byte_range().start as usize, &comments)?;
    let (start, dash_line, old_line) = (
        spans[at].0,
        line_start(out, new_dash),
        line_start(out, old_dash),
    );
    if start >= dash_line {
        return None;
    }
    Some(format!(
        "{}{}{}{}",
        &out[..start],
        &out[dash_line..old_line],
        &out[start..dash_line],
        &out[old_line..]
    ))
}

/// Moves step `index` up (`-1`) or down (`1`). In a block list the step's lines move with the comments directly
/// above it; in a flow list a copy goes in at the target, then the step is removed.
pub fn move_step(text: &str, index: i64, delta: i64) -> String {
    edit_text(text, |file, root| {
        let seq = steps_of(root)?;
        let n = seq.len() as i64;
        let to = index + delta;
        if index < 0 || index >= n || to < 0 || to >= n || index == to {
            return Err(NoEdit);
        }
        let (from, to) = (index as usize, to as usize);
        if seq.is_flow_style() {
            let item = seq.get(from).ok_or(NoEdit)?;
            if from < to {
                seq.insert(to + 1, &item);
                seq.remove(from);
            } else {
                seq.insert(to, &item);
                seq.remove(from + 1);
            }
            return Ok(None);
        }
        let comments = comment_ranges(file);
        moved(text, &seq, &comments, from, to, line_break(text))
            .map(Some)
            .ok_or(NoEdit)
    })
}

/// Removes step `index` with the comments directly above it; removing the last step leaves `steps: []`.
pub fn remove_step(text: &str, index: i64) -> String {
    edit_text(text, |file, root| {
        let seq = steps_of(root)?;
        let i = usize::try_from(index).map_err(|_| NoEdit)?;
        if i >= seq.len() {
            return Err(NoEdit);
        }
        if seq.is_flow_style() {
            seq.remove(i);
            return Ok(None);
        }
        let comments = comment_ranges(file);
        let out = removed(text, &seq, &comments, i).ok_or(NoEdit)?;
        if seq.len() > 1 {
            return Ok(Some(out));
        }
        // The only item: `steps: []`, right after the key's colon.
        let key = root
            .find_entry_by_key("steps")
            .and_then(|e| e.key_node())
            .ok_or(NoEdit)?;
        let key_end = key.byte_range().end as usize;
        let colon = key_end + out[key_end..].find(':').ok_or(NoEdit)?;
        Ok(Some(format!("{} []{}", &out[..=colon], &out[colon + 1..])))
    })
}

/// Changes the prompt of step `index`: its `uses`, and the Change rule on its `with`.
pub fn change_step_prompt(text: &str, index: i64, prompt: &PromptHead) -> String {
    edit_text(text, |_, root| {
        let step = step_of(root, index)?;
        set_str(&step, "uses", &prompt_uses(&prompt.name));
        change_with(root, &step, prompt);
        Ok(None)
    })
}

/// Sets `runs-on` or `model` of step `index`; `None` removes the key.
pub fn set_step_key(text: &str, index: i64, key: &str, value: Option<&str>) -> String {
    edit_text(text, |_, root| {
        let step = step_of(root, index)?;
        match value {
            None => {
                step.remove(key);
            }
            Some(v) => set_str(&step, key, v),
        }
        Ok(None)
    })
}

/// Sets input `name` of the `with` of step `index`.
pub fn set_step_with(text: &str, index: i64, name: &str, value: &str, required: bool) -> String {
    edit_text(text, |_, root| {
        set_with(&step_of(root, index)?, name, value, required)?;
        Ok(None)
    })
}

/// The `matrix` of step `index` when the form can edit it: a map of one scalar key, with that key.
fn matrix_pair(root: &Mapping, index: i64) -> Result<(Mapping, String), NoEdit> {
    let matrix = mapping(step_of(root, index)?.get("matrix")).ok_or(NoEdit)?;
    if matrix.len() != 1 {
        return Err(NoEdit);
    }
    let key = matrix.keys().next().ok_or(NoEdit)?;
    if !key.is_scalar() {
        return Err(NoEdit);
    }
    let name = key_string(&key);
    Ok((matrix, name))
}

/// Turns the `matrix` of step `index` on (`item: null`) or off (removed).
pub fn set_matrix(text: &str, index: i64, on: bool) -> String {
    edit_text(text, |_, root| {
        let step = step_of(root, index)?;
        if !on {
            step.remove("matrix");
        } else if !step.contains_key("matrix") {
            let m = Mapping::new();
            m.set("item", ScalarValue::null());
            step.set("matrix", m);
        }
        Ok(None)
    })
}

/// Renames the matrix key of step `index` in place: a non-empty name only.
pub fn rename_matrix_key(text: &str, index: i64, name: &str) -> String {
    edit_text(text, |_, root| {
        if name.is_empty() {
            return Err(NoEdit);
        }
        let (matrix, key) = matrix_pair(root, index)?;
        if key != name && !matrix.rename_key(key.as_str(), name) {
            return Err(NoEdit);
        }
        Ok(None)
    })
}

/// Sets the matrix values of step `index`: the items of its list replaced (the node and its style kept), a new flow
/// list when the key held no list, null for none.
pub fn set_matrix_values(text: &str, index: i64, values: &[String]) -> String {
    edit_text(text, |_, root| {
        let (matrix, key) = matrix_pair(root, index)?;
        let value = matrix.get(key.as_str());
        let held = sequence(value.clone());
        if held.is_none() && !is_null(value.as_ref()) {
            return Err(NoEdit);
        }
        if values.is_empty() {
            if !is_null(value.as_ref()) {
                matrix.set(key.as_str(), ScalarValue::null());
            }
            return Ok(None);
        }
        match held {
            Some(seq) => {
                let flow = seq.is_flow_style();
                seq.clear();
                for v in values {
                    seq.push(scalar_of(v, flow));
                }
            }
            None => {
                let seq = Sequence::new_flow();
                for v in values {
                    seq.push(scalar_of(v, true));
                }
                matrix.set(key.as_str(), seq);
            }
        }
        Ok(None)
    })
}

/// Sets the on-fail of step `index` to `prompt`, `None` removing `on-fail` and `tries`. An on-fail map gets its
/// `uses` and the Change rule on its `with`; otherwise it is written as the string `prompts/<name>.md`, or as a block
/// map of `uses` then `with` when a required input must be written. A step with no `tries` gets `tries: 1`.
pub fn set_on_fail(text: &str, index: i64, prompt: Option<&PromptHead>) -> String {
    edit_text(text, |_, root| {
        let step = step_of(root, index)?;
        let Some(prompt) = prompt else {
            step.remove("on-fail");
            step.remove("tries");
            return Ok(None);
        };
        let reference = prompt_uses(&prompt.name);
        match mapping(step.get("on-fail")) {
            Some(current) => {
                set_str(&current, "uses", &reference);
                change_with(root, &current, prompt);
            }
            None => match required_with(root, prompt) {
                None => set_str(&step, "on-fail", &reference),
                Some(w) => {
                    let map = Mapping::new();
                    map.set("uses", scalar_of(&reference, false));
                    map.set("with", w);
                    step.set("on-fail", map);
                }
            },
        }
        if !step.contains_key("tries") {
            set_raw(&step, "tries", "1");
        }
        Ok(None)
    })
}

/// The on-fail of a step as a map to write in: a string one becomes a block map of `uses` alone.
fn on_fail_map(step: &Mapping) -> Result<Mapping, NoEdit> {
    let current = step.get("on-fail");
    if let Some(m) = mapping(current.clone()) {
        return Ok(m);
    }
    let Some(YamlNode::Scalar(s)) = current else {
        return Err(NoEdit);
    };
    let Value::Str(uses) = value_of(&s.value()) else {
        return Err(NoEdit);
    };
    let map = Mapping::new();
    map.set("uses", scalar_of(&uses, false));
    step.set("on-fail", map);
    mapping(step.get("on-fail")).ok_or(NoEdit)
}

/// Sets input `name` of the on-fail's `with` of step `index`; a string on-fail becomes a map of `uses` then `with`.
pub fn set_on_fail_with(text: &str, index: i64, name: &str, value: &str, required: bool) -> String {
    edit_text(text, |_, root| {
        let step = step_of(root, index)?;
        // An empty optional value under a string on-fail has nothing to remove.
        if value.is_empty() && !required && mapping(step.get("on-fail")).is_none() {
            return Ok(None);
        }
        set_with(&on_fail_map(&step)?, name, value, required)?;
        Ok(None)
    })
}

/// Sets the on-fail's `model` of step `index`; `None` removes it. A string on-fail becomes a map of `uses` then
/// `model`.
pub fn set_on_fail_model(text: &str, index: i64, value: Option<&str>) -> String {
    edit_text(text, |_, root| {
        let step = step_of(root, index)?;
        match value {
            None => {
                if let Some(current) = mapping(step.get("on-fail")) {
                    current.remove("model");
                }
            }
            Some(v) => set_str(&on_fail_map(&step)?, "model", v),
        }
        Ok(None)
    })
}

/// Sets `tries` of step `index`, an integer from 1 to 10; `None` removes it.
pub fn set_tries(text: &str, index: i64, tries: Option<i64>) -> String {
    edit_text(text, |_, root| {
        let step = step_of(root, index)?;
        match tries {
            None => {
                step.remove("tries");
            }
            Some(t) if (1..=10).contains(&t) => {
                set_raw(&step, "tries", &t.to_string());
            }
            Some(_) => return Err(NoEdit),
        }
        Ok(None)
    })
}

// -------------------------------------------------------------------------------------------------------------------
// Workflow

/// Sets the workflow's `description` (always written, an empty one as `""`) or `runs-on`.
pub fn set_workflow_key(text: &str, key: &str, value: &str) -> String {
    edit_text(text, |_, root| {
        if let Some(held) = root.get(key)
            && (held.as_mapping().is_some() || held.as_sequence().is_some())
        {
            return Err(NoEdit);
        }
        set_str(root, key, value);
        Ok(None)
    })
}

/// Sets the workflow's `default`: `false` removes the key.
pub fn set_default(text: &str, on: bool) -> String {
    edit_text(text, |_, root| {
        if on {
            set_raw(root, "default", "true");
        } else {
            root.remove("default");
        }
        Ok(None)
    })
}

/// The name "Add input" gives: `input`, then `input2`, `input3`… the first no input has.
pub fn next_input_name(taken: &[String]) -> String {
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
pub fn add_input(text: &str) -> String {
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
pub fn rename_input(text: &str, from: &str, to: &str) -> String {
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
pub fn remove_input(text: &str, name: &str) -> String {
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
pub fn set_input_field(text: &str, name: &str, key: InputKey, value: &FieldValue) -> String {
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

// -------------------------------------------------------------------------------------------------------------------
// The page's edits

/// `text` with `edit` applied: `text` itself when the edit cannot apply. A prompt is named by its row of `prompts`
/// (its name and project); one that is not listed refuses the edit.
pub fn apply_workflow_edit(text: &str, edit: &WorkflowEdit, prompts: &[PromptHead]) -> String {
    let row = |key: &PromptKey| {
        prompts.iter().find(|p| {
            p.name.as_str() == key.name
                && p.project.as_ref().map(ProjectKey::as_str) == key.project.as_deref()
        })
    };
    match edit {
        WorkflowEdit::AddStep { at, prompt } => match row(prompt) {
            None => text.to_string(),
            Some(p) => add_step(text, *at, p),
        },
        WorkflowEdit::MoveStep { index, delta } => move_step(text, *index, *delta),
        WorkflowEdit::RemoveStep { index } => remove_step(text, *index),
        WorkflowEdit::StepPrompt { index, prompt } => match row(prompt) {
            None => text.to_string(),
            Some(p) => change_step_prompt(text, *index, p),
        },
        WorkflowEdit::StepKey { index, key, value } => {
            set_step_key(text, *index, key.as_str(), value.as_deref())
        }
        WorkflowEdit::StepWith {
            index,
            name,
            value,
            required,
        } => set_step_with(text, *index, name, value, *required),
        WorkflowEdit::Matrix { index, on } => set_matrix(text, *index, *on),
        WorkflowEdit::MatrixKey { index, name } => rename_matrix_key(text, *index, name),
        WorkflowEdit::MatrixValues { index, values } => set_matrix_values(text, *index, values),
        WorkflowEdit::OnFail { index, prompt } => match prompt {
            None => set_on_fail(text, *index, None),
            Some(key) => match row(key) {
                None => text.to_string(),
                Some(p) => set_on_fail(text, *index, Some(p)),
            },
        },
        WorkflowEdit::OnFailWith {
            index,
            name,
            value,
            required,
        } => set_on_fail_with(text, *index, name, value, *required),
        WorkflowEdit::OnFailModel { index, value } => {
            set_on_fail_model(text, *index, value.as_deref())
        }
        WorkflowEdit::Tries { index, tries } => set_tries(text, *index, *tries),
        WorkflowEdit::WorkflowKey { key, value } => set_workflow_key(text, key.as_str(), value),
        WorkflowEdit::Default { on } => set_default(text, *on),
        WorkflowEdit::AddInput => add_input(text),
        WorkflowEdit::RenameInput { from, to } => rename_input(text, from, to),
        WorkflowEdit::RemoveInput { name } => remove_input(text, name),
        WorkflowEdit::InputField { name, key, value } => set_input_field(text, name, *key, value),
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

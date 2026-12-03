//! The edits of the steps list: add, move and remove a step, and set a step's prompt, keys and `with`.

use std::str::FromStr;
use yaml_edit::{Mapping, Sequence, YamlFile, YamlNode};

use crate::dashboard::find_prompt::PromptHead;
use crate::language::schema::prompt_uses;
use crate::yaml::splice::{block_spans, comment_ranges, dash_before, line_start, moved, removed};

use super::node::{is_null, mapping, scalar_of, sequence, set_str};
use super::with::{change_with, required_with, set_with};
use super::{NoEdit, crlf, edit_text};

/// The steps list of the workflow, refused when it has none.
fn steps_of(root: &Mapping) -> Result<Sequence, NoEdit> {
    sequence(root.get("steps")).ok_or(NoEdit)
}

/// Step `index` as a map, refused for any other node or position.
pub(super) fn step_of(root: &Mapping, index: i64) -> Result<Mapping, NoEdit> {
    let seq = steps_of(root)?;
    let i = usize::try_from(index).map_err(|_| NoEdit)?;
    mapping(seq.get(i)).ok_or(NoEdit)
}

/// The line break of a text.
fn line_break(text: &str) -> &'static str {
    if crlf(text) { "\r\n" } else { "\n" }
}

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
pub(super) fn add_step(text: &str, at: i64, prompt: &PromptHead) -> String {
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
pub(super) fn move_step(text: &str, index: i64, delta: i64) -> String {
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
pub(super) fn remove_step(text: &str, index: i64) -> String {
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
pub(super) fn change_step_prompt(text: &str, index: i64, prompt: &PromptHead) -> String {
    edit_text(text, |_, root| {
        let step = step_of(root, index)?;
        set_str(&step, "uses", &prompt_uses(&prompt.name));
        change_with(root, &step, prompt);
        Ok(None)
    })
}

/// Sets `runs-on` or `model` of step `index`; `None` removes the key.
pub(super) fn set_step_key(text: &str, index: i64, key: &str, value: Option<&str>) -> String {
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
pub(super) fn set_step_with(
    text: &str,
    index: i64,
    name: &str,
    value: &str,
    required: bool,
) -> String {
    edit_text(text, |_, root| {
        set_with(&step_of(root, index)?, name, value, required)?;
        Ok(None)
    })
}

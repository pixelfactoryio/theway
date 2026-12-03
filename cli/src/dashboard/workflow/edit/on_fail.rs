//! The edits of a step's on-fail: its prompt, its `with`, its `model` and the step's `tries`.

use yaml_edit::{Mapping, YamlNode};

use crate::dashboard::find_prompt::PromptHead;
use crate::language::schema::prompt_uses;
use crate::yaml::text::Value;

use super::node::{mapping, scalar_of, set_raw, set_str, value_of};
use super::steps::step_of;
use super::with::{change_with, required_with, set_with};
use super::{NoEdit, edit_text};

/// Sets the on-fail of step `index` to `prompt`, `None` removing `on-fail` and `tries`. An on-fail map gets its
/// `uses` and the Change rule on its `with`; otherwise it is written as the string `prompts/<name>.md`, or as a block
/// map of `uses` then `with` when a required input must be written. A step with no `tries` gets `tries: 1`.
pub(super) fn set_on_fail(text: &str, index: i64, prompt: Option<&PromptHead>) -> String {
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
pub(super) fn set_on_fail_with(
    text: &str,
    index: i64,
    name: &str,
    value: &str,
    required: bool,
) -> String {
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
pub(super) fn set_on_fail_model(text: &str, index: i64, value: Option<&str>) -> String {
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
pub(super) fn set_tries(text: &str, index: i64, tries: Option<i64>) -> String {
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

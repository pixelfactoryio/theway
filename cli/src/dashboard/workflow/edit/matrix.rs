//! The edits of a step's `matrix`: turn it on or off, rename its key and set its values.

use yaml_edit::{Mapping, ScalarValue, Sequence};

use super::node::{is_null, key_string, mapping, scalar_of, sequence};
use super::steps::step_of;
use super::{NoEdit, edit_text};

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
pub(super) fn set_matrix(text: &str, index: i64, on: bool) -> String {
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
pub(super) fn rename_matrix_key(text: &str, index: i64, name: &str) -> String {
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
pub(super) fn set_matrix_values(text: &str, index: i64, values: &[String]) -> String {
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

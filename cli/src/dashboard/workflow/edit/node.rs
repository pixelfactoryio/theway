//! The YAML node helpers the edits share: reading nodes and writing scalars in their style.

use yaml_edit::{Mapping, Scalar, ScalarStyle, ScalarValue, Sequence, YamlNode};

use crate::yaml::text::{Value, json_string, parse_yaml, quoted_unless_plain, reads_plain};

/// The value a scalar's source text reads as.
pub(super) fn value_of(raw: &str) -> Value {
    parse_yaml(raw).unwrap_or(Value::Null)
}

/// Whether a scalar holds nothing.
fn is_null_scalar(s: &Scalar) -> bool {
    value_of(&s.value()) == Value::Null
}

/// Whether a node is absent or holds nothing.
pub(super) fn is_null(node: Option<&YamlNode>) -> bool {
    match node {
        None => true,
        Some(YamlNode::Scalar(s)) => is_null_scalar(s),
        Some(_) => false,
    }
}

pub(super) fn mapping(node: Option<YamlNode>) -> Option<Mapping> {
    node.and_then(|n| n.as_mapping().cloned())
}

pub(super) fn sequence(node: Option<YamlNode>) -> Option<Sequence> {
    node.and_then(|n| n.as_sequence().cloned())
}

/// A new string scalar: plain when it reads back as itself, else double-quoted.
pub(super) fn scalar_of(value: &str, flow: bool) -> ScalarValue {
    if reads_plain(value, flow) {
        ScalarValue::plain(value)
    } else {
        ScalarValue::double_quoted(value)
    }
}

/// The source text of `value` in the style of the scalar `raw`: single- or double-quoted as it is, plain when it reads
/// back as itself (else double-quoted).
pub(super) fn styled(raw: &str, value: &str, flow: bool) -> String {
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
pub(super) fn set_str(map: &Mapping, key: &str, value: &str) {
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
pub(super) fn set_raw(map: &Mapping, key: &str, raw: &str) {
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

/// A map key as text.
pub(super) fn key_string(key: &YamlNode) -> String {
    match key {
        YamlNode::Scalar(s) => match value_of(&s.value()) {
            Value::Str(v) => v,
            v => crate::yaml::text::key_text(&v),
        },
        other => other.to_string(),
    }
}

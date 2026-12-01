//! Reading YAML text into values, with the parser's error and line; the event tree of a text, with anchors and
//! positions; and the YAML text of a value. No file system access.

use saphyr::{ScalarOwned, YamlLoader, YamlOwned};
use saphyr_parser::{
    Event, Marker, Parser, ScalarStyle, ScanError, Span, SpannedEventReceiver, Tag,
};
use std::borrow::Cow;

/// A YAML value, maps keeping their keys as written and in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Seq(Vec<Value>),
    Map(Vec<(Value, Value)>),
}

impl Value {
    /// The value of the string key `key` of a map; `None` for an absent key or a value that is not a map.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(entries) => entries
                .iter()
                .find(|(k, _)| matches!(k, Value::Str(s) if s == key))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    /// Whether a map holds the string key `key`.
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_map(&self) -> bool {
        matches!(self, Value::Map(_))
    }

    /// The entries of a map, `None` for any other value.
    pub fn entries(&self) -> Option<&[(Value, Value)]> {
        match self {
            Value::Map(entries) => Some(entries),
            _ => None,
        }
    }
}

/// A number as text: an integer without a fraction, any other number with Rust's `{}`.
pub fn num_text(n: f64) -> String {
    if n == 0.0 {
        return "0".to_string();
    }
    format!("{n}")
}

/// A number as JSON: an integer when it is finite with no fraction, `null` when it is not finite.
pub fn num_json(n: f64) -> serde_json::Value {
    // `i64::MAX as f64` is 2^63, so every whole number below it in size converts exactly.
    if n.is_finite() && n.fract() == 0.0 && n.abs() < i64::MAX as f64 {
        serde_json::Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(serde_json::Value::Null, serde_json::Value::Number)
    }
}

/// A scalar value as text: a string as it is, any other scalar as its YAML text.
pub fn scalar_text(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => num_text(*n),
        Value::Str(s) => s.clone(),
        Value::Seq(items) => items
            .iter()
            .map(|i| {
                if *i == Value::Null {
                    String::new()
                } else {
                    scalar_text(i)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Map(_) => "[object Map]".to_string(),
    }
}

/// A map key as text, as error lines and lookups name it.
pub fn key_text(key: &Value) -> String {
    scalar_text(key)
}

/// The resolved value of a scalar event: a quoted scalar is a string, a plain one is read by the core schema, and
/// one with a tag outside the core schema is its text.
pub(crate) fn scalar_value(
    v: Cow<'_, str>,
    style: ScalarStyle,
    tag: Option<&Cow<'_, Tag>>,
) -> Value {
    if let Some(t) = tag
        && !t.is_yaml_core_schema()
    {
        return Value::Str(v.into_owned());
    }
    match saphyr::Scalar::parse_from_cow_and_metadata(v, style, tag) {
        Some(s) => from_scalar(s.into_owned()),
        None => Value::Null,
    }
}

fn from_scalar(s: ScalarOwned) -> Value {
    match s {
        ScalarOwned::Null => Value::Null,
        ScalarOwned::Boolean(b) => Value::Bool(b),
        ScalarOwned::Integer(i) => Value::Num(i as f64),
        ScalarOwned::FloatingPoint(f) => Value::Num(f.0),
        ScalarOwned::String(s) => Value::Str(s),
    }
}

fn from_owned(y: YamlOwned) -> Value {
    match y {
        YamlOwned::Value(s) => from_scalar(s),
        YamlOwned::Representation(s, _, _) => Value::Str(s),
        YamlOwned::Sequence(items) => Value::Seq(items.into_iter().map(from_owned).collect()),
        YamlOwned::Mapping(m) => Value::Map(
            m.into_iter()
                .map(|(k, v)| (from_owned(k), from_owned(v)))
                .collect(),
        ),
        YamlOwned::Tagged(_, inner) => match *inner {
            YamlOwned::Value(s) => Value::Str(scalar_text(&from_scalar(s))),
            other => from_owned(other),
        },
        YamlOwned::Alias(_) | YamlOwned::BadValue => Value::Null,
    }
}

/// The root of the one document of `text` (`None` for a text with no document), or the parser's error. A second
/// document is an error at its start.
fn load(text: &str) -> Result<Option<YamlOwned>, ScanError> {
    let mut parser = Parser::new_from_str(text);
    let mut loader: YamlLoader<'_, YamlOwned> = YamlLoader::default();
    let mut documents = 0;
    while let Some(next) = parser.next_event() {
        let (event, span) = next?;
        if matches!(event, Event::DocumentStart(_)) {
            documents += 1;
            if documents > 1 {
                return Err(ScanError::new_str(span.start, "more than one document"));
            }
        }
        loader.on_event(event, span);
        if let Some(e) = loader.error() {
            return Err(e.clone());
        }
    }
    Ok(loader.into_documents().into_iter().next())
}

/// Why a text is not valid YAML, with the 1-based line of the error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YamlError {
    pub reason: String,
    pub line: usize,
}

fn yaml_error(text: &str, e: &ScanError) -> YamlError {
    let info = e.info().strip_suffix(':').unwrap_or(e.info());
    let line = e.marker().line();
    let col = e.marker().col() + 1;
    let failing = text.split('\n').nth(line.saturating_sub(1)).unwrap_or("");
    let hint = if failing.contains("${{") {
        "; quote a ${{ … }} reference written inside {…}"
    } else {
        ""
    };
    YamlError {
        reason: format!("invalid YAML: {info} at line {line}, column {col}{hint}"),
        line,
    }
}

/// The YAML root of `text` (`Value::Null` for a text with no document), or `invalid YAML: <message> at line <L>,
/// column <C>`.
pub fn parse_yaml(text: &str) -> Result<Value, YamlError> {
    match load(text) {
        Ok(root) => Ok(root.map_or(Value::Null, from_owned)),
        Err(e) => Err(yaml_error(text, &e)),
    }
}

/// The line of the YAML parser's error in `text`, `None` when it parses.
pub fn yaml_error_line(text: &str) -> Option<usize> {
    parse_yaml(text).err().map(|e| e.line)
}

/// A node of a text's first document, as its parser events give it: whether it carries an anchor or is an alias,
/// where it starts, and what it holds.
#[derive(Clone, Debug)]
pub struct Node {
    pub anchored: bool,
    pub start: Marker,
    pub kind: NodeKind,
}

#[derive(Clone, Debug)]
pub enum NodeKind {
    Scalar(Value),
    Alias,
    Seq(Vec<Node>),
    Map(Vec<(Node, Node)>),
}

impl Node {
    /// The scalar's value as a key names it.
    pub fn key_text(&self) -> String {
        match &self.kind {
            NodeKind::Scalar(v) => key_text(v),
            NodeKind::Alias => String::new(),
            NodeKind::Seq(_) => String::new(),
            NodeKind::Map(_) => "[object Map]".to_string(),
        }
    }
}

struct Builder {
    stack: Vec<(Node, Option<Node>)>,
    root: Option<Node>,
}

impl Builder {
    fn push(&mut self, node: Node) {
        match self.stack.last_mut() {
            None => self.root = Some(node),
            Some((parent, key)) => match &mut parent.kind {
                NodeKind::Seq(items) => items.push(node),
                NodeKind::Map(entries) => match key.take() {
                    None => *key = Some(node),
                    Some(k) => entries.push((k, node)),
                },
                _ => {}
            },
        }
    }
}

/// The root node of the first document of `text`, with anchors and positions; `None` when the text has no document
/// or does not parse.
pub fn parse_nodes(text: &str) -> Option<Node> {
    let mut parser = Parser::new_from_str(text);
    let mut b = Builder {
        stack: Vec::new(),
        root: None,
    };
    while let Some(next) = parser.next_event() {
        let (event, span): (Event<'_>, Span) = next.ok()?;
        let start = span.start;
        match event {
            Event::Scalar(v, style, anchor, tag) => {
                let value = scalar_value(v, style, tag.as_ref());
                b.push(Node {
                    anchored: anchor > 0,
                    start,
                    kind: NodeKind::Scalar(value),
                });
            }
            Event::Alias(_) => b.push(Node {
                anchored: true,
                start,
                kind: NodeKind::Alias,
            }),
            Event::SequenceStart(anchor, _) => {
                b.stack.push((
                    Node {
                        anchored: anchor > 0,
                        start,
                        kind: NodeKind::Seq(Vec::new()),
                    },
                    None,
                ));
            }
            Event::MappingStart(anchor, _) => {
                b.stack.push((
                    Node {
                        anchored: anchor > 0,
                        start,
                        kind: NodeKind::Map(Vec::new()),
                    },
                    None,
                ));
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let (node, _) = b.stack.pop()?;
                b.push(node);
            }
            Event::DocumentEnd => break,
            _ => {}
        }
    }
    b.root
}

/// Whether `s` reads back as itself when written plain as the value of `k: ` (in a flow mapping with `flow`).
pub fn reads_plain(s: &str, flow: bool) -> bool {
    if s.is_empty() || s.contains(['\n', '\r']) {
        return false;
    }
    let doc = if flow {
        format!("{{k: {s}}}")
    } else {
        format!("k: {s}")
    };
    match parse_yaml(&doc) {
        Ok(v) => {
            matches!(v.get("k"), Some(Value::Str(r)) if r == s)
                && v.entries().is_some_and(|e| e.len() == 1)
        }
        Err(_) => false,
    }
}

/// `s` as a YAML scalar: plain when it reads back as itself, else double-quoted with JSON escaping.
pub fn quoted_unless_plain(s: &str, flow: bool) -> String {
    if reads_plain(s, flow) {
        s.to_string()
    } else {
        json_string(s)
    }
}

/// `s` as a JSON string.
pub fn json_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

fn scalar_yaml(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => num_text(*n),
        Value::Str(s) => quoted_unless_plain(s, false),
        Value::Seq(items) if items.is_empty() => "[]".to_string(),
        Value::Map(entries) if entries.is_empty() => "{}".to_string(),
        _ => String::new(),
    }
}

fn emit_map(out: &mut String, entries: &[(Value, Value)], indent: usize) {
    let pad = " ".repeat(indent);
    for (k, v) in entries {
        let key = quoted_unless_plain(&key_text(k), false);
        match v {
            Value::Map(inner) if !inner.is_empty() => {
                out.push_str(&format!("{pad}{key}:\n"));
                emit_map(out, inner, indent + 2);
            }
            Value::Seq(items) if !items.is_empty() => {
                out.push_str(&format!("{pad}{key}:\n"));
                emit_seq(out, items, indent + 2);
            }
            _ => out.push_str(&format!("{pad}{key}: {}\n", scalar_yaml(v))),
        }
    }
}

fn emit_seq(out: &mut String, items: &[Value], indent: usize) {
    let pad = " ".repeat(indent);
    for item in items {
        match item {
            Value::Map(inner) if !inner.is_empty() => {
                let mut nested = String::new();
                emit_map(&mut nested, inner, indent + 2);
                out.push_str(&format!("{pad}- {}", &nested[indent + 2..]));
            }
            Value::Seq(inner) if !inner.is_empty() => {
                let mut nested = String::new();
                emit_seq(&mut nested, inner, indent + 2);
                out.push_str(&format!("{pad}- {}", &nested[indent + 2..]));
            }
            _ => out.push_str(&format!("{pad}- {}\n", scalar_yaml(item))),
        }
    }
}

/// The YAML text of a value: block style, two-space indent, map keys in order, a list under a key as `key:` then
/// `  - item` lines, `{}` and `[]` for empty collections, strings plain when they read back as themselves, else
/// double-quoted.
pub fn stringify(v: &Value) -> String {
    let mut out = String::new();
    match v {
        Value::Map(entries) if !entries.is_empty() => emit_map(&mut out, entries, 0),
        Value::Seq(items) if !items.is_empty() => emit_seq(&mut out, items, 0),
        _ => {
            out.push_str(&scalar_yaml(v));
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn num_json_writes_a_whole_number_as_an_integer_up_to_i64() {
        assert_eq!(num_json(2.0).to_string(), "2");
        assert_eq!(num_json(1e16).to_string(), "10000000000000000");
        assert_eq!(num_json(-1e16).to_string(), "-10000000000000000");
        assert_eq!(num_json(1.5).to_string(), "1.5");
        assert_eq!(num_json(f64::INFINITY), serde_json::Value::Null);
    }
}

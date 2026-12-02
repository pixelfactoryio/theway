//! YAML text: one parse of a text gives its tree of spanned nodes, its value with aliases resolved, and its error with
//! the line it is on; and the YAML text of a value. No file system access.

use saphyr::ScalarOwned;
use saphyr_parser::{Event, Marker, Parser, ScalarStyle, ScanError, Tag};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::text::Segment;

/// A YAML value, maps keeping their keys as written and in order. Every key of a map is a scalar.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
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

/// A value as JSON: an integer as a JSON integer, a float as a JSON number (`null` when it is not finite), a map with
/// its keys as text, in order.
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Value::Null => serializer.serialize_unit(),
            Value::Bool(b) => serializer.serialize_bool(*b),
            Value::Int(i) => serializer.serialize_i64(*i),
            Value::Float(f) => serializer.serialize_f64(*f),
            Value::Str(s) => serializer.serialize_str(s),
            Value::Seq(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Value::Map(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (k, v) in entries {
                    map.serialize_entry(&key_text(k), v)?;
                }
                map.end()
            }
        }
    }
}

/// A scalar value as text: a string as it is, any other scalar as its YAML text, a float with Rust's `{}`; a list or
/// a map has none, `""`.
pub fn scalar_text(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f}"),
        Value::Str(s) => s.clone(),
        Value::Seq(_) | Value::Map(_) => String::new(),
    }
}

/// A map key as text, as error lines and lookups name it.
pub fn key_text(key: &Value) -> String {
    scalar_text(key)
}

/// The value of a scalar event: a quoted scalar is a string, a plain one is read by the core schema, and one with a
/// tag outside the core schema is its text.
fn scalar_value(v: Cow<'_, str>, style: ScalarStyle, tag: Option<&Cow<'_, Tag>>) -> Value {
    if let Some(t) = tag
        && !t.is_yaml_core_schema()
    {
        return Value::Str(v.into_owned());
    }
    match saphyr::Scalar::parse_from_cow_and_metadata(v, style, tag).map(|s| s.into_owned()) {
        Some(ScalarOwned::Null) | None => Value::Null,
        Some(ScalarOwned::Boolean(b)) => Value::Bool(b),
        Some(ScalarOwned::Integer(i)) => Value::Int(i),
        Some(ScalarOwned::FloatingPoint(f)) => Value::Float(f.0),
        Some(ScalarOwned::String(s)) => Value::Str(s),
    }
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

/// The most nodes the aliases of a text may expand to, as saphyr's loader bounds them.
const ALIAS_BUDGET: usize = 100_000;

/// A node of a text's first document: where it starts, where its value ends (`end`, past a block collection's last
/// line), where it ends with its trailing comment and line break (`node_end`), all byte offsets; its anchor id (0 for
/// none) and what it holds.
#[derive(Clone, Debug)]
pub struct Node {
    pub start: usize,
    pub end: usize,
    pub node_end: usize,
    pub anchor: usize,
    pub kind: NodeKind,
    /// The number of nodes the node stands for once its aliases are expanded, as the alias budget counts them.
    size: usize,
}

#[derive(Clone, Debug)]
pub enum NodeKind {
    Scalar(Value),
    /// An alias, by the anchor id it names; 0 when it names no anchor whose node is complete.
    Alias(usize),
    Seq(Vec<Node>),
    Map(Vec<(Node, Node)>),
}

impl Node {
    pub fn is_map(&self) -> bool {
        matches!(self.kind, NodeKind::Map(_))
    }

    pub fn is_seq(&self) -> bool {
        matches!(self.kind, NodeKind::Seq(_))
    }

    pub fn is_alias(&self) -> bool {
        matches!(self.kind, NodeKind::Alias(_))
    }

    /// Whether the node carries an anchor or is an alias.
    pub fn anchored(&self) -> bool {
        self.anchor > 0 || self.is_alias()
    }

    /// The value of a scalar node, `None` for any other.
    pub fn scalar(&self) -> Option<&Value> {
        match &self.kind {
            NodeKind::Scalar(v) => Some(v),
            _ => None,
        }
    }

    /// The string of a string scalar, else `None`.
    pub fn str(&self) -> Option<&str> {
        self.scalar().and_then(Value::as_str)
    }

    /// A node holding nothing: a null scalar (`key:`, `key: ~`, `key: null`).
    pub fn is_null(&self) -> bool {
        matches!(self.scalar(), Some(Value::Null))
    }

    /// The pairs of a map, empty for any other node.
    pub fn pairs(&self) -> &[(Node, Node)] {
        match &self.kind {
            NodeKind::Map(pairs) => pairs,
            _ => &[],
        }
    }

    /// The items of a list, empty for any other node.
    pub fn items(&self) -> &[Node] {
        match &self.kind {
            NodeKind::Seq(items) => items,
            _ => &[],
        }
    }

    /// The value of the string key `key` of a map; `None` when absent or when the node is not a map.
    pub fn get(&self, key: &str) -> Option<&Node> {
        self.pairs()
            .iter()
            .find(|(k, _)| k.str() == Some(key))
            .map(|(_, v)| v)
    }

    /// Whether a map holds the string key `key`.
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

/// A scalar key as the duplicate-key check compares it: by type and value, a float by its bits.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum KeyId {
    Null,
    Bool(bool),
    Int(i64),
    Float(u64),
    Str(String),
}

impl KeyId {
    fn of(v: &Value) -> Option<KeyId> {
        Some(match v {
            Value::Null => KeyId::Null,
            Value::Bool(b) => KeyId::Bool(*b),
            Value::Int(i) => KeyId::Int(*i),
            Value::Float(f) => KeyId::Float(f.to_bits()),
            Value::Str(s) => KeyId::Str(s.clone()),
            Value::Seq(_) | Value::Map(_) => return None,
        })
    }
}

/// The offset past the line break that ends the line of `at`, when the rest of that line holds only spaces and an
/// optional comment; the text's end when it ends there; `None` otherwise.
fn rest_is_trailing(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = at;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'#' {
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
    }
    match bytes.get(i) {
        None => Some(i),
        Some(b'\n') => Some(i + 1),
        Some(b'\r') if bytes.get(i + 1) == Some(&b'\n') => Some(i + 2),
        _ => None,
    }
}

/// The end of a block scalar's text: its span up to the line break of its last line holding more than white space.
fn block_scalar_end(text: &str, start: usize, end: usize) -> usize {
    let mut keep = 0;
    let mut pos = 0;
    for line in text[start..end].split_inclusive('\n') {
        pos += line.len();
        if !line.trim().is_empty() {
            keep = pos;
        }
    }
    start + keep
}

/// A collection whose end event has not come yet: its node and where its event starts, the key waiting for its
/// value with where that starts, and the keys it holds.
struct Open {
    node: Node,
    mark: Marker,
    key: Option<(Node, Marker)>,
    keys: HashSet<KeyId>,
}

#[cfg(test)]
thread_local! {
    /// How many times `Doc::parse` ran on this thread.
    pub static PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A text's first document as a tree of nodes, with its anchors by id and the first reason the text is not valid
/// YAML.
pub struct Doc<'t> {
    pub text: &'t str,
    /// The root of the first document; `None` when the text has no document or the first one does not read to its
    /// end.
    pub root: Option<Node>,
    anchors: HashMap<usize, Node>,
    error: Option<YamlError>,
}

impl<'t> Doc<'t> {
    /// Parses `text` once: the tree of its first document and the first error of the text, whether the parser's, a
    /// second document, a duplicate key, a key that is not a scalar, or aliases that expand past the budget. The tree
    /// is read even when one of the last three is found in it.
    pub fn parse(text: &'t str) -> Doc<'t> {
        #[cfg(test)]
        PARSES.with(|n| n.set(n.get() + 1));
        let offsets: Vec<usize> = text
            .char_indices()
            .map(|(b, _)| b)
            .chain(std::iter::once(text.len()))
            .collect();
        let mut b = Builder {
            text,
            byte: |i: usize| offsets.get(i).copied().unwrap_or(text.len()),
            stack: Vec::new(),
            root: None,
            anchors: HashMap::new(),
            budget: ALIAS_BUDGET,
            error: None,
        };
        let mut parser = Parser::new_from_str(text);
        let mut documents = 0;
        let mut done = false;
        while let Some(next) = parser.next_event() {
            let (event, span) = match next {
                Ok(e) => e,
                Err(e) => {
                    b.fail(&e);
                    break;
                }
            };
            match event {
                Event::DocumentStart(_) => {
                    documents += 1;
                    if documents > 1 {
                        b.fail(&ScanError::new_str(span.start, "more than one document"));
                    }
                }
                Event::DocumentEnd => done = true,
                _ if done => {}
                _ => b.on_event(event, span.start, span.end.index()),
            }
            if b.error.is_some() && done {
                break;
            }
        }
        let root = if b.stack.is_empty() { b.root } else { None };
        Doc {
            text,
            root,
            anchors: b.anchors,
            error: b.error,
        }
    }

    /// The first reason the text is not valid YAML, `None` when it is.
    pub fn error(&self) -> Option<&YamlError> {
        self.error.as_ref()
    }

    /// The text's value, aliases resolved (`Value::Null` for a text with no document), or its error.
    pub fn value(&self) -> Result<Value, YamlError> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        Ok(match &self.root {
            None => Value::Null,
            // The aliases were counted against the budget when they were read.
            Some(root) => {
                let mut unbounded = usize::MAX;
                self.value_in(root, &mut unbounded, true)
                    .unwrap_or(Value::Null)
            }
        })
    }

    /// The value a node reads as, its aliases resolved; `None` when an alias names no anchor or the aliases expand to
    /// more nodes than the budget.
    pub fn resolve(&self, node: &Node) -> Option<Value> {
        let mut budget = ALIAS_BUDGET;
        self.value_in(node, &mut budget, false)
    }

    /// The value of `node`; an alias that names no anchor is null with `lenient`, else gives `None`.
    fn value_in(&self, node: &Node, budget: &mut usize, lenient: bool) -> Option<Value> {
        *budget = budget.checked_sub(1)?;
        Some(match &node.kind {
            NodeKind::Scalar(v) => v.clone(),
            NodeKind::Alias(id) => match self.anchors.get(id) {
                Some(anchored) => return self.value_in(anchored, budget, lenient),
                None if lenient => Value::Null,
                None => return None,
            },
            NodeKind::Seq(items) => Value::Seq(
                items
                    .iter()
                    .map(|i| self.value_in(i, budget, lenient))
                    .collect::<Option<Vec<_>>>()?,
            ),
            NodeKind::Map(pairs) => Value::Map(
                pairs
                    .iter()
                    .map(|(k, v)| {
                        Some((
                            self.value_in(k, budget, lenient)?,
                            self.value_in(v, budget, lenient)?,
                        ))
                    })
                    .collect::<Option<Vec<_>>>()?,
            ),
        })
    }

    /// The YAML source text of a node: its value's range; `""` for none.
    pub fn source(&self, node: Option<&Node>) -> String {
        match node {
            None => String::new(),
            Some(n) => self.text[n.start..n.end.max(n.start)].to_string(),
        }
    }

    /// The 1-based line of a byte offset.
    pub fn line_of(&self, at: usize) -> usize {
        self.text[..at.min(self.text.len())].matches('\n').count() + 1
    }

    /// The line of a list item's `-`: the first `-` found going back from the item's start, over white space and
    /// comments.
    fn dash_line(&self, start: usize) -> usize {
        let text = self.text;
        let bytes = text.as_bytes();
        let mut i = start as isize - 1;
        loop {
            while i >= 0 && bytes[i as usize].is_ascii_whitespace() {
                i -= 1;
            }
            if i < 0 || bytes[i as usize] == b'-' {
                break;
            }
            // On a comment's text: go back to before its `#` (at the line's start or after white space).
            let line_start = text[..=i as usize].rfind('\n').map_or(0, |p| p + 1);
            let line = &text[line_start..=i as usize];
            let hash = line.char_indices().find(|&(at, c)| {
                c == '#' && (at == 0 || line[..at].ends_with(char::is_whitespace))
            });
            let Some((at, _)) = hash else { break };
            i = (line_start + at) as isize - 1;
        }
        let at = if i >= 0 && bytes[i as usize] == b'-' {
            i as usize
        } else {
            start
        };
        self.line_of(at)
    }

    /// The line (from 1) of the deepest segment of `segments` present in the tree: a key's line, or for a list index
    /// the line of that item's `-`; `None` when not even the first segment is present.
    pub fn line_of_path(&self, segments: &[Segment]) -> Option<usize> {
        let mut node: Option<&Node> = self.root.as_ref();
        let mut line = None;
        for seg in segments {
            let Some(n) = node else { break };
            match seg {
                Segment::Key(k) if n.is_map() => {
                    let Some((key, value)) = n
                        .pairs()
                        .iter()
                        .find(|(key, _)| key.scalar().is_some_and(|v| key_text(v) == *k))
                    else {
                        break;
                    };
                    line = Some(self.line_of(key.start));
                    node = Some(value);
                }
                Segment::Index(i) if n.is_seq() => {
                    let Some(item) = n.items().get(*i) else { break };
                    line = Some(self.dash_line(item.start));
                    node = Some(item);
                }
                _ => break,
            }
        }
        line
    }

    /// Whether a text holds an anchor or an alias, read up to its first parse error.
    pub fn has_anchors(text: &str) -> bool {
        let mut parser = Parser::new_from_str(text);
        while let Some(next) = parser.next_event() {
            let Ok((event, _)) = next else {
                return false;
            };
            match event {
                Event::Alias(_) => return true,
                Event::Scalar(_, _, a, _)
                | Event::SequenceStart(a, _)
                | Event::MappingStart(a, _)
                    if a > 0 =>
                {
                    return true;
                }
                Event::DocumentEnd => break,
                _ => {}
            }
        }
        false
    }
}

/// What `Doc::parse` builds while it reads the events of the first document.
struct Builder<'t, F: Fn(usize) -> usize> {
    text: &'t str,
    /// The byte offset of a char index.
    byte: F,
    stack: Vec<Open>,
    root: Option<Node>,
    anchors: HashMap<usize, Node>,
    /// The nodes the aliases read so far may still expand to.
    budget: usize,
    error: Option<YamlError>,
}

/// Records `e` in `error` when it holds no error yet.
fn first_error(error: &mut Option<YamlError>, text: &str, e: &ScanError) {
    if error.is_none() {
        *error = Some(yaml_error(text, e));
    }
}

impl<F: Fn(usize) -> usize> Builder<'_, F> {
    fn fail(&mut self, e: &ScanError) {
        first_error(&mut self.error, self.text, e);
    }

    fn trailing(&self, end: usize) -> usize {
        rest_is_trailing(self.text, end).unwrap_or(end)
    }

    fn on_event(&mut self, event: Event<'_>, mark: Marker, end_index: usize) {
        let start = (self.byte)(mark.index());
        let end = (self.byte)(end_index);
        match event {
            Event::Scalar(v, style, anchor, tag) => {
                let value = scalar_value(v, style, tag.as_ref());
                let (end, node_end) = match style {
                    ScalarStyle::Literal | ScalarStyle::Folded => {
                        let e = block_scalar_end(self.text, start, end);
                        (e, e)
                    }
                    _ => (end, self.trailing(end)),
                };
                let node = Node {
                    start,
                    end,
                    node_end,
                    anchor,
                    kind: NodeKind::Scalar(value),
                    size: 1,
                };
                self.push(node, mark);
            }
            Event::Alias(id) => {
                // An alias of a node still open names nothing: it reads as null.
                let (id, size) = match self.anchors.get(&id).map(|n| n.size) {
                    Some(size) if size > self.budget => {
                        self.fail(&ScanError::new_str(
                            mark,
                            "alias expansion exceeded the maximum node budget (possible billion-laughs attack)",
                        ));
                        (id, size)
                    }
                    Some(size) => {
                        self.budget -= size;
                        (id, size)
                    }
                    None => (0, 1),
                };
                let node = Node {
                    start,
                    end,
                    node_end: self.trailing(end),
                    anchor: 0,
                    kind: NodeKind::Alias(id),
                    size,
                };
                self.push(node, mark);
            }
            Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _) => {
                let kind = if matches!(event, Event::SequenceStart(..)) {
                    NodeKind::Seq(Vec::new())
                } else {
                    NodeKind::Map(Vec::new())
                };
                self.stack.push(Open {
                    node: Node {
                        start,
                        end: start,
                        node_end: start,
                        anchor,
                        kind,
                        size: 1,
                    },
                    mark,
                    key: None,
                    keys: HashSet::new(),
                });
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let Some(mut open) = self.stack.pop() else {
                    return;
                };
                // A map whose last key has no value yet: a key-only pair holds a null.
                if let (NodeKind::Map(pairs), Some((k, _))) = (&mut open.node.kind, open.key.take())
                {
                    let at = k.end;
                    open.node.size += 2;
                    pairs.push((
                        k,
                        Node {
                            start: at,
                            end: at,
                            node_end: at,
                            anchor: 0,
                            kind: NodeKind::Scalar(Value::Null),
                            size: 1,
                        },
                    ));
                }
                // A flow collection's end event covers its `]` or `}`; a block one's is empty.
                let flow = end > start && self.text[start..].starts_with([']', '}']);
                if flow {
                    open.node.end = end;
                    open.node.node_end = self.trailing(end);
                } else {
                    let last = match &open.node.kind {
                        NodeKind::Seq(items) => items.last().map(|n| n.node_end),
                        NodeKind::Map(pairs) => {
                            pairs.last().map(|(k, v)| v.node_end.max(k.node_end))
                        }
                        _ => None,
                    };
                    let e = last.unwrap_or(start).max(open.node.start);
                    open.node.end = e;
                    open.node.node_end = e;
                }
                self.push(open.node, open.mark);
            }
            _ => {}
        }
    }

    /// Adds a complete node to the collection that holds it, or makes it the root; `mark` is where its event
    /// starts, where an error about it as a key points.
    fn push(&mut self, node: Node, mark: Marker) {
        if node.anchor > 0 {
            self.anchors.insert(node.anchor, node.clone());
        }
        let Some(open) = self.stack.last_mut() else {
            self.root = Some(node);
            return;
        };
        let mut problem = None;
        match &mut open.node.kind {
            NodeKind::Seq(items) => {
                open.node.size += node.size;
                items.push(node);
            }
            NodeKind::Map(pairs) => match open.key.take() {
                None => open.key = Some((node, mark)),
                Some((key, key_mark)) => {
                    open.node.size += 1 + node.size;
                    problem = match key_id(&key, &self.anchors) {
                        None => Some((key_mark, "a key must be a plain value")),
                        Some(id) => (!open.keys.insert(id))
                            .then_some((key_mark, "duplicated key in mapping")),
                    };
                    pairs.push((key, node));
                }
            },
            _ => {}
        }
        if let Some((at, info)) = problem {
            self.fail(&ScanError::new_str(at, info));
        }
    }
}

/// How the duplicate-key check compares a key, its alias resolved; `None` for a key that is not a scalar. An alias
/// that names nothing reads as null.
fn key_id(key: &Node, anchors: &HashMap<usize, Node>) -> Option<KeyId> {
    let kind = match &key.kind {
        NodeKind::Alias(id) => match anchors.get(id) {
            Some(anchored) => &anchored.kind,
            None => return Some(KeyId::Null),
        },
        kind => kind,
    };
    match kind {
        NodeKind::Scalar(v) => KeyId::of(v),
        NodeKind::Alias(_) => Some(KeyId::Null),
        NodeKind::Seq(_) | NodeKind::Map(_) => None,
    }
}

/// The YAML root of `text` (`Value::Null` for a text with no document), or `invalid YAML: <message> at line <L>,
/// column <C>`.
pub fn parse_yaml(text: &str) -> Result<Value, YamlError> {
    Doc::parse(text).value()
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
        Value::Int(_) | Value::Float(_) => scalar_text(v),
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
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

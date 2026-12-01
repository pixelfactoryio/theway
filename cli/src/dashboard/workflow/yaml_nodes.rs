//! A workflow's text as a tree of YAML nodes with their byte ranges, read from saphyr's parser events: what the
//! drawing, the forms and the line lookups read. No file system access.

use saphyr_parser::{Event, Parser, ScalarStyle};
use std::collections::HashMap;

use crate::yaml_text::{Value, key_text, parse_yaml, scalar_value};

/// The most nodes resolving aliases may produce for one value, as saphyr's loader bounds it.
const ALIAS_BUDGET: usize = 100_000;

/// A node of the text: where it starts, where its value ends (`end`, past a block collection's last line), where it
/// ends with its trailing comment and line break (`node_end`), its anchor id (0 for none) and what it holds.
#[derive(Clone, Debug)]
pub struct Node {
    pub start: usize,
    pub end: usize,
    pub node_end: usize,
    pub anchor: usize,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Scalar(Value, ScalarStyle),
    Alias(usize),
    Seq(Vec<Node>, bool),
    Map(Vec<(Node, Node)>, bool),
}

impl Node {
    pub fn is_map(&self) -> bool {
        matches!(self.kind, Kind::Map(..))
    }

    pub fn is_seq(&self) -> bool {
        matches!(self.kind, Kind::Seq(..))
    }

    pub fn is_alias(&self) -> bool {
        matches!(self.kind, Kind::Alias(_))
    }

    /// The value of a scalar node, `None` for any other.
    pub fn scalar(&self) -> Option<&Value> {
        match &self.kind {
            Kind::Scalar(v, _) => Some(v),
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
            Kind::Map(pairs, _) => pairs,
            _ => &[],
        }
    }

    /// The items of a list, empty for any other node.
    pub fn items(&self) -> &[Node] {
        match &self.kind {
            Kind::Seq(items, _) => items,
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

/// The string a map key reads as: a scalar's text, else `[object Map]` or the items joined, as JavaScript's `String`
/// gives them.
pub fn key_string(key: &Node, doc: &Doc<'_>) -> String {
    match key.scalar() {
        Some(v) => key_text(v),
        None => doc.value(key).map_or_else(String::new, |v| key_text(&v)),
    }
}

/// A text's first document as a tree of nodes, with its anchors by id.
pub struct Doc<'t> {
    pub text: &'t str,
    pub root: Option<Node>,
    anchors: HashMap<usize, Node>,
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

struct Open {
    node: Node,
    key: Option<Node>,
}

impl<'t> Doc<'t> {
    /// The tree of `text`'s first document; `None` when its events do not read to the end of that document.
    pub fn parse(text: &'t str) -> Option<Doc<'t>> {
        let offsets: Vec<usize> = text
            .char_indices()
            .map(|(b, _)| b)
            .chain(std::iter::once(text.len()))
            .collect();
        let byte = |i: usize| offsets.get(i).copied().unwrap_or(text.len());
        let mut parser = Parser::new_from_str(text);
        let mut stack: Vec<Open> = Vec::new();
        let mut root: Option<Node> = None;
        let mut anchors: HashMap<usize, Node> = HashMap::new();

        let push = |stack: &mut Vec<Open>,
                    root: &mut Option<Node>,
                    anchors: &mut HashMap<usize, Node>,
                    node: Node| {
            if node.anchor > 0 {
                anchors.insert(node.anchor, node.clone());
            }
            match stack.last_mut() {
                None => *root = Some(node),
                Some(open) => match &mut open.node.kind {
                    Kind::Seq(items, _) => items.push(node),
                    Kind::Map(pairs, _) => match open.key.take() {
                        None => open.key = Some(node),
                        Some(k) => pairs.push((k, node)),
                    },
                    _ => {}
                },
            }
        };
        let trailing = |end: usize| rest_is_trailing(text, end).unwrap_or(end);

        while let Some(next) = parser.next_event() {
            let (event, span) = next.ok()?;
            let start = byte(span.start.index());
            let end = byte(span.end.index());
            match event {
                Event::Scalar(v, style, anchor, tag) => {
                    let value = scalar_value(v, style, tag.as_ref());
                    let (end, node_end) = match style {
                        ScalarStyle::Literal | ScalarStyle::Folded => {
                            let e = block_scalar_end(text, start, end);
                            (e, e)
                        }
                        _ => (end, trailing(end)),
                    };
                    push(
                        &mut stack,
                        &mut root,
                        &mut anchors,
                        Node {
                            start,
                            end,
                            node_end,
                            anchor,
                            kind: Kind::Scalar(value, style),
                        },
                    );
                }
                Event::Alias(id) => push(
                    &mut stack,
                    &mut root,
                    &mut anchors,
                    Node {
                        start,
                        end,
                        node_end: trailing(end),
                        anchor: 0,
                        kind: Kind::Alias(id),
                    },
                ),
                Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _) => {
                    let kind = if matches!(event, Event::SequenceStart(..)) {
                        Kind::Seq(Vec::new(), false)
                    } else {
                        Kind::Map(Vec::new(), false)
                    };
                    stack.push(Open {
                        node: Node {
                            start,
                            end: start,
                            node_end: start,
                            anchor,
                            kind,
                        },
                        key: None,
                    });
                }
                Event::SequenceEnd | Event::MappingEnd => {
                    let mut open = stack.pop()?;
                    // A map whose last key has no value yet: a key-only pair holds a null.
                    if let (Kind::Map(pairs, _), Some(k)) = (&mut open.node.kind, open.key.take()) {
                        let at = k.end;
                        pairs.push((
                            k,
                            Node {
                                start: at,
                                end: at,
                                node_end: at,
                                anchor: 0,
                                kind: Kind::Scalar(Value::Null, ScalarStyle::Plain),
                            },
                        ));
                    }
                    // A flow collection's end event covers its `]` or `}`; a block one's is empty.
                    let flow = end > start && text[start..].starts_with([']', '}']);
                    if let Kind::Seq(_, f) | Kind::Map(_, f) = &mut open.node.kind {
                        *f = flow;
                    }
                    if flow {
                        open.node.end = end;
                        open.node.node_end = trailing(end);
                    } else {
                        let last = match &open.node.kind {
                            Kind::Seq(items, _) => items.last().map(|n| n.node_end),
                            Kind::Map(pairs, _) => {
                                pairs.last().map(|(k, v)| v.node_end.max(k.node_end))
                            }
                            _ => None,
                        };
                        let e = last.unwrap_or(start).max(open.node.start);
                        open.node.end = e;
                        open.node.node_end = e;
                    }
                    let node = open.node;
                    push(&mut stack, &mut root, &mut anchors, node);
                }
                Event::DocumentEnd => break,
                _ => {}
            }
        }
        if !stack.is_empty() {
            return None;
        }
        Some(Doc {
            text,
            root,
            anchors,
        })
    }

    /// The YAML source text of a node: its value's range; `""` for none.
    pub fn source(&self, node: Option<&Node>) -> String {
        match node {
            None => String::new(),
            Some(n) => self.text[n.start..n.end.max(n.start)].to_string(),
        }
    }

    /// The value a node reads as, its aliases resolved; `None` when an alias names no anchor or the aliases expand to
    /// more nodes than the budget.
    pub fn value(&self, node: &Node) -> Option<Value> {
        let mut budget = ALIAS_BUDGET;
        self.value_in(node, &mut budget)
    }

    fn value_in(&self, node: &Node, budget: &mut usize) -> Option<Value> {
        *budget = budget.checked_sub(1)?;
        Some(match &node.kind {
            Kind::Scalar(v, _) => v.clone(),
            Kind::Alias(id) => return self.value_in(self.anchors.get(id)?, budget),
            Kind::Seq(items, _) => Value::Seq(
                items
                    .iter()
                    .map(|i| self.value_in(i, budget))
                    .collect::<Option<Vec<_>>>()?,
            ),
            Kind::Map(pairs, _) => Value::Map(
                pairs
                    .iter()
                    .map(|(k, v)| Some((self.value_in(k, budget)?, self.value_in(v, budget)?)))
                    .collect::<Option<Vec<_>>>()?,
            ),
        })
    }

    /// The 1-based line of a byte offset.
    pub fn line_of(&self, at: usize) -> usize {
        self.text[..at.min(self.text.len())].matches('\n').count() + 1
    }
}

/// Whether a text parses as one YAML document, duplicate keys refused: what the workflow's views and edits read.
pub fn parses(text: &str) -> bool {
    parse_yaml(text).is_ok()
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
            Event::Scalar(_, _, a, _) | Event::SequenceStart(a, _) | Event::MappingStart(a, _)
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

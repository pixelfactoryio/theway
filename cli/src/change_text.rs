//! The text of a `change.yaml`: its check, the lines of its issues, the status of a change, and the edits
//! `theway task done` makes to it. No file system access.

use std::str::FromStr;
use yaml_edit::{Mapping, ScalarStyle, ScalarValue, YamlFile, YamlNode};

use crate::text::{Segment, escaped, path_segments};
use crate::yaml_splice::{comment_ranges, moved, removed};
use crate::yaml_text::{Doc, Node, NodeKind, Value, json_string, key_text, quoted_unless_plain};

pub const CHANGE_VERSION: &str = "theway.change/v1beta1";

pub const ROOT_KEYS: [&str; 3] = ["version", "description", "tasks"];
pub const TASK_KEYS: [&str; 2] = ["text", "done"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeTask {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub description: String,
    pub tasks: Vec<ChangeTask>,
}

/// What `check_change_text` gives: the change, or every reason its text is invalid.
pub type ChangeCheck = Result<Change, Vec<String>>;

/// Whether `v` is a string with more than white space.
pub fn non_empty(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Str(s)) if !s.trim().is_empty())
}

/// A task's `<where>: <message>` errors, in its key order, then its missing keys.
pub fn task_issues(v: &Value, at: &str) -> Vec<String> {
    let Some(entries) = v.entries() else {
        return vec![format!("{at}: must be a map")];
    };
    let mut out = Vec::new();
    for (k, value) in entries {
        let key = key_text(k);
        if key == "text" {
            if !non_empty(Some(value)) {
                out.push(format!("{at}.text: must be a non-empty string"));
            }
        } else if key == "done" {
            if !matches!(value, Value::Bool(_)) {
                out.push(format!("{at}.done: must be true or false"));
            }
        } else {
            out.push(format!("{at}.{}: unknown key", escaped(&key)));
        }
    }
    if !v.has("text") {
        out.push(format!("{at}.text: is required"));
    }
    out
}

pub const ANCHOR: &str = "anchors and aliases are not allowed";

/// One `<where>: anchors and aliases are not allowed` line per anchor and per alias of the document, in document
/// order. `<where>` is the node's path in the error grammar of `change.yaml`, never deeper: a map key takes the path
/// of the map that holds it, a node below a root key's value or below `tasks[i].<key>` the path of its nearest named
/// ancestor; the root and the root map's keys have no path.
fn anchor_issues(doc: &Doc<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(root) = &doc.root else {
        return out;
    };
    fn flag(out: &mut Vec<String>, node: &Node, at: Option<&str>) {
        if node.anchored() {
            out.push(match at {
                None => ANCHOR.to_string(),
                Some(w) => format!("{w}: {ANCHOR}"),
            });
        }
    }
    // Every node of the subtree, all at `at` (an alias is not followed).
    fn all(out: &mut Vec<String>, node: &Node, at: Option<&str>) {
        flag(out, node, at);
        match &node.kind {
            NodeKind::Seq(items) => items.iter().for_each(|i| all(out, i, at)),
            NodeKind::Map(entries) => {
                for (k, v) in entries {
                    all(out, k, at);
                    all(out, v, at);
                }
            }
            _ => {}
        }
    }
    let NodeKind::Map(entries) = &root.kind else {
        all(&mut out, root, None);
        return out;
    };
    flag(&mut out, root, None);
    for (k, v) in entries {
        all(&mut out, k, None);
        let key = escaped(&node_key(k));
        let NodeKind::Seq(tasks) = &v.kind else {
            all(&mut out, v, Some(&key));
            continue;
        };
        if key != "tasks" {
            all(&mut out, v, Some(&key));
            continue;
        }
        flag(&mut out, v, Some("tasks"));
        for (i, task) in tasks.iter().enumerate() {
            let at = format!("tasks[{i}]");
            let NodeKind::Map(pairs) = &task.kind else {
                all(&mut out, task, Some(&at));
                continue;
            };
            flag(&mut out, task, Some(&at));
            for (pk, pv) in pairs {
                all(&mut out, pk, Some(&at));
                all(
                    &mut out,
                    pv,
                    Some(&format!("{at}.{}", escaped(&node_key(pk)))),
                );
            }
        }
    }
    out
}

/// A key node as text: a scalar's text, `""` for any other node.
fn node_key(key: &Node) -> String {
    key.scalar().map(key_text).unwrap_or_default()
}

/// The change a `change.yaml` text holds, or every reason it is invalid: `<where>: <message>`, or `<message>` alone
/// for a file-level rule; collected in the file's key order, then the missing keys.
pub fn check_change_text(text: &str) -> ChangeCheck {
    check_doc(&Doc::parse(text))
}

/// The check of a parsed `change.yaml` (see `check_change_text`).
fn check_doc(doc: &Doc<'_>) -> ChangeCheck {
    let root = doc.value().map_err(|e| vec![e.reason])?;
    let anchors = anchor_issues(doc);
    if !anchors.is_empty() {
        return Err(anchors);
    }
    let Some(entries) = root.entries() else {
        return Err(vec!["must be a map".to_string()]);
    };

    let mut issues = Vec::new();
    for (k, value) in entries {
        let key = key_text(k);
        match key.as_str() {
            "version" => {
                if value.as_str() != Some(CHANGE_VERSION) {
                    issues.push(format!("version: must be {CHANGE_VERSION}"));
                }
            }
            "description" => {
                if !non_empty(Some(value))
                    || value.as_str().is_some_and(|s| s.contains(['\r', '\n']))
                {
                    issues.push("description: must be a non-empty string on one line".to_string());
                }
            }
            "tasks" => match value {
                Value::Seq(items) if !items.is_empty() => {
                    for (i, t) in items.iter().enumerate() {
                        issues.extend(task_issues(t, &format!("tasks[{i}]")));
                    }
                }
                _ => issues.push("tasks: must be a list with at least one task".to_string()),
            },
            _ => issues.push(format!("{}: unknown key", escaped(&key))),
        }
    }
    for key in ROOT_KEYS {
        if !root.has(key) {
            issues.push(format!("{key}: is required"));
        }
    }
    if !issues.is_empty() {
        return Err(issues);
    }

    let tasks = match root.get("tasks") {
        Some(Value::Seq(items)) => items
            .iter()
            .map(|t| ChangeTask {
                text: t
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                done: matches!(t.get("done"), Some(Value::Bool(true))),
            })
            .collect(),
        _ => Vec::new(),
    };
    let description = root
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    Ok(Change { description, tasks })
}

/// The status of an active change, as the API names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveStatus {
    Invalid,
    InProgress,
    NotStarted,
    Ready,
}

impl ActiveStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ActiveStatus::Invalid => "invalid",
            ActiveStatus::InProgress => "in-progress",
            ActiveStatus::NotStarted => "not-started",
            ActiveStatus::Ready => "ready",
        }
    }
}

/// The status of an active change from its check: Invalid, Ready to archive, Not started, else In progress.
pub fn change_status(result: &ChangeCheck) -> ActiveStatus {
    let Ok(change) = result else {
        return ActiveStatus::Invalid;
    };
    let total = change.tasks.len();
    let done = change.tasks.iter().filter(|t| t.done).count();
    if total > 0 && done == total {
        ActiveStatus::Ready
    } else if done == 0 {
        ActiveStatus::NotStarted
    } else {
        ActiveStatus::InProgress
    }
}

/// The start line of the node `segments` names in the document: a key's, a list item's; with `map`, the map's at the
/// path.
fn start_of(doc: &Doc<'_>, segments: &[Segment], map: bool) -> Option<usize> {
    let root = doc.root.as_ref()?;
    let mut node = root;
    let mut at = root.start;
    for seg in segments {
        match (seg, &node.kind) {
            (Segment::Key(s), NodeKind::Map(entries)) => {
                let (k, v) = entries.iter().find(|(k, _)| escaped(&node_key(k)) == *s)?;
                at = k.start;
                node = v;
            }
            (Segment::Index(i), NodeKind::Seq(items)) => {
                let item = items.get(*i)?;
                at = item.start;
                node = item;
            }
            _ => return None,
        }
    }
    if map {
        return node.is_map().then(|| doc.line_of(node.start));
    }
    Some(doc.line_of(at))
}

/// One issue of a `change.yaml`, with the 1-based line it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextError {
    pub text: String,
    pub line: Option<usize>,
}

/// The issues of `check_change_text(text)`, each with the 1-based line of the YAML node its path names, `None` when
/// it names none: an invalid YAML on its error's line, `<path>.<key>: is required` on the map at `<path>` (the root's
/// first line for a root key).
pub fn change_text_errors(text: &str) -> Vec<TextError> {
    let doc = Doc::parse(text);
    let Err(issues) = check_doc(&doc) else {
        return Vec::new();
    };
    issues
        .into_iter()
        .map(|issue| {
            if issue.starts_with("invalid YAML") {
                return TextError {
                    line: doc.error().map(|e| e.line),
                    text: issue,
                };
            }
            let Some(colon) = issue.find(": ") else {
                return TextError {
                    text: issue,
                    line: None,
                };
            };
            let segments = path_segments(&issue[..colon]);
            let line = if &issue[colon + 2..] == "is required" {
                start_of(&doc, &segments[..segments.len().saturating_sub(1)], true)
            } else {
                start_of(&doc, &segments, false)
            };
            TextError { text: issue, line }
        })
        .collect()
}

/// One edit of a `change.yaml` text; tasks are named by their 0-based position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeEdit {
    Done {
        index: i64,
        done: bool,
    },
    Text {
        index: i64,
        text: String,
    },
    Description {
        text: String,
    },
    Add {
        index: i64,
        text: String,
        done: bool,
    },
    Move {
        from: i64,
        to: i64,
    },
    Remove {
        index: i64,
    },
}

/// The reasons `edited_change_text` refuses an edit.
pub mod refusal {
    pub const POSITION: &str = "no task at that position";
    pub const EMPTY: &str = "text is empty";
    pub const ONE_LINE: &str = "description must be one line";
    pub const LAST_TASK: &str = "a change keeps at least one task";
    pub const CHECK: &str = "change.yaml does not pass the check";
    pub const ALL: [&str; 5] = [POSITION, EMPTY, ONE_LINE, LAST_TASK, CHECK];
}

/// Whether a line holds only white space.
fn blank(line: &str) -> bool {
    line.chars().all(char::is_whitespace)
}

/// A task's text without the blank lines at its start and end.
fn task_text(text: &str) -> String {
    let mut lines: Vec<&str> = text.split('\n').collect();
    while lines.first().is_some_and(|l| blank(l)) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| blank(l)) {
        lines.pop();
    }
    lines.join("\n")
}

/// Whether `text`'s first line break is `\r\n`.
fn crlf(text: &str) -> bool {
    matches!(text.find('\n'), Some(at) if at > 0 && text.as_bytes()[at - 1] == b'\r')
}

/// Sets the value of `key` in `map` to the one-line or multi-line `value`, writing an existing scalar in its style.
fn set_text(map: &Mapping, key: &str, value: &str, flow: bool) {
    let one_line = !value.contains(['\n', '\r']);
    if one_line && let Some(YamlNode::Scalar(s)) = map.get(key) {
        let raw = s.value();
        if s.is_block() {
            let style = if raw.starts_with('|') {
                ScalarStyle::Literal
            } else {
                ScalarStyle::Folded
            };
            map.set(key, ScalarValue::with_style(value, style));
        } else if raw.starts_with('\'') {
            s.set_value(&format!("'{}'", value.replace('\'', "''")));
        } else if raw.starts_with('"') {
            s.set_value(&json_string(value));
        } else {
            s.set_value(&quoted_unless_plain(value, flow));
        }
        return;
    }
    map.set(key, value);
    if one_line && let Some(YamlNode::Scalar(s)) = map.get(key) {
        s.set_value(&quoted_unless_plain(value, flow));
    }
}

/// `text` with one edit applied, or the reason it is refused. The edit changes the nodes it names and keeps every
/// other byte as written; a move or a remove in a block list moves or removes the item's lines with the comments
/// directly above it. An edit that changes no value returns the source text. The source and the result must pass
/// the check.
pub fn edited_change_text(text: &str, edit: &ChangeEdit) -> Result<String, &'static str> {
    let change = check_change_text(text).map_err(|_| refusal::CHECK)?;
    edited_checked(text, &change, edit).map(|(edited, _)| edited)
}

/// `text`, whose check gave `change`, with one edit applied (see `edited_change_text`), and the check of the result.
pub fn edited_checked(
    text: &str,
    change: &Change,
    edit: &ChangeEdit,
) -> Result<(String, Change), &'static str> {
    use refusal::*;
    let unchanged = || Ok((text.to_string(), change.clone()));
    let file = YamlFile::from_str(text).map_err(|_| CHECK)?;
    let doc = file.document().ok_or(CHECK)?;
    let root = doc.as_mapping().ok_or(CHECK)?;
    let seq = root.get_sequence("tasks").ok_or(CHECK)?;
    let n = seq.len() as i64;
    let valid = |i: i64, end: i64| i >= 0 && i < end;
    let task = |i: i64| {
        seq.get(i as usize)
            .and_then(|node| node.as_mapping().cloned())
    };
    let lb = if crlf(text) { "\r\n" } else { "\n" };

    let printed = match edit {
        ChangeEdit::Done { index, done } => {
            if !valid(*index, n) {
                return Err(POSITION);
            }
            let t = task(*index).ok_or(CHECK)?;
            let current = t.get("done");
            if *done {
                match current {
                    Some(YamlNode::Scalar(s)) if s.as_bool() == Some(true) => {
                        return unchanged();
                    }
                    Some(YamlNode::Scalar(s)) => s.set_value("true"),
                    _ => t.set("done", true),
                }
            } else {
                if current.is_none() {
                    return unchanged();
                }
                t.remove("done");
            }
            file.to_string()
        }
        ChangeEdit::Text {
            index,
            text: wanted,
        } => {
            if !valid(*index, n) {
                return Err(POSITION);
            }
            let value = task_text(wanted);
            if value.trim().is_empty() {
                return Err(EMPTY);
            }
            let t = task(*index).ok_or(CHECK)?;
            let current = change.tasks.get(*index as usize).map(|x| x.text.as_str());
            if current == Some(value.as_str()) {
                return unchanged();
            }
            set_text(&t, "text", &value, seq.is_flow_style() || t.is_flow_style());
            file.to_string()
        }
        ChangeEdit::Description { text: wanted } => {
            if wanted.contains(['\r', '\n']) {
                return Err(ONE_LINE);
            }
            if wanted.trim().is_empty() {
                return Err(EMPTY);
            }
            if change.description == *wanted {
                return unchanged();
            }
            set_text(&root, "description", wanted, root.is_flow_style());
            file.to_string()
        }
        ChangeEdit::Add {
            index,
            text: wanted,
            done,
        } => {
            if !valid(*index, n + 1) {
                return Err(POSITION);
            }
            let value = task_text(wanted);
            if value.trim().is_empty() {
                return Err(EMPTY);
            }
            let flow = seq.is_flow_style();
            let item = if flow {
                Mapping::new_flow()
            } else {
                Mapping::new()
            };
            item.set("text", value.as_str());
            if *done {
                item.set("done", true);
            }
            seq.insert(*index as usize, &item);
            if !value.contains(['\n', '\r']) {
                let added = task(*index).ok_or(CHECK)?;
                if let Some(YamlNode::Scalar(s)) = added.get("text") {
                    s.set_value(&quoted_unless_plain(&value, flow));
                }
            }
            file.to_string()
        }
        ChangeEdit::Move { from, to } => {
            if !valid(*from, n) || !valid(*to, n) {
                return Err(POSITION);
            }
            if from == to {
                return unchanged();
            }
            let (from, to) = (*from as usize, *to as usize);
            if seq.is_flow_style() {
                let item = seq.get(from).ok_or(CHECK)?;
                if from < to {
                    seq.insert(to + 1, &item);
                    seq.remove(from);
                } else {
                    seq.insert(to, &item);
                    seq.remove(from + 1);
                }
                file.to_string()
            } else {
                let comments = comment_ranges(&file);
                moved(text, &seq, &comments, from, to, lb).ok_or(CHECK)?
            }
        }
        ChangeEdit::Remove { index } => {
            if !valid(*index, n) {
                return Err(POSITION);
            }
            if n == 1 {
                return Err(LAST_TASK);
            }
            let index = *index as usize;
            if seq.is_flow_style() {
                seq.remove(index);
                file.to_string()
            } else {
                let comments = comment_ranges(&file);
                removed(text, &seq, &comments, index).ok_or(CHECK)?
            }
        }
    };
    if printed == text {
        return unchanged();
    }
    let checked = check_change_text(&printed).map_err(|_| CHECK)?;
    Ok((printed, checked))
}

#[cfg(test)]
mod tests;

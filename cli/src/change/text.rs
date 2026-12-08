//! The text of a `change.yaml`: its check, the lines of its issues, the status of a change, and the edits
//! `theway task done` makes to it. No file system access.

use std::str::FromStr;
use yaml_edit::{YamlFile, YamlNode};

use crate::text::{Segment, escaped, path_segments};
use crate::yaml::text::{Doc, Node, NodeKind, Value, key_text};

pub const CHANGE_VERSION: &str = "theway.change/v1beta1";

pub const ROOT_KEYS: [&str; 3] = ["version", "description", "tasks"];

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
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "only the tests use it since the dashboard stopped reading changes"
    )
)]
pub enum ActiveStatus {
    Invalid,
    InProgress,
    NotStarted,
    Ready,
}

impl ActiveStatus {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "only the tests use it since the dashboard stopped reading changes"
        )
    )]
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
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "only the tests use it since the dashboard stopped reading changes"
    )
)]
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
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "only the tests use it since the dashboard stopped reading changes"
    )
)]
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
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "only the tests use it since the dashboard stopped reading changes"
    )
)]
pub struct TextError {
    pub text: String,
    pub line: Option<usize>,
}

/// The issues of `check_change_text(text)`, each with the 1-based line of the YAML node its path names, `None` when
/// it names none: an invalid YAML on its error's line, `<path>.<key>: is required` on the map at `<path>` (the root's
/// first line for a root key).
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "only the tests use it since the dashboard stopped reading changes"
    )
)]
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
    Done { index: i64, done: bool },
}

/// The reasons `edited_checked` refuses an edit.
pub mod refusal {
    pub const POSITION: &str = "no task at that position";
    pub const CHECK: &str = "change.yaml does not pass the check";
}

/// `text`, whose check gave `change`, with one edit applied, and the check of the result. The edit changes the node
/// it names and keeps every other byte as written; an edit that changes no value returns the source text. The result
/// must pass the check.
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

    let ChangeEdit::Done { index, done } = *edit;
    if index < 0 || index >= n {
        return Err(POSITION);
    }
    let t = seq
        .get(index as usize)
        .and_then(|node| node.as_mapping().cloned())
        .ok_or(CHECK)?;
    let current = t.get("done");
    if done {
        match current {
            Some(YamlNode::Scalar(s)) if s.as_bool() == Some(true) => return unchanged(),
            Some(YamlNode::Scalar(s)) => s.set_value("true"),
            _ => t.set("done", true),
        }
    } else {
        if current.is_none() {
            return unchanged();
        }
        t.remove("done");
    }
    let printed = file.to_string();
    if printed == text {
        return unchanged();
    }
    let checked = check_change_text(&printed).map_err(|_| CHECK)?;
    Ok((printed, checked))
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

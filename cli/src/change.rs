//! A change's `change.yaml`: its description and ordered tasks, validated on every read; `theway change` and
//! `theway task done`.

pub mod names;
pub mod text;

use regex::Regex;
use serde_json::json;
use std::sync::LazyLock;

use crate::change::names::CHANGE_FILE;
use crate::change::text::{ChangeCheck, ChangeEdit, check_change_text, edited_checked};
use crate::error::CliError;
use crate::ids::{ChangeId, ProjectKey, parse_change_id};
use crate::io::{Env, shown};
use crate::output::{print, warning};
use crate::project::project_key;
use crate::store::files::file_store;
use crate::store::{ChangeRef, ChangeStore, FileRead, WriteResult};
use crate::text::escaped;

static TASK_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[1-9][0-9]*$").expect("TASK_NUMBER"));

/// The path of a change's file relative to its project folder, as error lines name it.
fn change_rel(id: &ChangeId) -> String {
    format!("changes/{id}/{CHANGE_FILE}")
}

/// The check of a `change.yaml` read through the store: `not found` when it is `None`.
pub fn check_read(read: Option<&FileRead>) -> ChangeCheck {
    match read {
        None => Err(vec!["not found".to_string()]),
        Some(r) => check_change_text(&String::from_utf8_lossy(&r.bytes)),
    }
}

/// The error lines of `issues` for the change `id`: `changes/<id>/change.yaml: <issue>`.
pub fn issue_lines(id: &ChangeId, issues: &[String]) -> Vec<String> {
    issues
        .iter()
        .map(|issue| format!("{}: {issue}", change_rel(id)))
        .collect()
}

/// What ticking tasks decided: the text to write against the version it was read at, `None` when every task named
/// is done already, and the counts after.
#[derive(Debug, PartialEq, Eq)]
pub struct Ticks {
    pub write: Option<(String, String)>,
    pub done: usize,
    pub total: usize,
}

/// Decides how to set `done: true` on the tasks numbered `numbers` (from 1) of the change `id`, whose `change.yaml`
/// is `read`, one task after the other: the last text, or the error lines of a file that is absent or invalid, an
/// argument that is not a task number or names no task, or an edit that is refused.
pub fn plan_ticks(
    id: &ChangeId,
    read: Option<&FileRead>,
    numbers: &[String],
) -> Result<Ticks, Vec<String>> {
    let Some(read) = read else {
        return Err(issue_lines(id, &["not found".to_string()]));
    };
    let change = check_read(Some(read)).map_err(|issues| issue_lines(id, &issues))?;
    let total = change.tasks.len();
    let mut errors = Vec::new();
    for n in numbers {
        if !TASK_NUMBER.is_match(n) {
            errors.push(format!(
                "{}: task {}: not a task number",
                change_rel(id),
                escaped(n)
            ));
        } else if n.parse::<usize>().map_or(true, |v| v > total) {
            errors.push(format!(
                "{}: task {n}: no such task (1 to {total})",
                change_rel(id)
            ));
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let mut todo: Vec<usize> = Vec::new();
    for n in numbers.iter().filter_map(|n| n.parse::<usize>().ok()) {
        if !todo.contains(&n) && !change.tasks[n - 1].done {
            todo.push(n);
        }
    }
    let mut write = None;
    if !todo.is_empty() {
        let mut text = String::from_utf8_lossy(&read.bytes).into_owned();
        let mut checked = change.clone();
        for n in &todo {
            let edit = ChangeEdit::Done {
                index: *n as i64 - 1,
                done: true,
            };
            (text, checked) = edited_checked(&text, &checked, &edit)
                .map_err(|reason| vec![format!("{}: {reason}", change_rel(id))])?;
        }
        write = Some((text, read.version.clone()));
    }
    let done = change
        .tasks
        .iter()
        .enumerate()
        .filter(|(i, t)| t.done || todo.contains(&(i + 1)))
        .count();
    Ok(Ticks { write, done, total })
}

/// Writes the text `ticks` decided once, keeping the file's mode, against the version it was read at; the error line
/// of a file that changed since it was read or cannot be written.
pub fn apply_ticks(
    store: &dyn ChangeStore,
    key: &ProjectKey,
    id: &ChangeId,
    ticks: &Ticks,
) -> Result<(), Vec<String>> {
    let Some((text, base)) = &ticks.write else {
        return Ok(());
    };
    match store.write_file(key, id, CHANGE_FILE, text.as_bytes(), Some(base)) {
        Ok(WriteResult::Conflict(_) | WriteResult::Exists(_)) => Err(vec![format!(
            "{}: changed on disk while ticking; run the command again",
            change_rel(id)
        )]),
        Ok(_) => Ok(()),
        Err(e) => Err(vec![format!("{}: cannot write: {e}", change_rel(id))]),
    }
}

/// Ticks the tasks numbered `numbers` of the active change `id`: one read, the plan, then one write. Returns the
/// error lines, or the counts after.
fn tick_tasks(
    store: &dyn ChangeStore,
    key: &ProjectKey,
    id: &ChangeId,
    numbers: &[String],
) -> Result<(usize, usize), Vec<String>> {
    let read = store.read_file(key, &ChangeRef::Active(id.clone()), CHANGE_FILE);
    let ticks = plan_ticks(id, read.as_ref(), numbers)?;
    apply_ticks(store, key, id, &ticks)?;
    Ok((ticks.done, ticks.total))
}

/// `theway change <change-id> [--project <key>]`: validates `change.yaml` and prints the change as JSON.
pub fn cmd_change(env: &Env, change_id: &str, over: Option<&str>) -> Result<(), CliError> {
    let key = project_key(env, over, &mut warning)?;
    let change_id = &parse_change_id(change_id)?;
    let store = file_store(&env.home);
    let change = ChangeRef::Active(change_id.clone());
    let c = check_read(store.read_file(&key, &change, CHANGE_FILE).as_ref()).map_err(|issues| {
        CliError::Lines {
            errors: issue_lines(change_id, &issues),
            details: Vec::new(),
        }
    })?;
    let dir = store.dir_of(&key, &change)?;
    let tasks: Vec<serde_json::Value> = c
        .tasks
        .iter()
        .enumerate()
        .map(|(i, t)| json!({ "n": i + 1, "text": t.text, "done": t.done }))
        .collect();
    let doc = json!({ "id": change_id, "dir": shown(&dir), "description": c.description, "tasks": tasks });
    print(&format!(
        "{}\n",
        serde_json::to_string_pretty(&doc).unwrap_or_default()
    ));
    Ok(())
}

/// `theway task done <change-id> <n>... [--project <key>]`: ticks the tasks numbered `<n>`.
pub fn cmd_task_done(
    env: &Env,
    change_id: &str,
    numbers: &[String],
    over: Option<&str>,
) -> Result<(), CliError> {
    let key = project_key(env, over, &mut warning)?;
    let change_id = &parse_change_id(change_id)?;
    let (done, total) =
        tick_tasks(&file_store(&env.home), &key, change_id, numbers).map_err(|errors| {
            CliError::Lines {
                errors,
                details: Vec::new(),
            }
        })?;
    print(&format!("{done}/{total} tasks done\n"));
    Ok(())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

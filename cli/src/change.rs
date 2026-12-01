//! A change's `change.yaml`: its description and ordered tasks, validated on every read; `theway change` and
//! `theway task done`.

use regex::Regex;
use serde_json::json;
use std::sync::LazyLock;

use crate::change_text::{
    CHANGE_FILE, ChangeCheck, ChangeEdit, check_change_text, edited_change_text,
};
use crate::io::{shown, theway_home};
use crate::output::{error, print};
use crate::path::invalid_change_id;
use crate::project::project_key_or_exit;
use crate::store::files::file_store;
use crate::store::{ChangeRef, ChangeStore, FileRead, WriteResult};
use crate::text::escaped;

static TASK_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[1-9][0-9]*$").expect("TASK_NUMBER"));

/// The path of a change's file relative to its project folder, as error lines name it.
fn change_rel(id: &str) -> String {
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
pub fn issue_lines(id: &str, issues: &[String]) -> Vec<String> {
    issues
        .iter()
        .map(|issue| format!("{}: {issue}", change_rel(id)))
        .collect()
}

/// Sets `done: true` on the tasks numbered `numbers` (from 1) of the active change `id`, one task after the other,
/// and writes the last text once, keeping the file's mode, against the version it read; writes nothing when the file
/// is invalid, an argument is not a task number or names no task, an edit is refused, the file changed since it was
/// read, or it cannot be written. Returns the error lines, or the counts after.
fn tick_tasks(
    store: &dyn ChangeStore,
    key: &str,
    id: &str,
    numbers: &[String],
) -> Result<(usize, usize), Vec<String>> {
    let Some(read) = store.read_file(key, &ChangeRef::Active(id.to_string()), CHANGE_FILE) else {
        return Err(issue_lines(id, &["not found".to_string()]));
    };
    let change = check_read(Some(&read)).map_err(|issues| issue_lines(id, &issues))?;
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
    if !todo.is_empty() {
        let mut text = String::from_utf8_lossy(&read.bytes).into_owned();
        for n in &todo {
            match edited_change_text(
                &text,
                &ChangeEdit::Done {
                    index: *n as i64 - 1,
                    done: true,
                },
            ) {
                Ok(t) => text = t,
                Err(reason) => return Err(vec![format!("{}: {reason}", change_rel(id))]),
            }
        }
        match store.write_file(key, id, CHANGE_FILE, text.as_bytes(), &read.version) {
            Ok(WriteResult::Conflict(_)) => {
                return Err(vec![format!(
                    "{}: changed on disk while ticking; run the command again",
                    change_rel(id)
                )]);
            }
            Ok(_) => {}
            Err(e) => return Err(vec![format!("{}: cannot write: {e}", change_rel(id))]),
        }
    }
    let done = change
        .tasks
        .iter()
        .enumerate()
        .filter(|(i, t)| t.done || todo.contains(&(i + 1)))
        .count();
    Ok((done, total))
}

/// `theway change <change-id> [--project <key>]`: validates `change.yaml` and prints the change as JSON.
pub fn cmd_change(change_id: &str, over: Option<&str>) -> i32 {
    let key = match project_key_or_exit(over) {
        Ok(k) => k,
        Err(code) => return code,
    };
    if let Some(invalid) = invalid_change_id(change_id) {
        return error(&invalid);
    }
    let store = file_store(&theway_home());
    let change = ChangeRef::Active(change_id.to_string());
    let c = match check_read(store.read_file(&key, &change, CHANGE_FILE).as_ref()) {
        Ok(c) => c,
        Err(issues) => {
            for line in issue_lines(change_id, &issues) {
                error(&line);
            }
            return 1;
        }
    };
    let dir = match store.dir_of(&key, &change) {
        Ok(d) => d,
        Err(e) => return error(&e.to_string()),
    };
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
    0
}

/// `theway task done <change-id> <n>... [--project <key>]`: ticks the tasks numbered `<n>`.
pub fn cmd_task_done(change_id: &str, numbers: &[String], over: Option<&str>) -> i32 {
    let key = match project_key_or_exit(over) {
        Ok(k) => k,
        Err(code) => return code,
    };
    if let Some(invalid) = invalid_change_id(change_id) {
        return error(&invalid);
    }
    match tick_tasks(&file_store(&theway_home()), &key, change_id, numbers) {
        Err(lines) => {
            for line in lines {
                error(&line);
            }
            1
        }
        Ok((done, total)) => {
            print(&format!("{done}/{total} tasks done\n"));
            0
        }
    }
}

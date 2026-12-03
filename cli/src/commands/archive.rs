//! `theway archive`: moves a change to `changes/archive/<date>-<change-id>`.

use crate::change::names::CHANGE_FILE;
use crate::change::{check_read, issue_lines};
use crate::error::CliError;
use crate::ids::{ChangeId, ProjectKey, parse_change_id};
use crate::io::{Env, shown};
use crate::output::{detail, print, warning};
use crate::project::project_key;
use crate::store::files::file_store;
use crate::store::{ChangeRef, ChangeStore, FileRead};

/// Today's date in the local time zone, `YYYY-MM-DD`.
fn local_date() -> String {
    jiff::ZonedDateTime::now().date().to_string()
}

/// What the archive of a change decides on, read once.
#[derive(Debug)]
pub struct Resolved {
    pub id: ChangeId,
    /// The date the archive is named after, `YYYY-MM-DD`.
    pub date: String,
    /// The change's folder and the archive folder it moves to, as the messages name them.
    pub source: String,
    pub target: String,
    /// Whether the change is active.
    pub active: bool,
    /// Whether anything is at the archive folder already.
    pub taken: bool,
    /// The change's `change.yaml`, `None` when it is absent or cannot be read.
    pub change: Option<FileRead>,
}

/// Reads what the archive of the change `id` on `date` decides on: the active IDs, once, then, for an active change,
/// whether anything is at its archive folder and its `change.yaml`. A `changes/` folder that cannot be read is that
/// error, naming the folder and the OS reason.
pub fn resolve(
    store: &impl ChangeStore,
    key: &ProjectKey,
    id: &ChangeId,
    date: String,
) -> Result<Resolved, CliError> {
    let change = ChangeRef::Active(id.clone());
    let reference = store.archive_ref(id, &date);
    let dir = |c: &ChangeRef| store.dir_of(key, c).map(|d| shown(&d)).unwrap_or_default();
    let source = dir(&change);
    let target = dir(&ChangeRef::Archived(reference.clone()));
    let ids = store.active_ids(key)?;
    let active = ids.contains(id);
    let (taken, read) = if active {
        let read = store
            .listing(key, id, &ids)
            .and_then(|l| store.read_in(&l, CHANGE_FILE));
        (store.archive_taken(key, &reference), read)
    } else {
        (false, None)
    };
    Ok(Resolved {
        id: id.clone(),
        date,
        source,
        target,
        active,
        taken,
        change: read,
    })
}

/// A line `cmd_archive` prints on stderr before it moves the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// `theway: warning: <line>`.
    Warning(String),
    /// A line that belongs to the warning before it.
    Detail(String),
}

/// The move `plan` decided: the change, the date its archive is named after, the archive folder, and the `--force`
/// lines to print first.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: ChangeId,
    pub date: String,
    pub target: String,
    pub notes: Vec<Note>,
}

/// Decides the archive: refuses a change that is not active (`<folder> not found`), an archive folder that is taken,
/// an invalid `change.yaml` or open tasks; with `force`, the last two become warnings.
pub fn plan(input: &Resolved, force: bool) -> Result<Plan, CliError> {
    let id = &input.id;
    if !input.active {
        return Err(CliError::Message(format!("{} not found", input.source)));
    }
    if input.taken {
        return Err(CliError::Refused(format!(
            "{} already exists — not archiving.",
            input.target
        )));
    }
    let mut notes = Vec::new();
    match check_read(input.change.as_ref()) {
        Err(_) if force => notes.push(Note::Warning(
            "archiving with an invalid change.yaml (--force)".to_string(),
        )),
        Err(issues) => {
            let mut details = issue_lines(id, &issues);
            details.push("Fix it, or re-run with --force.".to_string());
            return Err(CliError::Lines {
                errors: vec![format!("{id} has an invalid change.yaml — not archiving.")],
                details,
            });
        }
        Ok(c) => {
            let open: Vec<String> = c
                .tasks
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.done)
                .map(|(i, t)| {
                    format!(
                        "{}. {}",
                        i + 1,
                        t.text.split('\n').next().unwrap_or_default()
                    )
                })
                .collect();
            if !open.is_empty() && force {
                notes.push(Note::Warning(
                    "archiving with open tasks (--force):".to_string(),
                ));
                notes.extend(open.into_iter().map(Note::Detail));
            } else if !open.is_empty() {
                let mut details = open;
                details
                    .push("Tick them with theway task done, or re-run with --force.".to_string());
                return Err(CliError::Lines {
                    errors: vec![format!("{id} has open tasks — not archiving.")],
                    details,
                });
            }
        }
    }
    Ok(Plan {
        id: id.clone(),
        date: input.date.clone(),
        target: input.target.clone(),
        notes,
    })
}

/// Moves the change as `plan` decided; a failure is `cannot move: <error>`.
pub fn apply(store: &impl ChangeStore, key: &ProjectKey, plan: &Plan) -> Result<(), CliError> {
    store
        .archive(key, &plan.id, &plan.date)
        .map(drop)
        .map_err(|e| CliError::Message(format!("cannot move: {e}")))
}

/// `theway archive <change-id> [--project <key>] [--force]`: moves a change to
/// `changes/archive/<date>-<change-id>`.
pub fn cmd_archive(
    env: &Env,
    change_id: &str,
    over: Option<&str>,
    force: bool,
) -> Result<(), CliError> {
    let key = project_key(env, over, &mut warning)?;
    let change_id = &parse_change_id(change_id)?;
    let store = file_store(&env.home);
    let input = resolve(&store, &key, change_id, local_date())?;
    let plan = plan(&input, force)?;
    for note in &plan.notes {
        match note {
            Note::Warning(line) => warning(line),
            Note::Detail(line) => detail(line),
        }
    }
    apply(&store, &key, &plan)?;
    print(&format!("Archived: {}\n", plan.target));
    Ok(())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

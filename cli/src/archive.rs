//! `theway archive`: moves a change to `changes/archive/<date>-<change-id>`.

use crate::change::{check_read, issue_lines};
use crate::change_names::CHANGE_FILE;
use crate::error::CliError;
use crate::ids::{ChangeId, ProjectKey, parse_change_id};
use crate::io::{Env, shown};
use crate::output::{detail, print, warning};
use crate::project::project_key;
use crate::store::files::file_store;
use crate::store::{ChangeRef, ChangeStore, StoreCode};

/// Today's date in the local time zone, `YYYY-MM-DD`.
fn local_date() -> String {
    jiff::ZonedDateTime::now().date().to_string()
}

/// Refuses a change that is not active with `<folder> not found`; a `changes/` folder that cannot be read is that
/// error instead, naming the folder and the OS reason.
fn check_active(
    store: &impl ChangeStore,
    key: &ProjectKey,
    change_id: &ChangeId,
) -> Result<(), CliError> {
    if store.active_ids(key)?.contains(change_id) {
        return Ok(());
    }
    let dir = store
        .dir_of(key, &ChangeRef::Active(change_id.clone()))
        .map(|d| shown(&d))
        .unwrap_or_default();
    Err(CliError::Message(format!("{dir} not found")))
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
    let change = ChangeRef::Active(change_id.clone());
    let date = local_date();
    let target = ChangeRef::Archived(store.archive_ref(change_id, &date));
    let dir = |c: &ChangeRef| store.dir_of(&key, c).map(|d| shown(&d)).unwrap_or_default();
    let taken = || CliError::Refused(format!("{} already exists — not archiving.", dir(&target)));
    check_active(&store, &key, change_id)?;
    if store.exists(&key, &target) {
        return Err(taken());
    }

    match check_read(store.read_file(&key, &change, CHANGE_FILE).as_ref()) {
        Err(issues) => {
            if force {
                warning("archiving with an invalid change.yaml (--force)");
            } else {
                let mut details = issue_lines(change_id, &issues);
                details.push("Fix it, or re-run with --force.".to_string());
                return Err(CliError::Lines {
                    errors: vec![format!(
                        "{change_id} has an invalid change.yaml — not archiving."
                    )],
                    details,
                });
            }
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
            if !open.is_empty() {
                if force {
                    warning("archiving with open tasks (--force):");
                    for line in &open {
                        detail(line);
                    }
                } else {
                    let mut details = open;
                    details.push(
                        "Tick them with theway task done, or re-run with --force.".to_string(),
                    );
                    return Err(CliError::Lines {
                        errors: vec![format!("{change_id} has open tasks — not archiving.")],
                        details,
                    });
                }
            }
        }
    }

    match store.archive(&key, change_id, &date) {
        Ok(reference) => {
            print(&format!(
                "Archived: {}\n",
                dir(&ChangeRef::Archived(reference))
            ));
            Ok(())
        }
        Err(e) if e.code() == Some(StoreCode::Exists) => Err(taken()),
        Err(e) => Err(CliError::Message(format!("cannot move: {e}"))),
    }
}

#[cfg(test)]
mod tests;

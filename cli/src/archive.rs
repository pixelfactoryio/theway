//! `theway archive`: moves a change to `changes/archive/<date>-<change-id>`.

use crate::change::{check_read, issue_lines};
use crate::change_text::CHANGE_FILE;
use crate::io::{shown, theway_home};
use crate::output::{detail, error, print, warning};
use crate::path::invalid_change_id;
use crate::project::project_key_or_exit;
use crate::store::files::file_store;
use crate::store::{ChangeRef, ChangeStore, StoreCode};

/// Today's date in the local time zone, `YYYY-MM-DD`.
fn local_date() -> String {
    jiff::ZonedDateTime::now().date().to_string()
}

/// `theway archive <change-id> [--project <key>] [--force]`: moves a change to
/// `changes/archive/<date>-<change-id>`.
pub fn cmd_archive(change_id: &str, over: Option<&str>, force: bool) -> i32 {
    let key = match project_key_or_exit(over) {
        Ok(k) => k,
        Err(code) => return code,
    };
    if let Some(invalid) = invalid_change_id(change_id) {
        return error(&invalid);
    }
    let store = file_store(&theway_home());
    let change = ChangeRef::Active(change_id.to_string());
    let date = local_date();
    let target = ChangeRef::Archived(store.archive_ref(&key, change_id, &date));
    let dir = |c: &ChangeRef| store.dir_of(&key, c).map(|d| shown(&d)).unwrap_or_default();
    let taken = || format!("{} already exists — not archiving.", dir(&target));
    if !store.exists(&key, &change) {
        return error(&format!("{} not found", dir(&change)));
    }
    if store.exists(&key, &target) {
        return error(&taken());
    }

    match check_read(store.read_file(&key, &change, CHANGE_FILE).as_ref()) {
        Err(issues) => {
            if force {
                warning("archiving with an invalid change.yaml (--force)");
            } else {
                error(&format!(
                    "{change_id} has an invalid change.yaml — not archiving."
                ));
                for line in issue_lines(change_id, &issues) {
                    detail(&line);
                }
                detail("Fix it, or re-run with --force.");
                return 1;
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
                    error(&format!("{change_id} has open tasks — not archiving."));
                    for line in &open {
                        detail(line);
                    }
                    detail("Tick them with theway task done, or re-run with --force.");
                    return 1;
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
            0
        }
        Err(e) if e.code() == Some(StoreCode::Exists) => error(&taken()),
        Err(e) => error(&format!("cannot move: {e}")),
    }
}

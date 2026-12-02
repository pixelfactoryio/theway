//! `theway list`: the active and archived changes of the project.

use crate::change::check_read;
use crate::change_names::CHANGE_FILE;
use crate::error::CliError;
use crate::io::Env;
use crate::output::{print, warning};
use crate::project::project_key;
use crate::store::ChangeStore;
use crate::store::files::file_store;

/// `theway list [--project <key>]`: the active and archived changes of the project; `changes/` listed once by
/// `active_ids` and each change folder once.
pub fn cmd_list(env: &Env, over: Option<&str>) -> Result<(), CliError> {
    let key = project_key(env, over, &mut warning)?;
    let store = file_store(&env.home);
    for folder in store.skipped(&key) {
        warning(&format!("{folder} is not a valid change id; skipped"));
    }
    let mut text = format!("theway changes — {key}\n\nActive changes\n\n");

    let active = store.active_ids(&key)?;
    for name in &active {
        let listing = store.listing(&key, name, &active);
        let files = listing.as_ref().map_or(0, |l| l.file_count);
        let read = listing.and_then(|l| store.read_in(&l, CHANGE_FILE));
        let state = match check_read(read.as_ref()) {
            Err(issues) => format!(
                "invalid: {}",
                issues.first().map(String::as_str).unwrap_or_default()
            ),
            Ok(c) => format!(
                "{}/{} tasks done",
                c.tasks.iter().filter(|t| t.done).count(),
                c.tasks.len()
            ),
        };
        text += &format!("  {:<20} {files} files   {state}\n", name.as_str());
    }
    if active.is_empty() {
        text += "  No active changes.\n";
    }
    text += "\n";

    let archived: Vec<String> = store
        .archived(&key)?
        .into_iter()
        .map(|e| e.reference)
        .collect();
    text += &format!("Archived changes ({})\n\n", archived.len());
    if archived.is_empty() {
        text += "  No archived changes.\n";
    } else {
        for name in &archived {
            text += &format!("  {name}\n");
        }
    }
    text += &format!(
        "\nSummary: {} active change(s), {} archived.\n",
        active.len(),
        archived.len()
    );
    print(&text);
    Ok(())
}

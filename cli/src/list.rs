//! `theway list`: the active and archived changes of the project.

use crate::change::check_read;
use crate::change_text::CHANGE_FILE;
use crate::io::theway_home;
use crate::output::print;
use crate::project::project_key_or_exit;
use crate::store::files::file_store;
use crate::store::{ChangeRef, ChangeStore};

/// `text` padded with spaces to `width` characters.
fn pad_end(text: &str, width: usize) -> String {
    let n = text.chars().count();
    if n >= width {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(width - n))
    }
}

/// `theway list [--project <key>]`: the active and archived changes of the project.
pub fn cmd_list(over: Option<&str>) -> i32 {
    let key = match project_key_or_exit(over) {
        Ok(k) => k,
        Err(code) => return code,
    };
    let store = file_store(&theway_home());
    let mut text = format!("theway changes — {key}\n\nActive changes\n\n");

    let active = store.active_ids(&key);
    for name in &active {
        let change = ChangeRef::Active(name.clone());
        let files = store.file_count(&key, &change);
        let state = match check_read(store.read_file(&key, &change, CHANGE_FILE).as_ref()) {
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
        text += &format!("  {} {files} files   {state}\n", pad_end(name, 20));
    }
    if active.is_empty() {
        text += "  No active changes.\n";
    }
    text += "\n";

    let archived: Vec<String> = store
        .archived(&key)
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
    0
}

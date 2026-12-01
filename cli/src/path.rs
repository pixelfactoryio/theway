//! Change IDs, and `theway path`.

use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

use crate::io::{HomeSource, pointer_path, read_pointer, resolve_home, resolve_path, shown};
use crate::output::{error, info, print, warning};
use crate::project::{project_dir, project_key_or_exit};
use crate::text::escaped;

static CHANGE_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").expect("CHANGE_ID"));

/// Why `v` is not a valid change id, `""` when it is one.
pub fn change_id_reason(v: &str) -> &'static str {
    if v.is_empty() {
        return "must not be empty";
    }
    if v.chars().count() > 200 {
        return "must be at most 200 characters";
    }
    if !CHANGE_ID.is_match(v) {
        return "must be lowercase letters and digits in words separated by single hyphens";
    }
    ""
}

/// The message `invalid change id '<id>': <reason>` when `id` is not a valid change id; `None` otherwise.
pub fn invalid_change_id(id: &str) -> Option<String> {
    let reason = change_id_reason(id);
    (!reason.is_empty()).then(|| format!("invalid change id '{}': {reason}", escaped(id)))
}

/// `theway path [<change-id>] [--project <key>] [--verbose]`: the data home, or a change folder of the project.
pub fn cmd_path(change_id: Option<&str>, over: Option<&str>, verbose: bool) -> i32 {
    // Without a change id only the home is printed: a given --project is validated, no key is derived.
    let mut key = None;
    if change_id.is_some() || over.is_some() {
        match project_key_or_exit(over) {
            Ok(k) => {
                if change_id.is_some() {
                    key = Some(k);
                }
            }
            Err(code) => return code,
        }
    }
    if let Some(id) = change_id
        && let Some(invalid) = invalid_change_id(id)
    {
        return error(&invalid);
    }

    let (home, source) = resolve_home();
    if verbose {
        info(&format!("home {} (from {})", shown(&home), source.as_str()));
    }
    if source == HomeSource::Env {
        let pointer = read_pointer();
        if !pointer.is_empty() {
            let named = resolve_path(Path::new(&pointer));
            if named != home {
                warning(&format!(
                    "THEWAY_HOME is {} (from env) but {} holds {} (from pointer); using {}",
                    shown(&home),
                    shown(&pointer_path()),
                    shown(&named),
                    shown(&home)
                ));
            }
        }
    }

    let out = match (change_id, key) {
        (Some(id), Some(k)) => project_dir(&home, &k).join("changes").join(id),
        _ => home,
    };
    print(&format!("{}\n", shown(&out)));
    0
}

//! `theway workflow`: one workflow, checked and resolved, as JSON.

use std::path::Path;

use crate::io::{invalid_name, theway_home};
use crate::language::{Scope, list_workflow_files, resolve_workflow_file, v1_line};
use crate::output::{error, print, warn_loud};
use crate::project::project_key_or_exit;
use crate::text::escaped;

/// The `--input <name>=<value>` options in order, or the line that refuses one: a value without `=`, an empty name,
/// or a name given twice.
fn parse_inputs(given: &[String]) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    for raw in given {
        let at = raw.find('=').unwrap_or(0);
        if at == 0 {
            return Err(format!("--input {}: must be <name>=<value>", escaped(raw)));
        }
        let name = &raw[..at];
        if out.iter().any(|(n, _)| n == name) {
            return Err(format!("--input {}: given twice", escaped(name)));
        }
        out.push((name.to_string(), raw[at + 1..].to_string()));
    }
    Ok(out)
}

/// `a`, `a and b`, `a, b and c`.
pub fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The home-relative path of a workflow file of the project `key`'s context: `workflows/<name>.yaml` for a global
/// row (whatever the key, `None` included), or `projects/<key>/workflows/<name>.yaml`.
pub fn marked_path(key: Option<&str>, name: &str, scope: Scope) -> String {
    match (scope, key) {
        (Scope::Project, Some(k)) => format!("projects/{k}/workflows/{name}.yaml"),
        _ => format!("workflows/{name}.yaml"),
    }
}

/// The name of the workflow a run without a name uses: the one `theway.workflow/v1beta1` file of the project and the
/// home (a project file hiding the global one) that sets `default: true`; or the lines that refuse: the v1 error of
/// each v1 file when none sets it and v1 files are left, else that none sets it, or that several do.
fn default_name(home: &Path, key: &str) -> Result<String, Vec<String>> {
    let listed = list_workflow_files(home, Some(key), &mut warn_loud, None);
    let marked: Vec<_> = listed.iter().filter(|w| w.default).collect();
    match marked.as_slice() {
        [] => {
            let v1: Vec<String> = listed
                .iter()
                .filter(|w| {
                    w.error.as_deref()
                        == Some(v1_line(&format!("workflows/{}.yaml", w.name)).as_str())
                })
                .filter_map(|w| w.error.clone())
                .collect();
            if !v1.is_empty() {
                return Err(v1);
            }
            Err(vec!["no workflow sets default: true".to_string()])
        }
        [one] => Ok(one.name.clone()),
        many => {
            let paths: Vec<String> = many
                .iter()
                .map(|w| marked_path(Some(key), &w.name, w.scope))
                .collect();
            Err(vec![format!("{} both set default: true", join_and(&paths))])
        }
    }
}

/// `theway workflow [<name>] [--project <key>] [--input <name>=<value>]… [--compact]`: one
/// `theway.workflow/v1beta1` workflow, checked and resolved, as JSON; the one that sets `default: true` when no name
/// is given. `--compact` prints it without its prompt text.
pub fn cmd_workflow(
    wanted: Option<&str>,
    over: Option<&str>,
    given: &[String],
    compact: bool,
) -> i32 {
    let key = match project_key_or_exit(over) {
        Ok(k) => k,
        Err(code) => return code,
    };
    if let Some(invalid) = invalid_name("workflow", wanted) {
        return error(&invalid);
    }
    let home = theway_home();
    let inputs = match parse_inputs(given) {
        Ok(i) => i,
        Err(e) => return error(&e),
    };
    let name = match wanted {
        Some(n) => n.to_string(),
        None => match default_name(&home, &key) {
            Ok(n) => n,
            Err(lines) => {
                for line in lines {
                    error(&line);
                }
                return 1;
            }
        },
    };
    match resolve_workflow_file(&home, Some(&key), &name, &inputs, None) {
        Err(lines) => {
            for line in lines {
                error(&line);
            }
            1
        }
        Ok(doc) => {
            let json = if compact {
                doc.compact_json()
            } else {
                doc.to_json()
            };
            print(&format!(
                "{}\n",
                serde_json::to_string_pretty(&json).unwrap_or_default()
            ));
            0
        }
    }
}

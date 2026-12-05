//! `theway workflow`: one workflow, checked and resolved, as JSON.

use indexmap::IndexMap;
use std::path::Path;

use crate::error::CliError;
use crate::ids::{ProjectKey, WorkflowName, parse_workflow_name};
use crate::io::{Env, shown};
use crate::language::{
    list_workflow_files, marked_path, resolve_workflow_file, resolve_workflow_ref,
};
use crate::output::{print, warn_loud, warning};
use crate::project::project_key;
use crate::text::{escaped, join_and};

/// The `--input <name>=<value>` options in order, or the error that refuses one: a value without `=`, an empty name,
/// or a name given twice.
fn parse_inputs(given: &[String]) -> Result<IndexMap<String, String>, CliError> {
    let mut out = IndexMap::new();
    for raw in given {
        let Some((name, value)) = raw.split_once('=').filter(|(name, _)| !name.is_empty()) else {
            return Err(CliError::Message(format!(
                "--input {}: must be <name>=<value>",
                escaped(raw)
            )));
        };
        if out.insert(name.to_string(), value.to_string()).is_some() {
            return Err(CliError::Message(format!(
                "--input {}: given twice",
                escaped(name)
            )));
        }
    }
    Ok(out)
}

/// The name of the workflow a run without a name uses: the one `theway.workflow/v1beta1` file of the project and the
/// home (a project file hiding the global one) that sets `default: true`; or the lines that refuse: the v1 error of
/// each v1 file when none sets it and v1 files are left, else that none sets it, or that several do.
fn default_name(home: &Path, key: &ProjectKey) -> Result<WorkflowName, Vec<String>> {
    let listed = list_workflow_files(home, Some(key), &mut warn_loud, None);
    let marked: Vec<_> = listed.iter().filter(|w| w.default).collect();
    match marked.as_slice() {
        [] => {
            let v1: Vec<String> = listed
                .iter()
                .filter(|w| w.v1)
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
/// is given. A name holding a `/` is a workflow of a repository by ref, `<owner>/<repo>/<path>.yaml@<ref>`.
/// `--compact` prints it without its prompt text. A warning names each lock entry that holds a folder the printed
/// workflow reads.
pub fn cmd_workflow(
    env: &Env,
    wanted: Option<&str>,
    over: Option<&str>,
    given: &[String],
    compact: bool,
) -> Result<(), CliError> {
    let key = project_key(env, over, &mut warning)?;
    let remote = wanted.filter(|w| w.contains('/'));
    let wanted = match remote {
        Some(_) => None,
        None => wanted.map(parse_workflow_name).transpose()?,
    };
    let home = &env.home;
    let inputs = parse_inputs(given)?;
    let lines = |errors: Vec<String>| CliError::Lines {
        errors,
        details: Vec::new(),
    };
    let resolved = match (remote, wanted) {
        (Some(written), _) => resolve_workflow_ref(home, written, &inputs),
        (None, Some(name)) => resolve_workflow_file(home, Some(&key), &name, &inputs, None),
        (None, None) => {
            let name = default_name(home, &key).map_err(lines)?;
            resolve_workflow_file(home, Some(&key), &name, &inputs, None)
        }
    };
    let doc = resolved.map_err(|e| lines(e.lines()))?;
    for (key, dir) in &doc.folders {
        warning(&format!("{key} is read from {}", shown(dir)));
    }
    let json = if compact {
        serde_json::to_string_pretty(&doc.compact())
    } else {
        serde_json::to_string_pretty(&doc)
    };
    print(&format!("{}\n", json.unwrap_or_default()));
    Ok(())
}

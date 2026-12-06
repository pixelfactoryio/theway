//! `theway workflow`: one workflow, checked and resolved, as JSON.

use indexmap::IndexMap;
use std::collections::HashSet;
use std::path::Path;

use crate::error::CliError;
use crate::ids::{ProjectKey, WorkflowName, parse_workflow_name};
use crate::io::{Env, shown};
use crate::language::{
    FirstUse, list_workflow_files, marked_path, resolve_workflow_file, resolve_workflow_ref,
};
use crate::lock::file::read_lock;
use crate::lock::guard::HomeLock;
use crate::lock::plain::{Plain, lock_plain};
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

/// Resolves with `resolve` until no ref is left to lock: each ref the check found not locked is locked, and each
/// locked commit the cache lost fetched again, as `theway lock <owner>/<repo>@<ref>` does, with a warning that
/// gives its line; a ref another process locked meanwhile, or that holds a folder, gives none. Then the workflow is
/// resolved again, as a workflow of a repository can name refs of its own. Each round of locking holds the lock of
/// the home from before it reads `lock.yaml` until its refs are done. A ref whose lock failed is not tried again: its
/// error lines come back at each of its uses, and the lines `git` printed are returned beside the result. The error
/// when the lock of the home cannot be taken.
fn resolve_locking<T, E>(
    home: &Path,
    resolve: &dyn Fn(Option<&FirstUse>) -> Result<T, E>,
) -> Result<(Result<T, E>, Vec<String>), CliError> {
    let first_use = FirstUse::default();
    let mut details = Vec::new();
    let mut done = HashSet::new();
    loop {
        let resolved = resolve(Some(&first_use));
        // A ref this loop locked is not locked twice: were the check to ask for it again, its lines stand.
        let wanting: Vec<_> = first_use
            .take_wanting()
            .into_iter()
            .filter(|repo| done.insert(repo.key()))
            .collect();
        if wanting.is_empty() {
            return Ok((resolved, details));
        }
        let held = HomeLock::acquire(home, &mut warning)?;
        // The check read this lock file whole: it has no error line here.
        let mut lock = match read_lock(home) {
            Ok(lock) => lock,
            Err(_) => return Ok((resolved, details)),
        };
        for repo in &wanting {
            match lock_plain(home, &held, &mut lock, repo) {
                Ok(done @ (Plain::Locked(_) | Plain::Restored(_))) => {
                    warning(&done.line(&repo.key()));
                }
                Ok(Plain::Already(_) | Plain::Folder(_)) => {}
                Err(CliError::Lines { errors, details: d }) => {
                    first_use.failed(repo, errors);
                    details.extend(d);
                }
                Err(e) => first_use.failed(repo, vec![e.to_string()]),
            }
        }
    }
}

/// The workflow `theway workflow` prints.
enum Wanted<'w> {
    /// A workflow file of the project or the home: the project and the workflow's name.
    File(ProjectKey, WorkflowName),
    /// A workflow of a repository, by its ref as written.
    Ref(&'w str),
}

/// `theway workflow [<name>] [--project <key>] [--input <name>=<value>]… [--compact]`: one
/// `theway.workflow/v1beta1` workflow, checked and resolved, as JSON; the one that sets `default: true` when no name
/// is given. A name holding a `/` is a workflow of a repository by ref, `<owner>/<repo>/<path>.yaml@<ref>`.
/// `--compact` prints it without its prompt text. A ref the workflow uses that is not locked is locked on this first
/// use, and a locked commit the cache lost is fetched again, as `theway lock <owner>/<repo>@<ref>` does: a warning
/// gives the line of each, whether the check then passes or not. Only the refs of the workflow printed are locked:
/// finding the one that sets `default: true` fetches nothing. A warning names each lock entry that holds a folder the
/// printed workflow reads. A workflow by ref reads nothing of the project: no project key is resolved or claimed, and
/// `--project` is not read.
pub fn cmd_workflow(
    env: &Env,
    wanted: Option<&str>,
    over: Option<&str>,
    given: &[String],
    compact: bool,
) -> Result<(), CliError> {
    let home = &env.home;
    let lines = |errors: Vec<String>| CliError::Lines {
        errors,
        details: Vec::new(),
    };
    // The project key, then the name, then the `--input` options, then the default workflow: the first that fails
    // gives the error.
    let (wanted, inputs) = match wanted {
        Some(written) if written.contains('/') => (Wanted::Ref(written), parse_inputs(given)?),
        named => {
            let key = project_key(env, over, &mut warning)?;
            let named = named.map(parse_workflow_name).transpose()?;
            let inputs = parse_inputs(given)?;
            let name = match named {
                Some(name) => name,
                None => default_name(home, &key).map_err(lines)?,
            };
            (Wanted::File(key, name), inputs)
        }
    };
    let resolve = |first_use: Option<&FirstUse>| match &wanted {
        Wanted::File(key, name) => {
            resolve_workflow_file(home, Some(key), name, &inputs, None, first_use)
        }
        Wanted::Ref(written) => resolve_workflow_ref(home, written, &inputs, first_use),
    };
    let (resolved, details) = resolve_locking(home, &resolve)?;
    let doc = resolved.map_err(|e| CliError::Lines {
        errors: e.lines(),
        details,
    })?;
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

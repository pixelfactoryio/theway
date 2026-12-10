//! `theway workflow`: one workflow, checked and resolved, as JSON.

use indexmap::IndexMap;
use std::collections::HashSet;
use std::path::Path;

use crate::error::CliError;
use crate::ids::{ProjectKey, WorkflowName, parse_workflow_name};
use crate::io::{Env, shown};
use crate::language::{FirstUse, ResolvedWorkflow, resolve_workflow_file, resolve_workflow_ref};
use crate::lock::file::read_lock;
use crate::lock::guard::HomeLock;
use crate::lock::plain::{Plain, lock_plain};
use crate::output::{print, warning};
use crate::project::project_key;
use crate::text::escaped;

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

/// The workflow `wanted` names, checked and resolved with the `--input` options `given`, as `theway workflow` resolves
/// it: a ref the workflow uses that is not locked is locked on this first use, and a locked commit the cache lost is
/// fetched again, each with a warning; a warning names each lock entry that holds a folder the workflow reads. With
/// `key_for_ref`, the project key is resolved for a workflow by ref too, and comes back beside the document; without
/// it, a workflow by ref reads nothing of the project and gives no key.
pub fn resolve_named(
    env: &Env,
    wanted: &str,
    over: Option<&str>,
    given: &[String],
    key_for_ref: bool,
) -> Result<(ResolvedWorkflow, Option<ProjectKey>), CliError> {
    let home = &env.home;
    // The project key, then the name, then the `--input` options: the first that fails gives the error.
    let (wanted, key, inputs) = if wanted.contains('/') {
        let key = if key_for_ref {
            Some(project_key(env, over, &mut warning)?)
        } else {
            None
        };
        (Wanted::Ref(wanted), key, parse_inputs(given)?)
    } else {
        let key = project_key(env, over, &mut warning)?;
        let name = parse_workflow_name(wanted)?;
        (
            Wanted::File(key.clone(), name),
            Some(key),
            parse_inputs(given)?,
        )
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
    Ok((doc, key))
}

/// `theway workflow <name> [--project <key>] [--input <name>=<value>]… [--compact]`: one
/// `theway.workflow/v1beta1` workflow, checked and resolved, as JSON. A name holding a `/` is a workflow of a
/// repository by ref, `<owner>/<repo>/<name>@<ref>` or `<owner>/<repo>/<path>.yaml@<ref>`. `--compact` prints it
/// without its prompt text. A ref the workflow uses that is not locked is locked on this first use, and a locked commit
/// the cache lost is fetched again, as `theway lock <owner>/<repo>@<ref>` does: a warning gives the line of each,
/// whether the check then passes or not. Only the refs of the workflow printed are locked. A warning names each lock
/// entry that holds a folder the printed workflow reads. A workflow by ref reads nothing of the project: no project key
/// is resolved or claimed, and `--project` is not read.
pub fn cmd_workflow(
    env: &Env,
    wanted: &str,
    over: Option<&str>,
    given: &[String],
    compact: bool,
) -> Result<(), CliError> {
    let (doc, _) = resolve_named(env, wanted, over, given, false)?;
    let json = if compact {
        serde_json::to_string_pretty(&doc.compact())
    } else {
        serde_json::to_string_pretty(&doc)
    };
    print(&format!("{}\n", json.unwrap_or_default()));
    Ok(())
}

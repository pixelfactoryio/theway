//! `theway path`.

use std::path::Path;

use crate::error::CliError;
use crate::ids::parse_change_id;
use crate::io::{Env, HomeSource, resolve_path, shown};
use crate::output::{info, print, warning};
use crate::project::project_key;
use crate::store::files::file_store;
use crate::store::{ChangeRef, ChangeStore};

/// `theway path [<change-id>] [--project <key>] [--verbose]`: the data home, or a change folder of the project.
pub fn cmd_path(
    env: &Env,
    change_id: Option<&str>,
    over: Option<&str>,
    verbose: bool,
) -> Result<(), CliError> {
    // Without a change id only the home is printed: a given --project is validated, no key is derived.
    let mut key = None;
    if change_id.is_some() || over.is_some() {
        let k = project_key(env, over, &mut warning)?;
        if change_id.is_some() {
            key = Some(k);
        }
    }
    let change_id = change_id.map(parse_change_id).transpose()?;

    let home = &env.home;
    if verbose {
        info(&format!(
            "home {} (from {})",
            shown(home),
            env.source.as_str()
        ));
    }
    // The pointer is only compared: one that cannot be found or read changes nothing.
    if env.source == HomeSource::Env
        && let (Some(pointer), Some(at)) = (&env.pointer_text, &env.pointer)
    {
        let named = resolve_path(Path::new(pointer), env.cwd_if_read());
        if named != *home {
            warning(&format!(
                "THEWAY_HOME is {} (from env) but {} holds {} (from pointer); using {}",
                shown(home),
                shown(at),
                shown(&named),
                shown(home)
            ));
        }
    }

    let out = match (change_id, key) {
        (Some(id), Some(k)) => file_store(home).dir_of(&k, &ChangeRef::Active(id))?,
        _ => home.clone(),
    };
    print(&format!("{}\n", shown(&out)));
    Ok(())
}

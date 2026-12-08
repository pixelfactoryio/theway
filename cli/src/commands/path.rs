//! `theway path`.

use std::path::Path;

use crate::error::CliError;
use crate::io::{Env, HomeSource, resolve_path, shown};
use crate::output::{info, print, warning};

/// `theway path [--verbose]`: the data home.
pub fn cmd_path(env: &Env, verbose: bool) -> Result<(), CliError> {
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

    print(&format!("{}\n", shown(home)));
    Ok(())
}

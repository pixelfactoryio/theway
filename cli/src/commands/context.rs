//! `theway context`: what a command loads in its first step, as one YAML document.

use crate::config::load_config_result;
use crate::error::CliError;
use crate::ids::parse_change_id;
use crate::io::{Env, shown};
use crate::output::{print, warn_loud, warning};
use crate::project::{project_dir, project_key};
use crate::standards::{check_phase, select_standards};
use crate::store::files::file_store;
use crate::store::{ChangeRef, ChangeStore};
use crate::yaml::text::{Value, stringify};

/// `theway context <engineering|develop|document> [<change-id>] [--project <key>]`: `home`, `project` (the key),
/// `project_dir`, `change_dir` (only with a change id), `standards` (as `theway standards` selects them) and
/// `config` (as `theway config` prints it).
pub fn cmd_context(
    env: &Env,
    phase: &str,
    change_id: Option<&str>,
    over: Option<&str>,
) -> Result<(), CliError> {
    let key = project_key(env, over, &mut warning)?;
    check_phase(phase)?;
    let change_id = change_id.map(parse_change_id).transpose()?;

    let home = &env.home;
    let loaded = load_config_result(home, &key, &mut warn_loud)?;
    let dir = project_dir(home, &key);
    let text = |s: String| Value::Str(s);
    let mut doc = vec![
        (text("home".into()), text(shown(home))),
        (text("project".into()), text(key.to_string())),
        (text("project_dir".into()), text(shown(&dir))),
    ];
    if let Some(id) = change_id {
        let change_dir = file_store(home).dir_of(&key, &ChangeRef::Active(id))?;
        doc.push((text("change_dir".into()), text(shown(&change_dir))));
    }
    let (paths, warnings) = select_standards(&loaded, phase);
    for w in warnings {
        warning(&w);
    }
    doc.push((
        text("standards".into()),
        Value::Seq(paths.iter().map(|p| text(shown(p))).collect()),
    ));
    doc.push((text("config".into()), loaded.config.to_value()));
    print(&stringify(&Value::Map(doc)));
    Ok(())
}

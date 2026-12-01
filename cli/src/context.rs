//! `theway context`: what a command loads in its first step, as one YAML document.

use crate::config::load_config_result;
use crate::io::{shown, theway_home};
use crate::output::{error, print, warn_loud, warning};
use crate::path::invalid_change_id;
use crate::project::{project_dir, project_key_or_exit};
use crate::standards::{check_phase, select_standards};
use crate::yaml_text::{Value, stringify};

/// `theway context <engineering|develop|document> [<change-id>] [--project <key>]`: `home`, `project` (the key),
/// `project_dir`, `change_dir` (only with a change id), `standards` (as `theway standards` selects them) and
/// `config` (as `theway config` prints it).
pub fn cmd_context(phase: &str, change_id: Option<&str>, over: Option<&str>) -> i32 {
    let key = match project_key_or_exit(over) {
        Ok(k) => k,
        Err(code) => return code,
    };
    if let Some(invalid) = check_phase(phase) {
        return error(&invalid);
    }
    if let Some(id) = change_id
        && let Some(invalid) = invalid_change_id(id)
    {
        return error(&invalid);
    }

    let home = theway_home();
    let loaded = match load_config_result(&home, &key, &mut warn_loud) {
        Ok(l) => l,
        Err(e) => return error(&e),
    };
    let dir = project_dir(&home, &key);
    let text = |s: String| Value::Str(s);
    let mut doc = vec![
        (text("home".into()), text(shown(&home))),
        (text("project".into()), text(key.clone())),
        (text("project_dir".into()), text(shown(&dir))),
    ];
    if let Some(id) = change_id {
        doc.push((
            text("change_dir".into()),
            text(shown(&dir.join("changes").join(id))),
        ));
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
    0
}

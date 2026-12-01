//! The standards that apply to a phase, and `theway standards`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::{Loaded, effective_config, enabled};
use crate::error::CliError;
use crate::io::{Env, read_text, shown};
use crate::output::{print, warn_quiet, warning};
use crate::project::project_key;
use crate::text::escaped;
use crate::yaml_text::{Value, parse_yaml};

/// The phases a standard can apply to.
pub const PHASES: [&str; 3] = ["engineering", "develop", "document"];

/// The phases a standard applies to: its `applies_to`, all three without one; none, with the warning message, when
/// it is invalid or cannot be read.
fn phases_of(path: &Path) -> (Vec<&'static str>, Option<String>) {
    let text = match read_text(path) {
        Ok(t) => t,
        Err(e) => {
            return (
                vec![],
                Some(format!("{}: cannot be read: {e}; skipped", shown(path))),
            );
        }
    };
    let all = (PHASES.to_vec(), None);
    let lines: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    if lines.first() != Some(&"---") {
        return all;
    }
    let Some(close) = lines
        .iter()
        .skip(1)
        .position(|l| *l == "---")
        .map(|i| i + 1)
    else {
        return all;
    };
    let front = &lines[1..close];
    let invalid = (
        vec![],
        Some(format!(
            "{}: applies_to must list engineering, develop and/or document; skipped",
            shown(path)
        )),
    );
    let parsed = match parse_yaml(&front.join("\n")) {
        Err(_) => {
            return if front.iter().any(|l| l.starts_with("applies_to:")) {
                invalid
            } else {
                all
            };
        }
        Ok(v) => v,
    };
    match &parsed {
        Value::Null => all,
        Value::Map(_) => match parsed.get("applies_to") {
            None => all,
            Some(Value::Seq(values)) if !values.is_empty() => {
                let phases: Option<Vec<&'static str>> = values
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .and_then(|s| PHASES.iter().find(|p| **p == s).copied())
                    })
                    .collect();
                match phases {
                    Some(p) => (p, None),
                    None => invalid,
                }
            }
            Some(_) => invalid,
        },
        _ => invalid,
    }
}

/// The error `invalid phase '<phase>': …` when `phase` is not a phase.
pub fn check_phase(phase: &str) -> Result<(), CliError> {
    if PHASES.contains(&phase) {
        return Ok(());
    }
    Err(CliError::Message(format!(
        "invalid phase '{}': must be engineering, develop or document",
        escaped(phase)
    )))
}

/// The paths of the enabled standards that apply to a phase, global ones first, and one warning per standard whose
/// `applies_to` is invalid or cannot be read, in the order they are first read. A global file shadowed by a project
/// file with the same name is dropped for the phases that project file applies to.
pub fn select_standards(loaded: &Loaded, phase: &str) -> (Vec<PathBuf>, Vec<String>) {
    let mut phases: HashMap<PathBuf, Vec<&'static str>> = HashMap::new();
    let mut warnings = Vec::new();
    let mut of = |path: &Path| -> Vec<&'static str> {
        if let Some(known) = phases.get(path) {
            return known.clone();
        }
        let (read, w) = phases_of(path);
        if let Some(w) = w {
            warnings.push(w);
        }
        phases.insert(path.to_path_buf(), read.clone());
        read
    };
    let paths = loaded
        .standards
        .iter()
        .filter(|s| enabled(&loaded.config, &s.key))
        .filter(|s| {
            of(&s.path).contains(&phase)
                && s.shadowed_by
                    .as_ref()
                    .is_none_or(|shadow| !of(shadow).contains(&phase))
        })
        .map(|s| s.path.clone())
        .collect();
    (paths, warnings)
}

/// `theway standards <engineering|develop|document> [--project <key>]`: the paths `select_standards` gives, one per
/// line.
pub fn cmd_standards(env: &Env, phase: &str, over: Option<&str>) -> Result<(), CliError> {
    let key = project_key(env, over, &mut warning)?;
    check_phase(phase)?;
    let loaded = effective_config(&env.home, &key, &mut warn_quiet)?;
    let (paths, warnings) = select_standards(&loaded, phase);
    for w in warnings {
        warning(&w);
    }
    print(
        &paths
            .iter()
            .map(|p| format!("{}\n", shown(p)))
            .collect::<String>(),
    );
    Ok(())
}

//! The writes of install, in order, and the lines it prints once they are done.

use std::path::{Path, PathBuf};

use crate::commands::init::init;
use crate::config::opt_in_keys;
use crate::install::files::{copy_plugin, old_plugin, sweep_old, write_binary, write_pointer};
use crate::install::plan::Plan;
use crate::install::settings::write_settings;
use crate::install::{InstallError, WINDOWS};
use crate::io::{PathError, remove_file_force, shown};

/// Why install stopped when init could not write the data home: init has no path error to give.
pub(super) const DATA_HOME_STOP: &str = "the data home could not be written";

/// What install wrote: the plugin folder.
pub(super) struct Applied {
    pub(super) plugin: PathBuf,
}

/// Why a write of `apply` failed.
enum Stop {
    Path(PathError),
    /// init's error line.
    DataHome(String),
}

impl From<PathError> for Stop {
    fn from(e: PathError) -> Self {
        Stop::Path(e)
    }
}

/// Writes what `plan` decided, in this order: the binary, the Node-era removals, the plugin, the data home, the
/// pointer, the settings. `out` gets the lines install prints on stdout as they come: init's progress lines and the
/// opt-in note. No rollback: a failure names what was already written.
pub(super) fn apply(plan: &Plan, out: &mut dyn FnMut(&str)) -> Result<Applied, InstallError> {
    if WINDOWS {
        sweep_old(&plan.dir);
    }
    let mut written: Vec<String> = vec![];
    let steps = (|| -> Result<PathBuf, Stop> {
        if plan.write_binary {
            write_binary(plan.source.as_deref(), &plan.dir, &plan.dest)?;
            written.push(format!("the theway binary at {}", shown(&plan.dest)));
        }
        for path in &plan.node_era {
            remove_file_force(path)?;
            written.push(format!("removed the Node-era copy {}", shown(path)));
        }
        let plugin = copy_plugin(&plan.claude, &mut written)?;
        let initialized = init(&plan.home, &plan.enabled);
        out(&initialized.lines.concat());
        if let Some(e) = initialized.error {
            return Err(Stop::DataHome(e));
        }
        written.push(format!("the data home {}", shown(&plan.home)));
        if plan.opt_in_note {
            out(&format!(
                "Opt-in standards are off ({}): set standards.<key>.enabled: true in {} to enable one\n",
                opt_in_keys().join(", "),
                shown(&plan.config)
            ));
        }
        write_pointer(&plan.pointer, &plan.home, plan.custom)?;
        if plan.custom {
            written.push(format!("the home pointer {}", shown(&plan.pointer)));
        } else if plan.had_pointer {
            written.push(format!("removed the home pointer {}", shown(&plan.pointer)));
        }
        if let Some(updated) = &plan.settings {
            // The last write: it gets no label.
            write_settings(&plan.settings_target, updated)?;
        }
        Ok(plugin)
    })();
    let (cause, init_error) = match steps {
        Ok(plugin) => return Ok(Applied { plugin }),
        Err(Stop::Path(e)) => (e.to_string(), None),
        Err(Stop::DataHome(e)) => (DATA_HOME_STOP.to_string(), Some(e)),
    };
    let old = old_plugin(&plan.claude);
    Err(InstallError::Stopped {
        cause,
        written,
        previous_plugin: old.exists().then_some(old),
        init_error,
    })
}

/// The warning that names a theway binary in the install dir that Homebrew or npm does not update.
pub(super) fn another_copy_warning(plan: &Plan) -> Option<String> {
    plan.another_copy.as_ref().map(|path| {
        format!(
            "{} is another copy of theway, not updated by {}; delete it",
            shown(path),
            plan.channel.manager()
        )
    })
}

/// The line install ends with: the binary is named only when install copied it.
pub(super) fn install_line(plan: &Plan, plugin: &Path) -> String {
    let binary = if plan.channel.managed() {
        String::new()
    } else {
        format!(", {}", shown(&plan.dest))
    };
    format!(
        "Installed theway {} to {} (theway@skills-dir){binary} and {}. Start a new Claude Code session or run /reload-plugins.\n",
        env!("THEWAY_VERSION"),
        shown(plugin),
        shown(&plan.home)
    )
}

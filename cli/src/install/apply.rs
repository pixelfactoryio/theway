//! The writes of install, in order, and the lines it prints once they are done.

use std::path::{Path, PathBuf};

use crate::install::files::{copy_plugin, old_plugin, sweep_old, write_binary, write_pointer};
use crate::install::plan::Plan;
use crate::install::settings::write_settings;
use crate::install::{InstallError, WINDOWS};
use crate::io::{PathError, create_dir_all, remove_file_force, shown};

/// The folders install creates in the data home when they are missing; it writes no file there.
pub(super) const HOME_DIRS: [&str; 2] = ["workflows", "prompts"];

/// What install wrote: the plugin folder.
pub(super) struct Applied {
    pub(super) plugin: PathBuf,
}

/// Writes what `plan` decided, in this order: the binary, the Node-era removals, the plugin, the data home and its
/// empty `workflows/` and `prompts/`, the pointer, the settings. Never writes, renames or removes a file of the data
/// home. No rollback: a failure names what was already written.
pub(super) fn apply(plan: &Plan) -> Result<Applied, InstallError> {
    if WINDOWS {
        sweep_old(&plan.dir);
    }
    let mut written: Vec<String> = vec![];
    let steps = (|| -> Result<PathBuf, PathError> {
        if plan.write_binary {
            write_binary(plan.source.as_deref(), &plan.dir, &plan.dest)?;
            written.push(format!("the theway binary at {}", shown(&plan.dest)));
        }
        for path in &plan.node_era {
            remove_file_force(path)?;
            written.push(format!("removed the Node-era copy {}", shown(path)));
        }
        let plugin = copy_plugin(&plan.claude, &mut written)?;
        for dir in HOME_DIRS {
            create_dir_all(&plan.home.join(dir))?;
        }
        written.push(format!("the data home {}", shown(&plan.home)));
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
    let cause = match steps {
        Ok(plugin) => return Ok(Applied { plugin }),
        Err(e) => e.to_string(),
    };
    let old = old_plugin(&plan.claude);
    Err(InstallError::Stopped {
        cause,
        written,
        previous_plugin: old.exists().then_some(old),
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

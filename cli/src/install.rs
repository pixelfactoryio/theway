//! `theway install` and `theway uninstall`: the plugin in the Claude home, the data home, the permission rules of
//! `settings.json`, the home pointer, and this binary in the install dir.
//!
//! Three layers: `InstallEnv` resolves every outside input once; `plan` and `uninstall_plan` make every refusal and
//! choice, reading the disk but never writing, prompting or printing; `apply` and `uninstall_apply` write. Only
//! `cmd_install` and `cmd_uninstall` prompt and print.

mod apply;
mod disk;
mod env;
mod files;
mod on_path;
mod plan;
mod settings;
mod uninstall;

use std::path::{Path, PathBuf};

use crate::error::CliError;
use crate::install::apply::{another_copy_warning, apply, install_line};
use crate::install::env::{InstallEnv, UserHome};
use crate::install::on_path::check_path;
use crate::install::plan::{Request, asks_home, expand_home, plan, unsafe_home_reason};
use crate::install::uninstall::{uninstall_apply, uninstall_line, uninstall_plan};
use crate::io::{Env, shown};
use crate::output::{info, print, warning};

const WINDOWS: bool = cfg!(windows);

/// The name of the binary in the install dir.
const BINARY_NAME: &str = if WINDOWS { "theway.exe" } else { "theway" };

/// The opt-in standards' descriptions, in the order of the opt-in keys: the comment above each key in the shipped
/// `config.yaml`.
const OPT_IN_HINTS: [(&str, &str); 4] = [
    (
        "core_principles",
        "Architecture philosophy (simplicity, security, pragmatic technology)",
    ),
    (
        "sre",
        "SRE operational excellence (reliability, observability, automation)",
    ),
    (
        "web_development",
        "Frontend, API and backend standards with web performance targets",
    ),
    (
        "quality",
        "Testing, deployment, monitoring and security expectations",
    ),
];

const CANCELLED: &str = "install cancelled; nothing was changed";

/// Why install or uninstall did not finish, rendered as a `CliError` in one place (`From<InstallError>`).
#[derive(Debug)]
enum InstallError {
    /// Refused before anything was written: the whole line.
    Refused(String),
    /// The user cancelled a prompt.
    Cancelled,
    /// A write of install failed: why, the labels of what was written before it, the folder that still holds the
    /// previous plugin, and init's own error line for the data-home stop.
    Stopped {
        cause: String,
        written: Vec<String>,
        previous_plugin: Option<PathBuf>,
        init_error: Option<String>,
    },
    /// A removal of uninstall failed: why, and the labels of what was removed before it.
    UninstallStopped { cause: String, removed: Vec<String> },
}

impl From<InstallError> for CliError {
    fn from(e: InstallError) -> Self {
        match e {
            InstallError::Refused(message) => CliError::Refused(message),
            InstallError::Cancelled => CliError::Refused(CANCELLED.to_string()),
            InstallError::Stopped {
                cause,
                written,
                previous_plugin,
                init_error,
            } => {
                let done = if written.is_empty() {
                    "nothing was written".to_string()
                } else {
                    format!("already written: {}", written.join(", "))
                };
                let kept = previous_plugin
                    .map(|old| format!("; the previous plugin is in {}", shown(&old)))
                    .unwrap_or_default();
                let line = format!("install stopped: {cause}; {done}{kept}");
                match init_error {
                    // init's error line, then the stop line.
                    Some(first) => CliError::Lines {
                        errors: vec![first, line],
                        details: Vec::new(),
                    },
                    None => CliError::Message(line),
                }
            }
            InstallError::UninstallStopped { cause, removed } => {
                let done = if removed.is_empty() {
                    "nothing was removed".to_string()
                } else {
                    format!("already removed: {}", removed.join(", "))
                };
                CliError::Message(format!("uninstall stopped: {cause}; {done}"))
            }
        }
    }
}

/// Asks where to keep the data home; `None` when the user cancels. An empty answer is the default `~/.theway`.
fn ask_home(user: &UserHome, cwd: Option<&Path>) -> Option<PathBuf> {
    let check = user.clone();
    let check_cwd = cwd.map(Path::to_path_buf);
    let answer: String = cliclack::input("Where should theway keep its data?")
        .placeholder("~/.theway")
        .default_input("~/.theway")
        .validate(move |value: &String| -> Result<(), String> {
            let home = expand_home(value, &check.dir, check_cwd.as_deref())?;
            let custom = home != check.default_home;
            unsafe_home_reason(&home, custom, &check, check_cwd.as_deref())
                .map_err(|reason| format!("refusing {}: {reason}", shown(&home)))
        })
        .interact()
        .ok()?;
    // validate accepted it, so it expands.
    expand_home(&answer, &user.dir, cwd).ok()
}

/// Asks which opt-in standards to enable; `None` when the user cancels.
fn ask_standards() -> Option<Vec<String>> {
    let mut prompt = cliclack::multiselect("Enable opt-in standards").required(false);
    for (key, hint) in OPT_IN_HINTS {
        prompt = prompt.item(key.to_string(), key, hint);
    }
    prompt.interact().ok()
}

/// `theway install [--home <path>] [--standards <keys>]`: installs the plugin, the data home, the rules and this
/// binary.
pub fn cmd_install(env: &Env, home: Option<&str>, standards: Option<&str>) -> Result<(), CliError> {
    let ienv = InstallEnv::resolve(env)?;
    let mut req = Request {
        home,
        standards,
        asked_home: None,
    };
    if asks_home(&ienv, &req) {
        req.asked_home =
            Some(ask_home(&ienv.user, ienv.cwd.as_deref()).ok_or(InstallError::Cancelled)?);
    }
    let mut plan = plan(&ienv, &req)?;
    if plan.ask_standards {
        plan.enabled = ask_standards().ok_or(InstallError::Cancelled)?;
    }
    let applied = apply(&plan, &mut |text| print(text))?;

    if !plan.channel.managed() {
        let (hint, warned) = check_path(&ienv, &plan.dir, &plan.dest);
        if let Some(hint) = hint {
            print(&hint);
        }
        if let Some(w) = warned {
            warning(&w);
        }
    }
    if let Some(w) = another_copy_warning(&plan) {
        warning(&w);
    }
    print(&install_line(&plan, &applied.plugin));
    Ok(())
}

/// `theway uninstall`: removes the plugin, the binary, the pointer and the rules, and keeps the data home.
pub fn cmd_uninstall(env: &Env) -> Result<(), CliError> {
    let ienv = InstallEnv::resolve(env)?;
    let plan = uninstall_plan(&ienv)?;
    uninstall_apply(&plan)?;
    print(&uninstall_line(&plan));
    if let (Some(aside), Some(exe)) = (&plan.moved_aside, plan.files.first()) {
        info(&format!(
            "{} is still running; it was moved to {} and is deleted by the next install, or by hand once it exits",
            shown(&exe.path),
            shown(aside)
        ));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

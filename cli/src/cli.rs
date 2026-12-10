//! The command line: every command with its arguments, parsed with clap, and `run`, which runs the one given and
//! prints its error.

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Parser, Subcommand};
use serde_json::Value as Json;
use std::path::Path;
use std::process::ExitCode;

use crate::commands::{lock, path, unlock, workflow};
use crate::error::CliError;
use crate::io::{Env, read_bytes, shown};
use crate::run::cmd_run;
use crate::run::record::Status;
use crate::{authority, dashboard, install, output, project};

/// A `--path` or `--home` value: any text but the empty one.
fn non_empty(value: &str) -> Result<String, String> {
    if value.is_empty() {
        Err("must not be empty".to_string())
    } else {
        Ok(value.to_string())
    }
}

/// A `--port` value: digits only, leading zeros allowed, up to 65535.
fn port(value: &str) -> Result<u16, String> {
    let digits = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit());
    match value.parse::<u16>() {
        Ok(n) if digits => Ok(n),
        _ => Err("must be an integer from 0 to 65535".to_string()),
    }
}

/// A `--concurrency` value: digits only, an integer of 1 or more.
fn positive(value: &str) -> Result<usize, String> {
    let digits = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit());
    match value.parse::<usize>() {
        Ok(n) if digits && n >= 1 => Ok(n),
        _ => Err("must be a positive integer".to_string()),
    }
}

// Every option takes one value, even one that starts with `-`, and a repeated option keeps its last value.
#[derive(Parser)]
#[command(
    name = "theway",
    bin_name = "theway",
    version = env!("THEWAY_VERSION"),
    args_override_self = true,
    subcommand_required = true,
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print the data home
    #[command(args_override_self = true)]
    Path {
        #[arg(long)]
        verbose: bool,
    },
    /// Print the project key and folder
    #[command(args_override_self = true)]
    Project {
        #[arg(long, value_name = "key", allow_hyphen_values = true)]
        project: Option<String>,
    },
    /// Check and resolve a workflow, and print it as JSON
    #[command(args_override_self = true)]
    Workflow {
        #[arg(value_name = "name")]
        name: String,
        #[arg(long, value_name = "key", allow_hyphen_values = true)]
        project: Option<String>,
        #[arg(long, value_name = "name=value", allow_hyphen_values = true)]
        input: Vec<String>,
        #[arg(long)]
        compact: bool,
    },
    /// Run a workflow through Claude Code, with no session driving it
    #[command(args_override_self = true)]
    Run {
        #[arg(value_name = "name")]
        name: String,
        #[arg(long, value_name = "name=value", allow_hyphen_values = true)]
        input: Vec<String>,
        #[arg(long, value_name = "key", allow_hyphen_values = true)]
        project: Option<String>,
        #[arg(
            long,
            value_name = "n",
            allow_hyphen_values = true,
            value_parser = positive,
            default_value_t = 4
        )]
        concurrency: usize,
        #[arg(long, value_name = "file", allow_hyphen_values = true, value_parser = non_empty)]
        out: Option<String>,
        #[arg(long, value_name = "file", allow_hyphen_values = true, value_parser = non_empty)]
        events: Option<String>,
    },
    /// Lock a repository's ref to a commit and fetch it into the cache, or to a local folder
    #[command(args_override_self = true)]
    Lock {
        #[arg(long)]
        update: bool,
        #[arg(long, value_name = "dir", allow_hyphen_values = true, value_parser = non_empty)]
        path: Option<String>,
        #[arg(value_name = "owner/repo@ref")]
        refs: Vec<String>,
    },
    /// Remove a repository's ref from the lock
    #[command(args_override_self = true)]
    Unlock {
        #[arg(value_name = "owner/repo@ref", required = true)]
        refs: Vec<String>,
    },
    /// Print the Authority rule for agent prompts
    #[command(args_override_self = true)]
    Authority,
    /// Install the plugin, the data home and this binary
    #[command(args_override_self = true)]
    Install {
        #[arg(long, value_name = "path", allow_hyphen_values = true, value_parser = non_empty)]
        home: Option<String>,
    },
    /// Remove the plugin, the binary and the rules, keeping the data home
    #[command(args_override_self = true)]
    Uninstall,
    /// Serve the dashboard on 127.0.0.1
    #[command(args_override_self = true)]
    Dashboard {
        #[arg(
            long,
            value_name = "n",
            allow_hyphen_values = true,
            value_parser = port,
            default_value_t = 4870
        )]
        port: u16,
    },
}

impl Command {
    /// Runs the command with the environment `cli::run` resolved, and gives its exit code: a command that reads the
    /// environment reports its error.
    fn run(self, env: Result<Env, CliError>) -> Result<ExitCode, CliError> {
        let done = |r: Result<(), CliError>| r.map(|()| ExitCode::SUCCESS);
        match self {
            Command::Path { verbose } => done(path::cmd_path(&env?, verbose)),
            Command::Project { project } => done(project::cmd_project(&env?, project.as_deref())),
            Command::Workflow {
                name,
                project,
                input,
                compact,
            } => done(workflow::cmd_workflow(
                &env?,
                &name,
                project.as_deref(),
                &input,
                compact,
            )),
            Command::Run {
                name,
                input,
                project,
                concurrency,
                out,
                events,
            } => cmd_run(
                &env?,
                &name,
                project.as_deref(),
                &input,
                concurrency,
                out.as_deref(),
                events.as_deref(),
            )
            .map(status_code),
            Command::Lock { update, path, refs } => {
                done(lock::cmd_lock(&env?, update, path.as_deref(), &refs))
            }
            Command::Unlock { refs } => done(unlock::cmd_unlock(&env?, &refs)),
            Command::Authority => done(authority::cmd_authority()),
            Command::Install { home } => done(install::cmd_install(&env?, home.as_deref())),
            Command::Uninstall => done(install::cmd_uninstall(&env?)),
            Command::Dashboard { port } => done(dashboard::run(&env?, port)),
        }
    }
}

/// The exit code of a run's status: 0 when it succeeded, 1 when it failed, 2 when it is blocked.
fn status_code(status: Status) -> ExitCode {
    match status {
        Status::Succeeded => ExitCode::SUCCESS,
        Status::Failed => ExitCode::FAILURE,
        Status::Blocked => ExitCode::from(2),
    }
}

/// Prints a parse error the way the plugin and the users rely on, and returns the exit code: an unknown command is
/// `error: unknown command '<name>'`, then the closest command when there is one.
fn parse_error(e: &clap::Error) -> ExitCode {
    match e.kind() {
        ErrorKind::DisplayVersion => {
            output::print(&format!("{}\n", env!("THEWAY_VERSION")));
            ExitCode::SUCCESS
        }
        ErrorKind::DisplayHelp => {
            let _ = e.print();
            ExitCode::SUCCESS
        }
        ErrorKind::InvalidSubcommand => {
            let name = match e.get(ContextKind::InvalidSubcommand) {
                Some(ContextValue::String(s)) => s.clone(),
                _ => String::new(),
            };
            output::detail(&format!("error: unknown command '{name}'"));
            let suggestion = match e.get(ContextKind::SuggestedSubcommand) {
                Some(ContextValue::String(s)) => Some(s.clone()),
                // Clap orders the candidates by ascending similarity: the closest comes last.
                Some(ContextValue::Strings(v)) => v.last().cloned(),
                _ => None,
            };
            if let Some(s) = suggestion {
                output::detail(&format!("(Did you mean {s}?)"));
            }
            ExitCode::FAILURE
        }
        _ => {
            let _ = e.print();
            ExitCode::FAILURE
        }
    }
}

/// The warning when the plugin's `plugin.json`, read as `manifest` (`None` when it cannot be read), holds a string
/// `version` other than this binary's `version`; `plugin` is the plugin folder it names.
fn plugin_warning(plugin: &Path, manifest: Option<&[u8]>, version: &str) -> Option<String> {
    let data: Json = serde_json::from_slice(manifest?).ok()?;
    let installed = data.get("version")?.as_str()?;
    (installed != version).then(|| {
        format!(
            "the plugin in {} is {installed} and theway is {version}; run theway install, then /reload-plugins",
            shown(plugin)
        )
    })
}

/// The plugin-version warning for the Claude home of `env`, none when it has no Claude home.
fn plugin_check(env: &Env) -> Option<String> {
    let plugin = env.claude.as_ref()?.join("skills").join("theway");
    let manifest = read_bytes(&plugin.join(".claude-plugin").join("plugin.json"));
    plugin_warning(&plugin, manifest.as_deref(), env!("THEWAY_VERSION"))
}

/// Parses the command line, resolves the environment once, warns when the installed plugin is another version (every
/// command but install and uninstall), runs the command and prints its error: success, or failure once the error is
/// printed.
pub fn run() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => return parse_error(&e),
    };
    let env = Env::resolve();
    if !matches!(cli.command, Command::Install { .. } | Command::Uninstall)
        && let Some(w) = env.as_ref().ok().and_then(plugin_check)
    {
        output::warning(&w);
    }
    match cli.command.run(env) {
        Ok(code) => code,
        Err(e) => {
            output::error(&e);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;

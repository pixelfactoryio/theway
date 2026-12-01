//! The `theway` binary: the command line, parsed with clap, dispatched to the library's commands.

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, ArgAction, ArgMatches, Command};

use theway::{
    archive, authority, change, config, context, dashboard, install, list, next_id, path, project,
    standards, validate_id, workflow,
};

/// A `<change-id>` or `--home` value: any text but the empty one.
fn non_empty(value: &str) -> Result<String, String> {
    if value.is_empty() {
        Err("must not be empty".to_string())
    } else {
        Ok(value.to_string())
    }
}

/// A `--count` value: a positive integer, digits only.
fn positive(value: &str) -> Result<u64, String> {
    let digits =
        value.chars().all(|c| c.is_ascii_digit()) && !value.starts_with('0') && !value.is_empty();
    match value.parse::<u64>() {
        Ok(n) if digits => Ok(n),
        _ => Err("must be a positive integer".to_string()),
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

/// A command whose repeated option keeps its last value.
fn command(name: &'static str) -> Command {
    Command::new(name).args_override_self(true)
}

/// An option that takes a value, even one that starts with `-`.
fn option(name: &'static str, placeholder: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .value_name(placeholder)
        .num_args(1)
        .allow_hyphen_values(true)
}

fn flag(name: &'static str) -> Arg {
    Arg::new(name).long(name).action(ArgAction::SetTrue)
}

fn project() -> Arg {
    option("project", "key")
}

fn change_id() -> Arg {
    Arg::new("change-id")
        .value_name("change-id")
        .required(true)
        .value_parser(non_empty)
}

/// The theway command line: every subcommand with its arguments and flags.
fn cli() -> Command {
    command("theway")
        .bin_name("theway")
        .version(env!("THEWAY_VERSION"))
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(command("list").arg(project()))
        .subcommand(
            command("archive")
                .arg(change_id())
                .arg(project())
                .arg(flag("force")),
        )
        .subcommand(command("change").arg(change_id()).arg(project()))
        .subcommand(
            command("task")
                .subcommand_required(true)
                .arg_required_else_help(true)
                .subcommand(
                    command("done")
                        .arg(change_id())
                        .arg(
                            Arg::new("n")
                                .value_name("n")
                                .required(true)
                                .num_args(1..)
                                .action(ArgAction::Append),
                        )
                        .arg(project()),
                ),
        )
        .subcommand(
            command("path")
                .arg(Arg::new("change-id").value_name("change-id"))
                .arg(project())
                .arg(flag("verbose")),
        )
        .subcommand(command("project").arg(project()))
        .subcommand(command("config").arg(project()))
        .subcommand(
            command("standards")
                .arg(Arg::new("phase").value_name("phase").required(true))
                .arg(project()),
        )
        .subcommand(
            command("context")
                .arg(Arg::new("phase").value_name("phase").required(true))
                .arg(Arg::new("change-id").value_name("change-id"))
                .arg(project()),
        )
        .subcommand(
            command("workflow")
                .arg(Arg::new("name").value_name("name"))
                .arg(project())
                .arg(option("input", "name=value").action(ArgAction::Append))
                .arg(flag("compact")),
        )
        .subcommand(command("authority"))
        .subcommand(
            command("install")
                .arg(option("home", "path").value_parser(non_empty))
                .arg(option("standards", "keys")),
        )
        .subcommand(command("uninstall"))
        .subcommand(
            command("dashboard").arg(option("port", "n").value_parser(port).default_value("4870")),
        )
        .subcommand(
            command("next-id")
                .arg(Arg::new("series-id").value_name("series-id").required(true))
                .arg(project())
                .arg(
                    option("count", "n")
                        .value_parser(positive)
                        .default_value("1"),
                ),
        )
        .subcommand(
            command("validate-id")
                .arg(Arg::new("id").value_name("id").required(true))
                .arg(flag("series")),
        )
}

fn text<'a>(m: &'a ArgMatches, id: &str) -> Option<&'a str> {
    m.get_one::<String>(id).map(String::as_str)
}

fn texts(m: &ArgMatches, id: &str) -> Vec<String> {
    m.get_many::<String>(id)
        .map(|v| v.cloned().collect())
        .unwrap_or_default()
}

/// Runs the command `matches` names and returns its exit code.
fn dispatch(matches: &ArgMatches) -> i32 {
    let Some((name, m)) = matches.subcommand() else {
        return 1;
    };
    // Read only in the arms whose command defines `--project`.
    let over = || text(m, "project");
    let id = || text(m, "change-id").unwrap_or_default();
    match name {
        "list" => list::cmd_list(over()),
        "archive" => archive::cmd_archive(id(), over(), m.get_flag("force")),
        "change" => change::cmd_change(id(), over()),
        "task" => match m.subcommand() {
            Some(("done", d)) => change::cmd_task_done(
                text(d, "change-id").unwrap_or_default(),
                &texts(d, "n"),
                text(d, "project"),
            ),
            _ => 1,
        },
        "path" => path::cmd_path(text(m, "change-id"), over(), m.get_flag("verbose")),
        "project" => project::cmd_project(over()),
        "config" => config::cmd_config(over()),
        "standards" => standards::cmd_standards(text(m, "phase").unwrap_or_default(), over()),
        "context" => context::cmd_context(
            text(m, "phase").unwrap_or_default(),
            text(m, "change-id"),
            over(),
        ),
        "workflow" => workflow::cmd_workflow(
            text(m, "name"),
            over(),
            &texts(m, "input"),
            m.get_flag("compact"),
        ),
        "authority" => authority::cmd_authority(),
        "install" => install::cmd_install(text(m, "home"), text(m, "standards")),
        "uninstall" => install::cmd_uninstall(),
        "dashboard" => dashboard::cmd_dashboard(m.get_one::<u16>("port").copied().unwrap_or(4870)),
        "next-id" => next_id::cmd_next_id(
            text(m, "series-id").unwrap_or_default(),
            m.get_one::<u64>("count").copied().unwrap_or(1),
            over(),
        ),
        "validate-id" => {
            validate_id::cmd_validate_id(text(m, "id").unwrap_or_default(), m.get_flag("series"))
        }
        _ => 1,
    }
}

/// Prints a parse error the way the plugin and the users rely on, and returns the exit code.
fn parse_error(e: &clap::Error) -> i32 {
    match e.kind() {
        ErrorKind::DisplayVersion => {
            println!("{}", env!("THEWAY_VERSION"));
            0
        }
        ErrorKind::DisplayHelp => {
            let _ = e.print();
            0
        }
        ErrorKind::InvalidSubcommand => {
            let name = match e.get(ContextKind::InvalidSubcommand) {
                Some(ContextValue::String(s)) => s.clone(),
                _ => String::new(),
            };
            eprintln!("error: unknown command '{name}'");
            let suggestion = match e.get(ContextKind::SuggestedSubcommand) {
                Some(ContextValue::String(s)) => Some(s.clone()),
                // Clap orders the candidates by ascending similarity: the closest comes last.
                Some(ContextValue::Strings(v)) => v.last().cloned(),
                _ => None,
            };
            if let Some(s) = suggestion {
                eprintln!("(Did you mean {s}?)");
            }
            1
        }
        _ => {
            let _ = e.print();
            1
        }
    }
}

fn main() {
    let code = match cli().try_get_matches_from(std::env::args_os()) {
        Ok(matches) => dispatch(&matches),
        Err(e) => parse_error(&e),
    };
    std::process::exit(code);
}

//! theway's command line: every command, run by `run`.

mod assets;
mod authority;
mod change;
mod cli;
mod commands;
mod config;
mod dashboard;
mod error;
mod ids;
mod install;
mod io;
mod language;
mod language_schema;
mod output;
mod project;
mod standards;
mod step_files;
mod store;
mod text;
mod yaml;

pub use cli::run;

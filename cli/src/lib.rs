//! theway's command line: every command, run by `run`.

mod assets;
mod authority;
mod cli;
mod commands;
mod dashboard;
mod error;
mod ids;
mod install;
mod io;
mod language;
mod lock;
mod output;
mod project;
mod run;
mod step_files;
mod text;
mod yaml;

pub use cli::run;

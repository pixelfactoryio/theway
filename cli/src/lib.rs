//! theway's command line: every command, run by `run`.

mod archive;
mod assets;
mod authority;
mod change;
mod change_names;
mod change_text;
mod cli;
mod config;
mod context;
mod dashboard;
mod error;
mod ids;
mod init;
mod install;
mod io;
mod language;
mod language_schema;
mod list;
mod next_id;
mod output;
mod path;
mod project;
mod standards;
mod step_files;
mod store;
mod text;
mod validate_id;
mod workflow;
mod yaml_splice;
mod yaml_text;

pub use cli::run;

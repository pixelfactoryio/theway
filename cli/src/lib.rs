//! theway's command line: every command, run by `run`.

pub mod archive;
mod assets;
pub mod authority;
pub mod change;
pub mod change_names;
pub mod change_text;
mod cli;
pub mod config;
pub mod context;
pub mod dashboard;
mod error;
mod ids;
pub mod init;
pub mod install;
pub mod io;
pub mod language;
pub mod language_schema;
pub mod list;
pub mod next_id;
pub mod output;
pub mod path;
pub mod project;
pub mod standards;
pub mod step_files;
pub mod store;
pub mod text;
pub mod validate_id;
pub mod workflow;
mod yaml_splice;
pub mod yaml_text;

pub use cli::run;

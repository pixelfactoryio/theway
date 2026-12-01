//! theway's command line: every command but `install` and `uninstall`, as a library the binary and the tests call.

pub mod archive;
pub mod authority;
pub mod change;
pub mod change_names;
pub mod change_text;
pub mod config;
pub mod context;
pub mod dashboard;
pub mod init;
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

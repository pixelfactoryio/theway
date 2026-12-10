//! The `theway.workflow/v1beta1` language: a workflow file and the prompts it names, checked and resolved.

pub mod schema;

mod document;
mod files;
mod prompt;
mod resolve;
mod step;

pub use document::ResolvedWorkflow;
pub use files::{Scope, WorkflowFileItem, list_prompt_files, list_workflow_files, workflow_names};
pub use prompt::parse_prompt_file;
pub use resolve::{resolve_workflow_file, resolve_workflow_ref};
pub use step::{FirstUse, RemoteFiles};

mod rule {
    pub const NON_EMPTY: &str = "must be a non-empty string";
    pub const BOOL: &str = "must be true or false";
    pub const RUNS_ON: &str = "must be agents or session";
    pub const MODEL: &str = "must be one of opus, sonnet, haiku";
    pub const USES: &str = "must be prompts/<name>.md, <name> lowercase letters and digits in words separated by single hyphens, or <owner>/<repo>/<path>.md@<ref>";
    pub const PARAM: &str =
        "must be a param name (lowercase letters, digits and _, starting with a letter)";
    pub const TRIES: &str = "must be an integer from 1 to 10";
    pub const WORKFLOW_REF: &str =
        "must be <owner>/<repo>/<name>@<ref> or <owner>/<repo>/<path>.yaml@<ref>";
    pub const WITH_VALUE: &str = "must be a non-empty string, a number or a boolean";
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

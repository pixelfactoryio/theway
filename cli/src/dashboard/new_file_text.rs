//! The text an Empty new workflow or prompt starts with.

use crate::language::schema::VERSION;
use crate::yaml::text::quoted_unless_plain;

/// A text value as YAML on one line: plain when it reads back as itself, else double-quoted.
pub fn yaml_value(value: &str) -> String {
    quoted_unless_plain(value, false)
}

/// `POST /api/new-file-text`: the text an Empty new file of `kind` (`workflows` or `prompts`) starts with, holding
/// `description`.
pub fn empty_text(kind: &str, description: &str) -> String {
    let d = yaml_value(description);
    if kind == "workflows" {
        format!("version: {VERSION}\ndescription: {d}\nruns-on: agents\nsteps: []\n")
    } else {
        format!("---\ndescription: {d}\nmodel: opus\n---\n")
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

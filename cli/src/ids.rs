//! Every ID grammar: workflow, step and prompt names, and project keys; and the identifiers parsed once at a
//! boundary: `ProjectKey`, `WorkflowName`, `PromptName`, and `StepFileName`, a workflow's or a prompt's name with its
//! `Kind`.

use regex::Regex;
use serde::{Serialize, Serializer};
use std::fmt;
use std::sync::LazyLock;

use crate::error::CliError;
use crate::text::escaped;

/// The most characters a project key may have.
pub const PROJECT_KEY_MAX: usize = 200;

/// A workflow, step or prompt name: lowercase letters and digits in words separated by single hyphens.
static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").expect("NAME"));

static PROJECT_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!("^[A-Za-z0-9-]{{1,{PROJECT_KEY_MAX}}}$")).expect("PROJECT_KEY")
});

/// Whether `v` is a workflow, step or prompt name.
fn is_name(v: &str) -> bool {
    NAME.is_match(v)
}

/// Why `v` is not a workflow or prompt name.
fn name_reason(v: &str) -> Result<(), &'static str> {
    if is_name(v) {
        Ok(())
    } else {
        Err("must be lowercase letters and digits in words separated by single hyphens")
    }
}

/// Why `v` is not a valid project key.
fn project_reason(v: &str) -> Result<(), &'static str> {
    if PROJECT_KEY.is_match(v) {
        Ok(())
    } else {
        Err("must be letters, digits and \"-\", at most 200 characters")
    }
}

/// `text` with every character outside `[A-Za-z0-9]` replaced by `-`: a project root's key, or the part of a key a
/// folder name gives.
pub fn key_of(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// An identifier type: a `String` that passed its grammar, built only by its `parse` (and the constructors next to
/// it), shown and serialized as the plain string.
macro_rules! identifier {
    ($(#[$doc:meta])* $name:ident, $reason:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            /// `v` once it passes the grammar, else the reason it does not.
            pub fn parse(v: &str) -> Result<Self, &'static str> {
                $reason(v)?;
                Ok(Self(v.to_string()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// `v` parsed; a test's own literal, so a grammar failure panics.
            #[cfg(test)]
            pub fn of(v: &str) -> Self {
                Self::parse(v).expect(stringify!($name))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(&self.0)
            }
        }
    };
}

identifier!(
    /// A project key: letters, digits and `-`, 1 to 200 characters.
    ProjectKey,
    project_reason
);
identifier!(
    /// A workflow's name: lowercase letters and digits in words separated by single hyphens.
    WorkflowName,
    name_reason
);
identifier!(
    /// A prompt's name: lowercase letters and digits in words separated by single hyphens.
    PromptName,
    name_reason
);

impl ProjectKey {
    /// The key derived from a project root (`key_of`), or the reason it is not one: longer than 200 characters.
    pub fn from_root(root: &str) -> Result<Self, &'static str> {
        let key = key_of(root);
        if key.chars().count() > PROJECT_KEY_MAX {
            return Err("is longer than 200 characters");
        }
        Self::parse(&key)
    }
}

/// The error `invalid project '<key>': <reason>` when `key` is not a valid project key.
pub fn parse_project_key(key: &str) -> Result<ProjectKey, CliError> {
    ProjectKey::parse(key).map_err(|reason| {
        CliError::Message(format!("invalid project '{}': {reason}", escaped(key)))
    })
}

/// The error `invalid workflow name '<name>'` when `name` is not a workflow name.
pub fn parse_workflow_name(name: &str) -> Result<WorkflowName, CliError> {
    WorkflowName::parse(name)
        .map_err(|_| CliError::Message(format!("invalid workflow name '{}'", escaped(name))))
}

/// The kinds of named files the resolver reads: workflows as `.yaml`, prompts as `.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Workflows,
    Prompts,
}

impl Kind {
    /// The folder name of the kind.
    pub fn folder(self) -> &'static str {
        match self {
            Kind::Workflows => "workflows",
            Kind::Prompts => "prompts",
        }
    }

    /// The extension of the kind's files.
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Workflows => ".yaml",
            Kind::Prompts => ".md",
        }
    }
}

/// The name of a workflow or of a prompt: one value for the functions that serve both kinds.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StepFileName {
    Workflow(WorkflowName),
    Prompt(PromptName),
}

impl StepFileName {
    /// `v` as a name of `kind` once it passes the grammar, else the reason it does not.
    pub fn parse(kind: Kind, v: &str) -> Result<Self, &'static str> {
        Ok(match kind {
            Kind::Workflows => StepFileName::Workflow(WorkflowName::parse(v)?),
            Kind::Prompts => StepFileName::Prompt(PromptName::parse(v)?),
        })
    }

    pub fn kind(&self) -> Kind {
        match self {
            StepFileName::Workflow(_) => Kind::Workflows,
            StepFileName::Prompt(_) => Kind::Prompts,
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            StepFileName::Workflow(n) => n.as_str(),
            StepFileName::Prompt(n) => n.as_str(),
        }
    }

    /// The workflow's name, `None` for a prompt.
    pub fn workflow(&self) -> Option<&WorkflowName> {
        match self {
            StepFileName::Workflow(n) => Some(n),
            StepFileName::Prompt(_) => None,
        }
    }

    /// The prompt's name, `None` for a workflow.
    pub fn prompt(&self) -> Option<&PromptName> {
        match self {
            StepFileName::Prompt(n) => Some(n),
            StepFileName::Workflow(_) => None,
        }
    }
}

impl fmt::Display for StepFileName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for StepFileName {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

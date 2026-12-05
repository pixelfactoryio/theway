//! The `<owner>/<repo>@<ref>` grammar: a GitHub repository at a tag, a branch or a commit SHA.

use std::fmt;

use crate::text::escaped;

/// Letters, digits, `-` and `_`, starting with a letter or a digit.
fn owner_ok(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Letters, digits, `.`, `-` and `_`; not `.`, not `..`, and not starting with `-`.
fn repo_ok(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Letters, digits, `.`, `_`, `-`, `/` and `+`, starting with a letter or a digit; no `..`, no `//`, and not ending
/// with `/` or `.`.
fn ref_ok(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | '+'))
        && !s.contains("..")
        && !s.contains("//")
        && !s.ends_with('/')
        && !s.ends_with('.')
}

/// Whether `s` is a full commit SHA: 40 lowercase hexadecimal digits.
pub fn is_sha(s: &str) -> bool {
    s.len() == 40 && s.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

/// A repository of `https://github.com/` at a ref, built only through the grammar. Its parts are kept as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoRef {
    owner: String,
    repo: String,
    reference: String,
}

impl RepoRef {
    /// The repository `<owner>/<repo>` at `<reference>`, `None` when a part is off the grammar.
    pub fn from_parts(owner: &str, repo: &str, reference: &str) -> Option<RepoRef> {
        (owner_ok(owner) && repo_ok(repo) && ref_ok(reference)).then(|| RepoRef {
            owner: owner.to_string(),
            repo: repo.to_string(),
            reference: reference.to_string(),
        })
    }

    /// `<owner>/<repo>@<ref>` parsed, `None` when it is off the grammar.
    pub fn parse(text: &str) -> Option<RepoRef> {
        let (path, reference) = text.split_once('@')?;
        let (owner, repo) = path.split_once('/')?;
        RepoRef::from_parts(owner, repo, reference)
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }

    /// The ref: a tag or branch name, or a commit SHA.
    pub fn reference(&self) -> &str {
        &self.reference
    }

    /// The ref when it is a commit SHA, which needs no resolving.
    pub fn sha(&self) -> Option<&str> {
        is_sha(&self.reference).then_some(self.reference.as_str())
    }

    /// `<owner>/<repo>@<ref>`, the key of its lock entry.
    pub fn key(&self) -> String {
        format!("{}/{}@{}", self.owner, self.repo, self.reference)
    }

    /// `https://github.com/<owner>/<repo>`.
    pub fn url(&self) -> String {
        format!("https://github.com/{}/{}", self.owner, self.repo)
    }

    /// Whether `other` names the same repository with owner and repository compared ignoring ASCII case, as cache
    /// folders may share one folder on a case-insensitive file system.
    pub fn same_repo_any_case(&self, other: &RepoRef) -> bool {
        self.owner.eq_ignore_ascii_case(&other.owner) && self.repo.eq_ignore_ascii_case(&other.repo)
    }
}

impl fmt::Display for RepoRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.key())
    }
}

/// The error line of an argument that is off the grammar.
pub fn invalid_repository(arg: &str) -> String {
    format!(
        "invalid repository '{}': must be <owner>/<repo>@<ref>",
        escaped(arg)
    )
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

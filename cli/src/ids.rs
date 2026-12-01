//! Every ID grammar: names and change IDs, the verb-prefixed change IDs of `theway validate-id`, series IDs and their
//! members, and project keys.

use regex::Regex;
use std::sync::LazyLock;

use crate::error::CliError;
use crate::text::escaped;

/// The verbs a change ID starts with, as a regex alternation.
const VERBS: &str = "add|update|refactor|remove|fix";

/// The most characters a change ID may have.
const CHANGE_ID_MAX: usize = 200;

/// The most characters a project key may have.
pub const PROJECT_KEY_MAX: usize = 200;

/// A change ID, and a workflow, step or prompt name: lowercase letters and digits in words separated by single
/// hyphens.
static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").expect("NAME"));

static VERB: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("^({VERBS})-")).expect("VERB"));

static KEBAB: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("^({VERBS})-[a-z0-9]+(-[a-z0-9]+)*$")).expect("KEBAB"));

static SERIES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!("^({VERBS})-[a-z0-9]+(-[a-z0-9]+)*-[0-9]{{2}}$")).expect("SERIES")
});

/// The two-digit ordinal at the end of a series member's ID.
pub static ORDINAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-[0-9]{2}$").expect("ORDINAL"));

static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]{1,2}$").expect("NUMBER"));
static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]$").expect("LETTER"));
static DOUBLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-([0-9]{2})-[0-9]{2}$").expect("DOUBLE"));

static PROJECT_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!("^[A-Za-z0-9-]{{1,{PROJECT_KEY_MAX}}}$")).expect("PROJECT_KEY")
});

/// Whether `v` is a workflow, step or prompt name.
pub fn is_name(v: &str) -> bool {
    NAME.is_match(v)
}

/// Why `v` is not a valid change ID.
pub fn change_id_reason(v: &str) -> Result<(), &'static str> {
    if v.is_empty() {
        return Err("must not be empty");
    }
    if v.chars().count() > CHANGE_ID_MAX {
        return Err("must be at most 200 characters");
    }
    if !NAME.is_match(v) {
        return Err("must be lowercase letters and digits in words separated by single hyphens");
    }
    Ok(())
}

/// The error `invalid change id '<id>': <reason>` when `id` is not a valid change ID.
pub fn check_change_id(id: &str) -> Result<(), CliError> {
    change_id_reason(id).map_err(|reason| {
        CliError::Message(format!("invalid change id '{}': {reason}", escaped(id)))
    })
}

/// The text after the last hyphen (the whole ID without one).
fn last(id: &str) -> &str {
    id.rfind('-').map_or(id, |i| &id[i + 1..])
}

/// Whether `v` is a number of one or two digits.
fn is_short_number(v: &str) -> bool {
    NUMBER.is_match(v)
}

/// Why an ID breaks the verb-prefixed kebab-case grammar.
fn format_reason(id: &str) -> Result<(), &'static str> {
    if id.is_empty() {
        return Err("empty change id");
    }
    if id.chars().any(|c| c.is_ascii_uppercase()) {
        return Err("uppercase letters are not allowed; use lowercase kebab-case");
    }
    if id.contains('_') {
        return Err("underscores are not allowed; use kebab-case (-)");
    }
    if !VERB.is_match(id) {
        return Err("must start with a verb prefix: add-, update-, refactor-, remove- or fix-");
    }
    if !KEBAB.is_match(id) {
        return Err("must be kebab-case: lowercase [a-z0-9] segments joined by single hyphens");
    }
    Ok(())
}

/// Why `id` is not a valid change ID outside a series.
pub fn standalone_reason(id: &str) -> Result<(), String> {
    format_reason(id)?;
    if ORDINAL.is_match(id) {
        return Err(format!(
            "ends in an ordinal (-{}) but is not a series member; drop it or pass --series",
            last(id)
        ));
    }
    if is_short_number(last(id)) {
        return Err(format!(
            "ends in a number (-{}); ordinals are only for series members (--series), as -NN",
            last(id)
        ));
    }
    Ok(())
}

/// Why `id` is not a valid series member ID.
pub fn series_reason(id: &str) -> Result<(), String> {
    format_reason(id)?;
    if LETTER.is_match(last(id)) {
        return Err(format!(
            "letter suffix (-{}) is not allowed; series members end in a two-digit ordinal (-NN, e.g. -01)",
            last(id)
        ));
    }
    if !SERIES.is_match(id) {
        return Err(
            "series member must end in a zero-padded two-digit ordinal (-NN, e.g. -01)".into(),
        );
    }
    if last(id) == "00" {
        return Err("series ordinal must start at 01, not 00".into());
    }
    if let Some(m) = DOUBLE.captures(id) {
        return Err(format!(
            "double ordinal (-{}-{}); a series member carries exactly one -NN",
            &m[1],
            last(id)
        ));
    }
    Ok(())
}

/// Why a series ID (its trailing `-NN` already removed) is invalid.
pub fn series_id_reason(id: &str) -> Result<(), String> {
    format_reason(id)?;
    let tail = last(id);
    if is_short_number(tail) {
        return Err(format!(
            "ends in a number (-{tail}); a series id cannot end in a number"
        ));
    }
    Ok(())
}

/// Why `v` is not a valid project key.
pub fn project_reason(v: &str) -> Result<(), &'static str> {
    if PROJECT_KEY.is_match(v) {
        Ok(())
    } else {
        Err("must be letters, digits and \"-\", at most 200 characters")
    }
}

#[cfg(test)]
mod tests;

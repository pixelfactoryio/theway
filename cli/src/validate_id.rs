//! The verb-prefixed kebab-case grammar of change IDs, and `theway validate-id`.

use regex::Regex;
use std::sync::LazyLock;

use crate::output::error;
use crate::text::escaped;

static VERB: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(add|update|refactor|remove|fix)-").expect("VERB"));
static KEBAB: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(add|update|refactor|remove|fix)-[a-z0-9]+(-[a-z0-9]+)*$").expect("KEBAB")
});
static SERIES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(add|update|refactor|remove|fix)-[a-z0-9]+(-[a-z0-9]+)*-[0-9]{2}$")
        .expect("SERIES")
});
static ORDINAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-[0-9]{2}$").expect("ORDINAL"));
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]{1,2}$").expect("NUMBER"));
static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]$").expect("LETTER"));
static DOUBLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-([0-9]{2})-[0-9]{2}$").expect("DOUBLE"));

/// The text after the last hyphen (the whole id without one).
pub fn last(id: &str) -> &str {
    id.rfind('-').map_or(id, |i| &id[i + 1..])
}

/// Whether `v` is a number of one or two digits.
pub fn is_short_number(v: &str) -> bool {
    NUMBER.is_match(v)
}

/// The reason an id breaks the verb-prefixed kebab-case grammar, `""` when it fits.
pub fn format_reason(id: &str) -> String {
    if id.is_empty() {
        return "empty change id".into();
    }
    if id.chars().any(|c| c.is_ascii_uppercase()) {
        return "uppercase letters are not allowed; use lowercase kebab-case".into();
    }
    if id.contains('_') {
        return "underscores are not allowed; use kebab-case (-)".into();
    }
    if !VERB.is_match(id) {
        return "must start with a verb prefix: add-, update-, refactor-, remove- or fix-".into();
    }
    if !KEBAB.is_match(id) {
        return "must be kebab-case: lowercase [a-z0-9] segments joined by single hyphens".into();
    }
    String::new()
}

pub fn standalone_reason(id: &str) -> String {
    let reason = format_reason(id);
    if !reason.is_empty() {
        return reason;
    }
    if ORDINAL.is_match(id) {
        return format!(
            "ends in an ordinal (-{}) but is not a series member; drop it or pass --series",
            last(id)
        );
    }
    if is_short_number(last(id)) {
        return format!(
            "ends in a number (-{}); ordinals are only for series members (--series), as -NN",
            last(id)
        );
    }
    String::new()
}

pub fn series_reason(id: &str) -> String {
    let reason = format_reason(id);
    if !reason.is_empty() {
        return reason;
    }
    if LETTER.is_match(last(id)) {
        return format!(
            "letter suffix (-{}) is not allowed; series members end in a two-digit ordinal (-NN, e.g. -01)",
            last(id)
        );
    }
    if !SERIES.is_match(id) {
        return "series member must end in a zero-padded two-digit ordinal (-NN, e.g. -01)".into();
    }
    if last(id) == "00" {
        return "series ordinal must start at 01, not 00".into();
    }
    if let Some(m) = DOUBLE.captures(id) {
        return format!(
            "double ordinal (-{}-{}); a series member carries exactly one -NN",
            &m[1],
            last(id)
        );
    }
    String::new()
}

/// `theway validate-id <id> [--series]`: exits 1 with the reason when `id` breaks the grammar.
pub fn cmd_validate_id(id: &str, series: bool) -> i32 {
    let reason = if series {
        series_reason(id)
    } else {
        standalone_reason(id)
    };
    if !reason.is_empty() {
        return error(&format!("invalid change id '{}': {reason}", escaped(id)));
    }
    0
}

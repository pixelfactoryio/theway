//! A change's file and series names.

use regex::Regex;
use std::sync::LazyLock;

pub const CHANGE_FILE: &str = "change.yaml";

/// A series member's ID: the series ID, `-`, then a two-digit ordinal.
pub static MEMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.+)-([0-9]{2})$").expect("MEMBER"));

//! `theway next-id`: the next free member IDs of a series.

use regex::Regex;
use std::sync::LazyLock;

use crate::change_names::MEMBER;
use crate::io::theway_home;
use crate::output::{error, print};
use crate::project::project_key_or_exit;
use crate::store::ChangeStore;
use crate::store::files::file_store;
use crate::text::escaped;
use crate::validate_id::{format_reason, is_short_number, last};

static ORDINAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-[0-9]{2}$").expect("ORDINAL"));

/// The reason a series id (its trailing -NN already removed) is invalid, `""` when it fits.
fn series_id_reason(id: &str) -> String {
    let reason = format_reason(id);
    if !reason.is_empty() {
        return reason;
    }
    let tail = last(id);
    if is_short_number(tail) {
        return format!("ends in a number (-{tail}); a series id cannot end in a number");
    }
    String::new()
}

/// `theway next-id <series-id> [--count <n>] [--project <key>]`: the next `count` free member ids of a series, one
/// per line, after the highest ordinal among the active and the dated archived members (`<series-id>-NN`).
pub fn cmd_next_id(series_id: &str, count: u64, over: Option<&str>) -> i32 {
    let key = match project_key_or_exit(over) {
        Ok(k) => k,
        Err(code) => return code,
    };
    let rest = ORDINAL.replace(series_id, "").into_owned();
    let reason = series_id_reason(&rest);
    if !reason.is_empty() {
        return error(&format!("invalid change id '{}': {reason}", escaped(&rest)));
    }

    let store = file_store(&theway_home());
    let archived = store.archived(&key).into_iter().filter_map(|e| e.id);
    let mut max: u64 = 0;
    for id in store.active_ids(&key).into_iter().chain(archived) {
        if let Some(m) = MEMBER.captures(&id)
            && m[1] == rest
        {
            max = max.max(m[2].parse().unwrap_or(0));
        }
    }
    if max.saturating_add(count) > 99 {
        return error(&format!("series {rest} would go past -99"));
    }
    let out: String = (max + 1..=max + count)
        .map(|n| format!("{rest}-{n:02}\n"))
        .collect();
    print(&out);
    0
}

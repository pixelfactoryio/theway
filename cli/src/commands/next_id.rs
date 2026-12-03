//! `theway next-id`: the next free member IDs of a series.

use crate::change::names::MEMBER;
use crate::error::CliError;
use crate::ids::{ORDINAL, series_id_reason};
use crate::io::Env;
use crate::output::{print, warning};
use crate::project::project_key;
use crate::store::ChangeStore;
use crate::store::files::file_store;
use crate::text::escaped;

/// `theway next-id <series-id> [--count <n>] [--project <key>]`: the next `count` free member IDs of a series, one
/// per line, after the highest ordinal among the active and the dated archived members (`<series-id>-NN`).
pub fn cmd_next_id(
    env: &Env,
    series_id: &str,
    count: u64,
    over: Option<&str>,
) -> Result<(), CliError> {
    let key = project_key(env, over, &mut warning)?;
    let rest = ORDINAL.replace(series_id, "").into_owned();
    series_id_reason(&rest).map_err(|reason| {
        CliError::Message(format!("invalid change id '{}': {reason}", escaped(&rest)))
    })?;

    let store = file_store(&env.home);
    let archived = store.archived(&key)?.into_iter().filter_map(|e| e.id);
    let mut max: u64 = 0;
    for id in store.active_ids(&key)?.into_iter().chain(archived) {
        if let Some(m) = MEMBER.captures(id.as_str())
            && m[1] == rest
        {
            max = max.max(m[2].parse().unwrap_or(0));
        }
    }
    if max.saturating_add(count) > 99 {
        return Err(CliError::Message(format!(
            "series {rest} would go past -99"
        )));
    }
    let out: String = (max + 1..=max + count)
        .map(|n| format!("{rest}-{n:02}\n"))
        .collect();
    print(&out);
    Ok(())
}

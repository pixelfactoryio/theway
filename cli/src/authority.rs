//! `theway authority`: the Authority rule to quote in agent prompts.

use std::path::Path;

use crate::assets::read_manifest;
use crate::error::CliError;
use crate::io::{Env, read_text, shown};
use crate::output::print;

/// The text of a file without its trailing blank lines, ending with one newline; `None` when it cannot be read or
/// holds only white space.
fn whole_text(path: &Path) -> Option<String> {
    let text = read_text(path).ok()?;
    if text.trim().is_empty() {
        return None;
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    while lines.len() > 1 && lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    Some(format!("{}\n", lines.join("\n")))
}

/// `theway authority`: `standards/authority.md` when `.shipped.json` lists it (else it is the user's own standard),
/// then the shipped `standards/authority.default.md`; an empty file counts as missing.
pub fn cmd_authority(env: &Env) -> Result<(), CliError> {
    let dir = env.home.join("standards");
    let listed = read_manifest(&env.home).is_some_and(|m| m.contains_key("standards/authority.md"));
    let path = dir.join(if listed {
        "authority.md"
    } else {
        "authority.default.md"
    });
    let text = if listed { whole_text(&path) } else { None }
        .or_else(|| whole_text(&dir.join("authority.default.md")));
    let text = text.ok_or_else(|| {
        CliError::Message(format!(
            "no {}; run npx --yes @pixelfactoryio/theway@latest install, then /reload-plugins",
            shown(&path)
        ))
    })?;
    print(&text);
    Ok(())
}

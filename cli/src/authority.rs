//! `theway authority`: the Authority rule to quote in agent prompts.

use std::path::Path;

use crate::init::read_manifest;
use crate::io::{read_text, shown, theway_home};
use crate::output::{error, print};

/// The text of a file without its trailing blank lines, ending with one newline; `None` when it cannot be read or
/// holds only white space.
fn whole_text(path: &Path) -> Option<String> {
    let text = read_text(path)?;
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
pub fn cmd_authority() -> i32 {
    let home = theway_home();
    let dir = home.join("standards");
    let listed = read_manifest(&home).is_some_and(|m| m.contains_key("standards/authority.md"));
    let path = dir.join(if listed {
        "authority.md"
    } else {
        "authority.default.md"
    });
    let text = if listed { whole_text(&path) } else { None }
        .or_else(|| whole_text(&dir.join("authority.default.md")));
    match text {
        None => error(&format!(
            "no {}; run npx --yes @pixelfactoryio/theway@latest install, then /reload-plugins",
            shown(&path)
        )),
        Some(t) => {
            print(&t);
            0
        }
    }
}

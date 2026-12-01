//! The manifest install writes: the shipped files of the home and their versions.

use std::path::Path;

use crate::io::read_text;

const MANIFEST: &str = ".shipped.json";

/// The manifest of the previous install, `None` when it is missing, unreadable, not valid JSON or not an object.
pub fn read_manifest(home: &Path) -> Option<serde_json::Map<String, serde_json::Value>> {
    let text = read_text(&home.join(MANIFEST))?;
    match serde_json::from_str::<serde_json::Value>(&text).ok()? {
        serde_json::Value::Object(map) => Some(map),
        _ => None,
    }
}

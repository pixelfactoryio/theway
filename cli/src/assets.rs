//! The plugin files carried inside the binary, and the manifest of the shipped files an install wrote into the data
//! home.

use rust_embed::RustEmbed;
use std::collections::BTreeMap;
use std::path::Path;

use crate::io::{PathError, read_text, write_atomic};

/// The plugin's files, `plugin/` of the repository, carried inside the binary.
#[derive(RustEmbed)]
#[folder = "../plugin/"]
pub struct Plugin;

/// The manifest's file in the data home.
const MANIFEST: &str = ".shipped.json";

/// The shipped files an install wrote, by their path relative to the data home, with the SHA-256 of their shipped
/// bytes.
pub type Manifest = BTreeMap<String, String>;

/// The manifest of the previous install, `None` when it is missing, unreadable or not a JSON object of strings.
pub fn read_manifest(home: &Path) -> Option<Manifest> {
    serde_json::from_str(&read_text(&home.join(MANIFEST)).ok()?).ok()
}

/// Writes the manifest of this install into `home`.
pub fn write_manifest(home: &Path, manifest: &Manifest) -> Result<(), PathError> {
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(manifest).unwrap_or_default()
    );
    write_atomic(&home.join(MANIFEST), text.as_bytes(), None)
}

/// The bytes of the embedded `home/<rel>`, empty when the plugin does not ship it.
pub fn shipped(rel: &str) -> Vec<u8> {
    Plugin::get(&format!("home/{rel}"))
        .map(|f| f.data.into_owned())
        .unwrap_or_default()
}

/// The names of the files the plugin ships directly in `home/<dir>/` with the extension `ext`, in byte order.
pub fn shipped_names(dir: &str, ext: &str) -> Vec<String> {
    let prefix = format!("home/{dir}/");
    let mut names: Vec<String> = Plugin::iter()
        .filter_map(|path| {
            let name = path.strip_prefix(&prefix)?;
            (!name.contains('/') && name.ends_with(ext)).then(|| name.to_string())
        })
        .collect();
    names.sort();
    names
}

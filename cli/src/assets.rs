//! The plugin files carried inside the binary, and the manifest of the shipped files an install wrote into the data
//! home.

use rust_embed::RustEmbed;
use std::collections::BTreeMap;
use std::path::Path;

use crate::io::read_text;

/// The plugin's files, `plugin/` of the repository, carried inside the binary; read only through this module.
#[derive(RustEmbed)]
#[folder = "../plugin/"]
struct Plugin;

/// The manifest's file in the data home.
pub const MANIFEST: &str = ".shipped.json";

/// The shipped files an install wrote, by their path relative to the data home, with the SHA-256 of their shipped
/// bytes.
pub type Manifest = BTreeMap<String, String>;

/// The manifest of the previous install, `None` when it is missing, unreadable or not a JSON object of strings.
pub fn read_manifest(home: &Path) -> Option<Manifest> {
    serde_json::from_str(&read_text(&home.join(MANIFEST)).ok()?).ok()
}

/// The text of the manifest file.
pub fn manifest_text(manifest: &Manifest) -> String {
    format!(
        "{}\n",
        serde_json::to_string_pretty(manifest).unwrap_or_default()
    )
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

/// The embedded files whose first path segment is one of `dirs`, each with its path relative to `plugin/` (`/`
/// separated) and its bytes, in the embedding's order.
pub fn plugin_files(dirs: &[&str]) -> Vec<(String, Vec<u8>)> {
    Plugin::iter()
        .filter(|path| {
            path.split('/')
                .next()
                .is_some_and(|top| dirs.contains(&top))
        })
        .filter_map(|path| {
            let file = Plugin::get(&path)?;
            Some((path.into_owned(), file.data.into_owned()))
        })
        .collect()
}

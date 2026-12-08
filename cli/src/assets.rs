//! The plugin files carried inside the binary.

use rust_embed::RustEmbed;

/// The plugin's files, `plugin/` of the repository, carried inside the binary; read only through this module.
#[derive(RustEmbed)]
#[folder = "../plugin/"]
struct Plugin;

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

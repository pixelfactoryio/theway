//! The named files the resolver reads: where they are looked for and which names a folder holds.

use std::path::{Path, PathBuf};

use crate::ids::is_name;
use crate::io::{Overlay, is_file_in, md_files, read_names, shown};
use crate::project::project_dir;

/// The kinds of named files the resolver reads: workflows as `.yaml`, prompts as `.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Workflows,
    Prompts,
}

impl Kind {
    /// The folder name of the kind.
    pub fn folder(self) -> &'static str {
        match self {
            Kind::Workflows => "workflows",
            Kind::Prompts => "prompts",
        }
    }

    /// The extension of the kind's files.
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Workflows => ".yaml",
            Kind::Prompts => ".md",
        }
    }
}

/// The project folder and the global folder of `kind`; the global folder alone for the `None` key (the global
/// context).
pub fn dirs_of(home: &Path, key: Option<&str>, kind: Kind) -> Vec<PathBuf> {
    match key {
        None => vec![home.join(kind.folder())],
        Some(k) => vec![
            project_dir(home, k).join(kind.folder()),
            home.join(kind.folder()),
        ],
    }
}

/// The folders searched for `kind`, for an error line: `<project dir> or <global dir>`, or `<global dir>` for
/// `None`.
pub fn searched(home: &Path, key: Option<&str>, kind: Kind) -> String {
    dirs_of(home, key, kind)
        .iter()
        .map(|d| shown(d))
        .collect::<Vec<_>>()
        .join(" or ")
}

/// The file of `name` of `kind`: the project one if it is a file, else the global one, else `None` (the global one
/// only for the `None` key); a path the overlay holds is a file when its value is `Some`.
pub fn file_of(
    home: &Path,
    key: Option<&str>,
    kind: Kind,
    name: &str,
    overlay: Option<&Overlay>,
) -> Option<PathBuf> {
    dirs_of(home, key, kind)
        .into_iter()
        .map(|dir| dir.join(format!("{name}{}", kind.ext())))
        .find(|path| is_file_in(path, overlay))
}

/// The valid names of the regular `kind` files directly in `dir`, `.default` copies left out, sorted; `rejected` is
/// called, in sorted order, with the path of each such file whose stem is not a valid name. The overlay adds the
/// paths in `dir` it holds with `Some`, and removes those it holds with `None`.
pub fn names_in(
    dir: &Path,
    kind: Kind,
    mut rejected: Option<&mut dyn FnMut(&Path)>,
    overlay: Option<&Overlay>,
) -> Vec<String> {
    let mut entries = match kind {
        Kind::Prompts => md_files(dir, true),
        Kind::Workflows => read_names(dir).unwrap_or_default(),
    };
    if let Some(o) = overlay {
        for path in o.keys() {
            if path.parent() == Some(dir)
                && let Some(base) = path.file_name().map(|b| b.to_string_lossy().into_owned())
                && !entries.contains(&base)
            {
                entries.push(base);
            }
        }
    }
    entries.sort();
    let ext = kind.ext();
    let mut out = Vec::new();
    for n in entries {
        if !n.ends_with(ext)
            || n.ends_with(&format!(".default{ext}"))
            || !is_file_in(&dir.join(&n), overlay)
        {
            continue;
        }
        let stem = &n[..n.len() - ext.len()];
        if is_name(stem) {
            out.push(stem.to_string());
        } else if let Some(r) = rejected.as_mut() {
            r(&dir.join(&n));
        }
    }
    out.sort();
    out
}

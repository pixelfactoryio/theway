//! The projects of a home as the dashboard lists them: key, label, number of active changes and folder.

use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use crate::ids::{ProjectKey, key_of};
use crate::io::{is_dir, read_names, shown};
use crate::project::recorded_root;
use crate::store::ChangeStore;

use super::context::Ctx;

/// The subfolder names of `dir`; none when it cannot be read.
fn subfolders(dir: &Path) -> Vec<String> {
    read_names(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| is_dir(&dir.join(n)))
        .collect()
}

/// The folders `folder_of` found in this process, by project key.
pub(super) static FOUND: LazyLock<Mutex<HashMap<ProjectKey, PathBuf>>> =
    LazyLock::new(Mutex::default);

/// The folder whose project key is `key`, as `walk_from_root` finds it. A found folder is kept for the process and
/// used again while it is still a folder; once it is not, it is dropped and the walk runs again. `None` is not
/// kept, so a folder made later is found on the next call.
pub fn folder_of(key: &ProjectKey) -> Option<PathBuf> {
    let found = || FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = found().get(key).cloned();
    if let Some(folder) = kept {
        if is_dir(&folder) {
            return Some(folder);
        }
        found().remove(key);
    }
    let folder = walk_from_root(key)?;
    found().insert(key.clone(), folder.clone());
    Some(folder)
}

/// The folder whose project key is `key`, found depth first from `/`: at each level, the subfolders whose `-` + key
/// of their name starts what is left of the key, longest match first, backtracking to the next shorter one when a
/// branch ends before the key is used up. `None` when no folder uses it all. On Windows, a drive key (`C--Users-x`)
/// starts at its drive root (`C:\`) with the rest (`-Users-x`).
fn walk_from_root(key: &ProjectKey) -> Option<PathBuf> {
    let key = key.as_str();
    let bytes = key.as_bytes();
    let drive =
        cfg!(windows) && bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && &key[1..3] == "--";
    if drive {
        walk(&PathBuf::from(format!("{}:\\", &key[..1])), &key[2..])
    } else {
        walk(Path::new("/"), key)
    }
}

fn walk(dir: &Path, rest: &str) -> Option<PathBuf> {
    if rest.is_empty() {
        return Some(dir.to_path_buf());
    }
    let mut matches: Vec<(String, String)> = subfolders(dir)
        .into_iter()
        .map(|name| {
            let part = format!("-{}", key_of(&name));
            (name, part)
        })
        .filter(|(_, part)| rest.starts_with(part.as_str()))
        .collect();
    matches.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    matches
        .into_iter()
        .find_map(|(name, part)| walk(&dir.join(&name), &rest[part.len()..]))
}

/// The fallback label of each key: the key without the longest prefix all keys share that ends in `-`; with one key,
/// the key without its leading `-`. A label that would be empty is the key.
fn prefix_labels(keys: &[ProjectKey]) -> Vec<String> {
    if let [only] = keys {
        let only = only.as_str();
        let label = only.strip_prefix('-').unwrap_or(only);
        return vec![if label.is_empty() {
            only.to_string()
        } else {
            label.to_string()
        }];
    }
    let mut common: &str = keys.first().map_or("", ProjectKey::as_str);
    for key in keys {
        while !key.as_str().starts_with(common) {
            common = &common[..common.len() - 1];
        }
    }
    let cut = common.rfind('-').map_or(0, |i| i + 1);
    keys.iter()
        .map(|key| {
            let key = key.as_str();
            let label = &key[cut.min(key.len())..];
            if label.is_empty() {
                key.to_string()
            } else {
                label.to_string()
            }
        })
        .collect()
}

/// True when `folder` is its own root (`/`, or a drive root such as `C:\` on Windows): it counts as no folder.
fn is_root(folder: &Path) -> bool {
    folder.parent().is_none()
}

/// The label of each key: the name of its project's folder; the fallback label when the folder is not found, is a
/// root, or another project's folder has the same name.
fn labels(keys: &[ProjectKey], found: &HashMap<ProjectKey, Option<PathBuf>>) -> Vec<String> {
    let fallback = prefix_labels(keys);
    let names: Vec<Option<String>> = keys
        .iter()
        .map(|key| match found.get(key).cloned().flatten() {
            Some(folder) if !is_root(&folder) => {
                folder.file_name().map(|n| n.to_string_lossy().into_owned())
            }
            _ => None,
        })
        .collect();
    keys.iter()
        .enumerate()
        .map(|(i, _)| match &names[i] {
            Some(name) if names.iter().filter(|n| n.as_ref() == Some(name)).count() == 1 => {
                name.clone()
            }
            _ => fallback[i].clone(),
        })
        .collect()
}

/// The folder of a project: the root its `root` file records when that is a folder, else the one `folder_of` finds.
fn folder_in(ctx: &Ctx, key: &ProjectKey) -> Option<PathBuf> {
    match recorded_root(&ctx.home, key) {
        Some(recorded) if is_dir(Path::new(&recorded)) => Some(PathBuf::from(recorded)),
        _ => folder_of(key),
    }
}

/// Every project of a home, sorted by key, with its label, its number of active changes and its folder.
pub fn projects(ctx: &Ctx) -> Vec<Json> {
    let keys = ctx.store.project_keys();
    let found: HashMap<ProjectKey, Option<PathBuf>> = keys
        .iter()
        .map(|k| (k.clone(), folder_in(ctx, k)))
        .collect();
    let names = labels(&keys, &found);
    keys.iter()
        .enumerate()
        .map(|(i, key)| {
            let path = found
                .get(key)
                .cloned()
                .flatten()
                .filter(|f| !is_root(f))
                .map(|f| shown(&f));
            json!({
                "key": key,
                "label": names[i],
                "active": ctx.store.active_ids(key).map_or(0, |ids| ids.len()),
                "path": path,
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

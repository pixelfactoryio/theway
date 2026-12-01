//! The data home install writes: the shipped config, standards, templates, workflows and prompts, and the manifest of
//! their versions.

use std::fs;
use std::path::Path;

use serde_json::{Map, Value as Json};

use crate::install::Plugin;
use crate::io::{PathError, read_text, shown, write_atomic};
use crate::language::parse_prompt_file;
use crate::language_schema::VERSION;
use crate::store::files::sha256;
use crate::yaml_text::{Value, parse_yaml};

const MANIFEST: &str = ".shipped.json";

/// A shipped folder, relative to the plugin's `home/` and to the data home, with the extension of its files and, for
/// a folder shared with the user's own files, the noun a kept file becomes one of.
struct ShippedDir {
    dir: &'static str,
    ext: &'static str,
    shared: Option<&'static str>,
}

const SHIPPED_DIRS: [ShippedDir; 4] = [
    ShippedDir {
        dir: "standards",
        ext: ".md",
        shared: Some("standards"),
    },
    ShippedDir {
        dir: "templates",
        ext: ".md",
        shared: None,
    },
    ShippedDir {
        dir: "workflows",
        ext: ".yaml",
        shared: Some("workflows"),
    },
    ShippedDir {
        dir: "prompts",
        ext: ".md",
        shared: Some("prompts"),
    },
];

type Manifest = Map<String, Json>;

/// The manifest of the previous install, `None` when it is missing, unreadable, not valid JSON or not an object.
pub fn read_manifest(home: &Path) -> Option<Manifest> {
    let text = read_text(&home.join(MANIFEST))?;
    match serde_json::from_str::<Json>(&text).ok()? {
        Json::Object(map) => Some(map),
        _ => None,
    }
}

fn write_manifest(home: &Path, manifest: &Manifest) -> Result<(), PathError> {
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(manifest).unwrap_or_default()
    );
    write_atomic(&home.join(MANIFEST), text.as_bytes(), None)
}

/// The bytes of the embedded `home/<rel>`, empty when the plugin does not ship it.
fn shipped(rel: &str) -> Vec<u8> {
    Plugin::get(&format!("home/{rel}"))
        .map(|f| f.data.into_owned())
        .unwrap_or_default()
}

/// The names of the files the plugin ships directly in `home/<dir>/` with the extension `ext`, in byte order.
fn shipped_names(dir: &str, ext: &str) -> Vec<String> {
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

fn read(path: &Path) -> Result<Vec<u8>, PathError> {
    fs::read(path).map_err(|e| PathError::new(path, e))
}

fn write(path: &Path, data: &[u8]) -> Result<(), PathError> {
    fs::write(path, data).map_err(|e| PathError::new(path, e))
}

/// Removes the file at `path`; a missing one is not an error.
fn remove_file_force(path: &Path) -> Result<(), PathError> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(PathError::new(path, e)),
        _ => Ok(()),
    }
}

/// `<rel>.bak` when it is free or already holds `current`, else the first free `<rel>.bak.<n>`.
fn backup_path(home: &Path, rel: &str, current: &[u8]) -> String {
    let bak = format!("{rel}.bak");
    let at = home.join(&bak);
    if !at.exists() || fs::read(&at).is_ok_and(|b| b == current) {
        return bak;
    }
    (1..)
        .map(|n| format!("{bak}.{n}"))
        .find(|name| !home.join(name).exists())
        .unwrap_or(bak)
}

/// Retires the files the previous manifest lists under `<dir>/`, except the names `skip` holds: a file that is gone
/// is passed over, an unedited one is removed, an edited one is kept with `Kept your edited <rel>: <why>`.
fn retire_listed(
    home: &Path,
    previous: Option<&Manifest>,
    dir: &str,
    why: &str,
    out: &mut Vec<String>,
    skip: &dyn Fn(&str) -> bool,
) -> Result<(), PathError> {
    let prefix = format!("{dir}/");
    for (rel, hash) in previous.into_iter().flatten() {
        let Some(name) = rel.strip_prefix(&prefix) else {
            continue;
        };
        if skip(name) {
            continue;
        }
        let path = home.join(rel);
        if !path.exists() {
            continue;
        }
        if matches!(hash, Json::String(h) if *h == sha256(&read(&path)?)) {
            fs::remove_file(&path).map_err(|e| PathError::new(&path, e))?;
            out.push(format!("Removed {rel}: theway no longer ships it\n"));
        } else {
            out.push(format!("Kept your edited {rel}: {why}\n"));
        }
    }
    Ok(())
}

/// True when a workflow file's text parses as a map whose `version` is the current one.
fn is_current_version(text: &str) -> bool {
    matches!(parse_yaml(text), Ok(root @ Value::Map(_)) if matches!(root.get("version"), Some(Value::Str(v)) if v == VERSION))
}

/// The line that follows "Kept your edited <dir>/<name>" when the kept file will no longer work: a workflow that is
/// not the current version, or a prompt with no header whose shipped version has one; else `None`.
fn stale_kept(dir: &str, name: &str, current: &[u8], shipped: &[u8]) -> Option<String> {
    if dir == "workflows" && !is_current_version(&String::from_utf8_lossy(current)) {
        let stem = name.strip_suffix(".yaml").unwrap_or(name);
        return Some(format!(
            "workflows/{name} is not a {VERSION} file, so theway does not read it: rewrite it from workflows/{stem}.default.yaml"
        ));
    }
    if dir == "prompts"
        && parse_prompt_file(&String::from_utf8_lossy(current))
            .header
            .is_none()
        && parse_prompt_file(&String::from_utf8_lossy(shipped))
            .header
            .is_some()
    {
        let stem = name.strip_suffix(".md").unwrap_or(name);
        return Some(format!(
            "prompts/{name} has no header, so the workflows that use it fail: merge your edits into prompts/{stem}.default.md and replace it"
        ));
    }
    None
}

/// Writes the shipped standards, templates, workflows and prompts into `home`: a file the user has not edited is
/// updated, an edited one is kept and the shipped version goes next to it as `<stem>.default.<ext>`.
/// `standards/`, `workflows/` and `prompts/` are shared with the user's own files: a user file with a shipped name is
/// kept, a file theway stops shipping is removed when unedited, and an orphan `.default.<ext>` copy is removed.
fn copy_shipped(home: &Path, out: &mut Vec<String>) -> Result<(), PathError> {
    let previous = read_manifest(home);
    let mut manifest = Manifest::new();
    for ShippedDir { dir, ext, shared } in &SHIPPED_DIRS {
        let folder = home.join(dir);
        fs::create_dir_all(&folder).map_err(|e| PathError::new(&folder, e))?;
        let names = shipped_names(dir, ext);
        let default_ext = format!(".default{ext}");
        for name in &names {
            let rel = format!("{dir}/{name}");
            let dst = home.join(&rel);
            let shipped = shipped(&rel);
            let old = match previous.as_ref().and_then(|p| p.get(&rel)) {
                Some(Json::String(h)) => Some(h.as_str()),
                _ => None,
            };
            let stem = name.strip_suffix(ext).unwrap_or(name);
            let sibling = format!("{dir}/{stem}{default_ext}");
            let mut remove_sibling = true;
            let mut record = true;
            if !dst.exists() {
                write_atomic(&dst, &shipped, None)?;
            } else {
                let current = read(&dst)?;
                if current != shipped {
                    if old.is_some_and(|h| sha256(&current) == h) {
                        write_atomic(&dst, &shipped, None)?;
                    } else if old.is_some()
                        || (shared.is_some()
                            && previous.is_none()
                            && rel != "standards/authority.md")
                    {
                        // Without a manifest, an `authority.md` is the user's own: theway first shipped it long
                        // after `.shipped.json`.
                        remove_sibling = false;
                        write_atomic(&home.join(&sibling), &shipped, None)?;
                        out.push(format!(
                            "Kept your edited {rel} (shipped version: {sibling})\n"
                        ));
                        if let Some(stale) = stale_kept(dir, name, &current, &shipped) {
                            out.push(format!("{stale}\n"));
                        }
                        if (*dir == "standards" || *dir == "prompts")
                            && String::from_utf8_lossy(&current).contains("tasks.md")
                        {
                            out.push(format!(
                                "{rel} still names tasks.md: theway now keeps tasks in change.yaml; compare it with {sibling}\n"
                            ));
                        }
                    } else if shared.is_some() {
                        remove_sibling = false;
                        record = false;
                        write_atomic(&home.join(&sibling), &shipped, None)?;
                        out.push(format!(
                            "Kept your {rel}: theway now ships a file with that name (its version: {sibling})\n"
                        ));
                    } else {
                        remove_sibling = false;
                        let bak = backup_path(home, &rel, &current);
                        write(&home.join(&bak), &current)?;
                        write_atomic(&dst, &shipped, None)?;
                        out.push(format!(
                            "Replaced {rel}; your previous version is in {bak}\n"
                        ));
                    }
                }
            }
            if remove_sibling {
                remove_file_force(&home.join(&sibling))?;
            }
            if record {
                manifest.insert(rel, Json::String(sha256(&shipped)));
            }
        }
        if let Some(noun) = shared {
            let why = format!("theway no longer ships it, so it is now one of your {noun}");
            let skip = |name: &str| names.iter().any(|n| n == name);
            retire_listed(home, previous.as_ref(), dir, &why, out, &skip)?;
            let entries = fs::read_dir(&folder).map_err(|e| PathError::new(&folder, e))?;
            for entry in entries {
                let entry = entry.map_err(|e| PathError::new(&folder, e))?;
                let file = entry.file_name().to_string_lossy().into_owned();
                let is_file = entry.file_type().is_ok_and(|t| t.is_file());
                let Some(stem) = file.strip_suffix(default_ext.as_str()) else {
                    continue;
                };
                if !is_file {
                    continue;
                }
                if !names.iter().any(|n| *n == format!("{stem}{ext}")) {
                    remove_file_force(&folder.join(&file))?;
                }
            }
        }
    }
    write_manifest(home, &manifest)
}

/// The shipped config text with the `    enabled: false` line directly after `  <key>:` turned on for each key in
/// `enabled`.
fn enable_standards(text: &str, enabled: &[String]) -> String {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    for i in 0..lines.len().saturating_sub(1) {
        if lines[i + 1] != "    enabled: false" {
            continue;
        }
        if enabled.iter().any(|key| lines[i] == format!("  {key}:")) {
            lines[i + 1] = "    enabled: true".to_string();
        }
    }
    lines.join("\n")
}

/// What `init` did: its progress lines, each with its newline, and the error that stopped it, after the lines
/// written before it.
pub struct Initialized {
    pub lines: Vec<String>,
    pub error: Option<String>,
}

fn init_files(home: &Path, enabled: &[String], lines: &mut Vec<String>) -> Result<(), PathError> {
    fs::create_dir_all(home).map_err(|e| PathError::new(home, e))?;
    let config = shipped("config.yaml");
    write(&home.join("config.default.yaml"), &config)?;
    let target = home.join("config.yaml");
    if target.exists() {
        lines.push(
            "Kept existing config.yaml (shipped defaults: config.default.yaml)\n".to_string(),
        );
    } else if enabled.is_empty() {
        write(&target, &config)?;
    } else {
        let text = enable_standards(&String::from_utf8_lossy(&config), enabled);
        write(&target, text.as_bytes())?;
    }
    copy_shipped(home, lines)
}

/// Copies the shipped config, standards, templates, workflows and prompts of the embedded plugin into `home`; a new
/// `config.yaml` has the `enabled` standards on.
pub fn init(home: &Path, enabled: &[String]) -> Initialized {
    let mut lines = Vec::new();
    if let Err(e) = init_files(home, enabled, &mut lines) {
        return Initialized {
            lines,
            error: Some(e.to_string()),
        };
    }
    lines.push(format!("Initialized {}\n", shown(home)));
    Initialized { lines, error: None }
}

//! The permission rules of `settings.json`: their paths, and reading and writing the settings file.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value as Json};

use crate::install::disk::{access_write, cannot_write, dirname, nearest_existing};
use crate::install::env::InstallEnv;
use crate::install::{InstallError, WINDOWS};
use crate::io::{PathError, create_dir_all, resolve_path, shown, write_atomic};

/// `~/.theway` when `home` is the default home, else its absolute path.
fn shown_home(home: &Path, ienv: &InstallEnv) -> String {
    if home == ienv.user.default_home {
        "~/.theway".to_string()
    } else {
        shown(home)
    }
}

/// An absolute path as a permission-rule path: `/<abs>` (`//data/tw`); on Windows, Claude Code's POSIX form of a
/// drive path, `//<drive>/<rest>` (`C:\Users\a\theway` is `//c/Users/a/theway`).
pub(super) fn rule_path(abs: &str, windows: bool) -> String {
    if !windows {
        return format!("/{abs}");
    }
    let mut chars = abs.chars();
    let drive = chars
        .next()
        .map(|c| c.to_lowercase().collect::<String>())
        .unwrap_or_default();
    chars.next();
    format!("//{drive}{}", chars.as_str().replace('\\', "/"))
}

/// `<home>` as a permission-rule root: `~/.theway`, or `rule_path` of a custom home.
fn rule_root(home: &Path, ienv: &InstallEnv) -> String {
    let at = shown_home(home, ienv);
    if at.starts_with("~/") {
        at
    } else {
        rule_path(&at, WINDOWS)
    }
}

/// The rules that name a data home: reading it.
fn home_rules(home: &Path, ienv: &InstallEnv) -> Vec<String> {
    vec![format!("Read({}/**)", rule_root(home, ienv))]
}

/// The allow rules for a data home: the CLI on `PATH` and reading the home.
pub(super) fn rules(home: &Path, ienv: &InstallEnv) -> Vec<String> {
    let mut all = vec!["Bash(theway:*)".to_string()];
    all.extend(home_rules(home, ienv));
    all
}

pub(super) type Settings = Map<String, Json>;

/// A settings file as read: its settings (`{}` when absent), not valid settings JSON, or why it cannot be read.
enum SettingsRead {
    Settings(Settings),
    Invalid,
    Unreadable(String),
}

fn read_settings(path: &Path) -> SettingsRead {
    if !path.exists() {
        return SettingsRead::Settings(Settings::new());
    }
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return SettingsRead::Unreadable(e.to_string()),
    };
    let Ok(Json::Object(data)) = serde_json::from_str::<Json>(&text) else {
        return SettingsRead::Invalid;
    };
    match data.get("permissions") {
        None => {}
        Some(Json::Object(perms)) => {
            if perms.get("allow").is_some_and(|a| !a.is_array()) {
                return SettingsRead::Invalid;
            }
        }
        Some(_) => return SettingsRead::Invalid,
    }
    SettingsRead::Settings(data)
}

/// Why the settings file at `path` cannot be used, before anything was written.
fn refuse_settings(path: &Path, read: &SettingsRead) -> String {
    match read {
        SettingsRead::Unreadable(reason) => {
            format!("cannot read {}: {reason}; nothing was changed", shown(path))
        }
        _ => format!(
            "{} is not valid settings JSON; nothing was changed",
            shown(path)
        ),
    }
}

/// Where writing `path` lands: the end of its symlink chain (even a missing file), resolved against `cwd`, or why it
/// cannot be written.
fn settings_target(path: &Path, cwd: Option<&Path>) -> Result<PathBuf, String> {
    let mut target = path.to_path_buf();
    let mut seen = HashSet::new();
    // A missing file ends the chain.
    while let Ok(meta) = fs::symlink_metadata(&target) {
        if !meta.file_type().is_symlink() {
            break;
        }
        if seen.contains(&target) || seen.len() >= 40 {
            return Err("it is a symlink loop".to_string());
        }
        seen.insert(target.clone());
        let Ok(link) = fs::read_link(&target) else {
            break;
        };
        target = resolve_path(&dirname(&target).join(link), cwd);
    }
    // write_settings creates the missing folders, so the nearest existing one must be writable.
    let dir = nearest_existing(&dirname(&target));
    if access_write(&dir).is_err() {
        return Err(format!("{} is not writable", shown(&dir)));
    }
    Ok(target)
}

/// Where writing the settings file at `path` lands and what it holds (`{}` when absent), or the refusal.
pub(super) fn settings_of(
    path: &Path,
    cwd: Option<&Path>,
) -> Result<(PathBuf, Settings), InstallError> {
    let target =
        settings_target(path, cwd).map_err(|e| InstallError::Refused(cannot_write(path, &e)))?;
    match read_settings(&target) {
        SettingsRead::Settings(s) => Ok((target, s)),
        read => Err(InstallError::Refused(refuse_settings(path, &read))),
    }
}

/// Writes `settings` to `target` (a resolved settings target), keeping its mode, `0600` when new.
pub(super) fn write_settings(target: &Path, settings: &Settings) -> Result<(), PathError> {
    create_dir_all(&dirname(target))?;
    let mode = if target.exists() {
        file_mode(target)?
    } else {
        0o600
    };
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(settings).unwrap_or_default()
    );
    write_atomic(target, text.as_bytes(), Some(mode))
}

#[cfg(unix)]
fn file_mode(path: &Path) -> Result<u32, PathError> {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o777)
        .map_err(|e| PathError::new(path, e))
}

#[cfg(not(unix))]
fn file_mode(_path: &Path) -> Result<u32, PathError> {
    Ok(0o600)
}

/// The settings with the rules of `home` added and the read rules of the recorded home dropped; `None` when they
/// hold exactly those already.
pub(super) fn with_rules(settings: &Settings, home: &Path, ienv: &InstallEnv) -> Option<Settings> {
    let perms = match settings.get("permissions") {
        Some(Json::Object(p)) => p.clone(),
        _ => Map::new(),
    };
    let allow = match perms.get("allow") {
        Some(Json::Array(a)) => a.clone(),
        _ => vec![],
    };
    // The rules of the previous home when the home changed.
    let current = rules(home, ienv);
    let stale: Vec<String> = home_rules(&ienv.recorded, ienv)
        .into_iter()
        .filter(|r| !current.contains(r))
        .collect();
    let kept: Vec<Json> = allow
        .iter()
        .filter(|r| !matches!(r, Json::String(s) if stale.contains(s)))
        .cloned()
        .collect();
    let missing: Vec<Json> = current
        .iter()
        .filter(|r| !kept.iter().any(|k| matches!(k, Json::String(s) if s == *r)))
        .map(|r| Json::String(r.clone()))
        .collect();
    if missing.is_empty() && kept.len() == allow.len() {
        return None;
    }
    let mut perms = perms;
    perms.insert(
        "allow".to_string(),
        Json::Array(kept.into_iter().chain(missing).collect()),
    );
    let mut settings = settings.clone();
    settings.insert("permissions".to_string(), Json::Object(perms));
    Some(settings)
}

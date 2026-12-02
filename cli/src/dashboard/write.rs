//! The dashboard's writes: a file saved or created under `<home>/workflows`, `<home>/prompts` or the same two folders
//! of a project, the text it replaces kept as a version under `<home>/history/`, and those versions listed, read and
//! restored; a file of an active change saved in place; and the sidebar's settings, `<home>/dashboard.json`, read and
//! written. Every path is built from a listed project key, a listed change, a listed file name, a name matching the
//! name rule and a version id matching its pattern, never taken from the request.

use axum::http::StatusCode;
use regex::Regex;
use serde_json::{Value as Json, json};
use similar::{Algorithm, ChangeTag, TextDiff};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, PoisonError};

use crate::io::{PathError, is_file, read_bytes, read_names, write_atomic};
use crate::output::warning;
use crate::step_files::Kind;
use crate::store::files::sha256;
use crate::store::{ChangeRef, ChangeStore, WriteResult};
use crate::text::escaped;

use super::context::{Answer, Ctx, known_project, unknown_project};
use super::files::{abs_path, cannot_read, refused};
use super::requests::{Settings, decode};

/// How many versions a file keeps: the newest.
const KEPT: usize = 20;

/// A version's file name: `YYYYMMDDTHHMMSSmmmZ-<first 12 hex characters of the text's SHA-256>`.
static VERSION_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d{4})(\d{2})(\d{2})T(\d{2})(\d{2})(\d{2})(\d{3})Z-[0-9a-f]{12}$")
        .expect("VERSION_ID")
});

/// The answer to a write that failed with `e`.
fn cannot_write(e: &dyn std::fmt::Display) -> Answer {
    let message = format!("cannot write: {e}");
    Answer::failed(&message, message.clone())
}

/// The 409 answer to a write whose base is not the file's current `version`.
fn conflict(error: &str, version: Option<&str>) -> Answer {
    Answer::with(
        StatusCode::CONFLICT,
        json!({ "error": error, "version": version }),
    )
}

/// The folder of a file's versions: `<home>/history/global/<kind>/<name>` or
/// `<home>/history/projects/<key>/<kind>/<name>`.
fn history_dir(ctx: &Ctx, kind: Kind, project: Option<&str>, name: &str) -> PathBuf {
    let base = ctx.home.join("history");
    match project {
        None => base.join("global").join(kind.folder()).join(name),
        Some(p) => base.join("projects").join(p).join(kind.folder()).join(name),
    }
}

/// The version ids of a folder, newest first: its files whose name matches the pattern.
fn version_ids(dir: &Path) -> Vec<String> {
    let mut ids: Vec<String> = read_names(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| VERSION_ID.is_match(n) && is_file(&dir.join(n)))
        .collect();
    ids.sort();
    ids.reverse();
    ids
}

/// A version id's time stamp: `YYYYMMDDTHHMMSSmmmZ` of a time.
fn stamp_of(at: jiff::Timestamp) -> String {
    let t = at.to_zoned_datetime(jiff::tz::TimeZone::UTC).datetime();
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}{:03}Z",
        t.year(),
        t.month(),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.subsec_nanosecond() / 1_000_000
    )
}

/// The time a version id names.
fn date_of(id: &str) -> Option<jiff::Timestamp> {
    let m = VERSION_ID.captures(id)?;
    format!(
        "{}-{}-{}T{}:{}:{}.{}Z",
        &m[1], &m[2], &m[3], &m[4], &m[5], &m[6], &m[7]
    )
    .parse()
    .ok()
}

/// Keeps `text` as the newest version of the file and returns its path. The time is now, or 1ms after the newest
/// version when now falls in the same millisecond or earlier, so the names keep the order of the saves.
fn keep_version(dir: &Path, text: &[u8]) -> Result<PathBuf, PathError> {
    fs::create_dir_all(dir).map_err(|e| PathError::new(dir, e))?;
    let mut at = jiff::Timestamp::now();
    if let Some(newest) = version_ids(dir).first().and_then(|id| date_of(id))
        && newest.as_millisecond() >= at.as_millisecond()
    {
        at = newest + jiff::SignedDuration::from_millis(1);
    }
    let path = dir.join(format!("{}-{}", stamp_of(at), &sha256(text)[..12]));
    write_atomic(&path, text, None)?;
    Ok(path)
}

/// Drops all but the `KEPT` newest versions of a history folder.
fn prune_versions(dir: &Path) {
    for old in version_ids(dir).into_iter().skip(KEPT) {
        let _ = fs::remove_file(dir.join(old));
    }
}

/// Writes `text` to the file `name` of `kind` in the global folder (`None`) or the project's own, when its current
/// version is `base` (`None`: the file is absent). The `base` check comes first; the same text writes nothing and
/// keeps no version; otherwise the replaced text is kept as a version and the file written atomically, its folder
/// created when missing. Old versions are pruned only after the write lands; a failed write removes the version it
/// kept and answers 500.
pub fn write_file(
    ctx: &Ctx,
    kind: Kind,
    project: Option<&str>,
    name: &str,
    text: &str,
    base: Option<&str>,
) -> Answer {
    if let Some(r) = refused(ctx, project, name) {
        return r;
    }
    write_checked(ctx, kind, project, name, text, base)
}

/// `write_file` once its project and name are checked. It holds the home's write lock from the read of the current
/// text to the write: with no `.await` inside, the base check and the write are one step for every handler.
fn write_checked(
    ctx: &Ctx,
    kind: Kind,
    project: Option<&str>,
    name: &str,
    text: &str,
    base: Option<&str>,
) -> Answer {
    let _held = ctx.writes.lock().unwrap_or_else(PoisonError::into_inner);
    let path = abs_path(ctx, kind, project, name);
    let current = if is_file(&path) {
        match fs::read(&path) {
            Ok(b) => Some(b),
            Err(e) => return cannot_read(&path, e),
        }
    } else {
        None
    };
    let version = current.as_deref().map(sha256);
    if base.is_none() && version.is_some() {
        return conflict("file exists", version.as_deref());
    }
    if version.as_deref() != base {
        return conflict("changed on disk", version.as_deref());
    }
    let bytes = text.as_bytes();
    if let (Some(v), Some(c)) = (&version, &current)
        && c.as_slice() == bytes
    {
        return Answer::ok(json!({ "version": v }));
    }
    let dir = history_dir(ctx, kind, project, name);
    let mut kept: Option<PathBuf> = None;
    let written = (|| -> Result<(), PathError> {
        if let Some(c) = &current {
            kept = Some(keep_version(&dir, c)?);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| PathError::new(parent, e))?;
        }
        write_atomic(&path, bytes, None)
    })();
    if let Err(e) = written {
        if let Some(k) = kept {
            let _ = fs::remove_file(k);
        }
        return cannot_write(&e);
    }
    if kept.is_some() {
        prune_versions(&dir);
    }
    Answer::ok(json!({ "version": sha256(bytes) }))
}

/// The lines added and removed from `older` to `newer`.
pub fn line_counts(older: &str, newer: &str) -> (usize, usize) {
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_lines(older, newer);
    let mut added = 0;
    let mut removed = 0;
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => added += 1,
            ChangeTag::Delete => removed += 1,
            ChangeTag::Equal => {}
        }
    }
    (added, removed)
}

/// `GET /api/<kind>/<file>/history`: the versions, newest first, each with its line counts against the one before it.
pub fn list_versions(ctx: &Ctx, kind: Kind, project: Option<&str>, name: &str) -> Answer {
    if let Some(r) = refused(ctx, project, name) {
        return r;
    }
    let dir = history_dir(ctx, kind, project, name);
    let ids = version_ids(&dir);
    let texts: Vec<String> = ids
        .iter()
        .map(|id| {
            read_bytes(&dir.join(id))
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default()
        })
        .collect();
    let versions: Vec<Json> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let older = texts.get(i + 1).map_or("", String::as_str);
            let (added, removed) = line_counts(older, &texts[i]);
            let at = date_of(id).map_or_else(String::new, |t| format!("{t:.3}"));
            json!({ "id": id, "at": at, "added": added, "removed": removed })
        })
        .collect();
    Answer::ok(json!({ "versions": versions }))
}

/// The text of the version `id`, or the answer refusing it.
fn version_text(
    ctx: &Ctx,
    kind: Kind,
    project: Option<&str>,
    name: &str,
    id: &str,
) -> Result<String, Answer> {
    if let Some(r) = refused(ctx, project, name) {
        return Err(r);
    }
    let dir = history_dir(ctx, kind, project, name);
    if !VERSION_ID.is_match(id) || !version_ids(&dir).iter().any(|v| v == id) {
        return Err(Answer::error(StatusCode::NOT_FOUND, "unknown version"));
    }
    let path = dir.join(id);
    fs::read(&path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|e| cannot_read(&path, e))
}

/// `GET /api/<kind>/<file>/history/:id`.
pub fn read_version(ctx: &Ctx, kind: Kind, project: Option<&str>, name: &str, id: &str) -> Answer {
    match version_text(ctx, kind, project, name, id) {
        Ok(text) => Answer::ok(json!({ "text": text })),
        Err(a) => a,
    }
}

/// `POST /api/<kind>/<file>/history/:id/restore`: the version's text written as `PUT` writes it, checked once.
pub fn restore_version(
    ctx: &Ctx,
    kind: Kind,
    project: Option<&str>,
    name: &str,
    id: &str,
    base: Option<&str>,
) -> Answer {
    match version_text(ctx, kind, project, name, id) {
        Ok(text) => write_checked(ctx, kind, project, name, &text, base),
        Err(a) => a,
    }
}

/// `PUT /api/projects/:key/changes/:id/files/:name`: writes `text` to the file `name` of the active change `id` when
/// its current version is `base`. `name` is `change.yaml` or one of the change's listed Markdown files, and must
/// exist. The `base` check comes first; the same text writes nothing; otherwise the store writes the file in place,
/// keeping its mode.
pub fn write_change_file(
    ctx: &Ctx,
    key: &str,
    id: &str,
    name: &str,
    text: &str,
    base: &str,
) -> Answer {
    let store = &ctx.store;
    if !known_project(ctx, key) {
        return unknown_project();
    }
    if !store
        .active_ids(key)
        .unwrap_or_default()
        .iter()
        .any(|a| a == id)
    {
        return Answer::error(StatusCode::NOT_FOUND, "unknown change");
    }
    let change = ChangeRef::Active(id.to_string());
    if !store.file_names(key, &change).iter().any(|n| n == name) {
        return Answer::error(StatusCode::NOT_FOUND, "unknown file");
    }
    match store.write_file(key, id, name, text.as_bytes(), base) {
        Ok(WriteResult::Conflict(None)) => Answer::failed(
            "cannot be read",
            format!("cannot be read: {name} of the change {id} of {key}"),
        ),
        Ok(WriteResult::Conflict(Some(v))) => conflict("changed on disk", Some(&v)),
        Ok(WriteResult::Written(v) | WriteResult::Unchanged(v)) => {
            Answer::ok(json!({ "version": v }))
        }
        Err(e) => cannot_write(&e),
    }
}

/// The settings of a home with no `dashboard.json`.
fn empty_settings() -> Settings {
    Settings {
        pinned: Vec::new(),
        groups: Vec::new(),
        recent: Vec::new(),
        dismissed: Vec::new(),
    }
}

/// `<home>/dashboard.json`, the sidebar's settings.
fn settings_path(ctx: &Ctx) -> PathBuf {
    ctx.home.join("dashboard.json")
}

/// `GET /api/dashboard`: the settings of `<home>/dashboard.json`; the empty settings when it is missing, and with a
/// `theway: warning:` line on stderr when it cannot be read, is not JSON or breaks a rule.
pub fn read_settings(ctx: &Ctx) -> Settings {
    let path = settings_path(ctx);
    if !is_file(&path) {
        return empty_settings();
    }
    let settings = read_bytes(&path)
        .and_then(|b| decode::<Settings>(&b).ok())
        .and_then(Settings::validate);
    if let Some(s) = settings {
        return s;
    }
    warning(&format!(
        "{} is not valid dashboard settings; the sidebar starts empty",
        escaped(&path.to_string_lossy())
    ));
    empty_settings()
}

/// `PUT /api/dashboard`: writes `settings` whole to `<home>/dashboard.json` and answers them; no version is kept.
pub fn write_settings(ctx: &Ctx, settings: Settings) -> Answer {
    let written = fs::create_dir_all(&ctx.home)
        .map_err(|e| PathError::new(&ctx.home, e))
        .and_then(|()| {
            let text = format!(
                "{}\n",
                serde_json::to_string_pretty(&settings).unwrap_or_default()
            );
            write_atomic(&settings_path(ctx), text.as_bytes(), None)
        });
    match written {
        Ok(()) => Answer::ok(json!(settings)),
        Err(e) => cannot_write(&e),
    }
}

#[cfg(test)]
mod tests;

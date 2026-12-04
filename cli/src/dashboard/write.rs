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

use crate::ids::{ChangeId, ProjectKey, StepFileName};
use crate::io::{
    PathError, create_dir_all, is_file, read_bytes, read_names, remove_file, write_atomic,
};
use crate::output::warning;
use crate::store::files::sha256;
use crate::store::{ChangeStore, StoreCode, WriteResult};
use crate::text::escaped;

use super::context::{Answer, Ctx};
use super::files::{abs_path, cannot_read};
use super::requests::{Settings, decode};

/// How many versions a file keeps: the newest.
const KEPT: usize = 20;

/// A version's file name: `YYYYMMDDTHHMMSSmmmZ-<first 12 hex characters of the text's SHA-256>`.
static VERSION_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{8}T\d{9}Z-[0-9a-f]{12}$").expect("VERSION_ID"));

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
fn history_dir(ctx: &Ctx, project: Option<&ProjectKey>, name: &StepFileName) -> PathBuf {
    let base = ctx.home.join("history");
    let kind = name.kind().folder();
    match project {
        None => base.join("global").join(kind).join(name.as_str()),
        Some(p) => base
            .join("projects")
            .join(p.as_str())
            .join(kind)
            .join(name.as_str()),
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

/// The format of a version id's time stamp, `YYYYMMDDTHHMMSSmmmZ` in UTC; the `Z` is a literal.
const STAMP: &str = "%Y%m%dT%H%M%S%3fZ";

/// A version id's time stamp of a time.
fn stamp_of(at: jiff::Timestamp) -> String {
    at.strftime(STAMP).to_string()
}

/// The time a version id names. Its stamp is read as a civil time at UTC: the literal `Z` gives the parser no
/// offset.
fn date_of(id: &str) -> Option<jiff::Timestamp> {
    if !VERSION_ID.is_match(id) {
        return None;
    }
    jiff::civil::DateTime::strptime(STAMP, &id[..19])
        .and_then(|t| jiff::tz::TimeZone::UTC.to_timestamp(t))
        .ok()
}

/// The id `text` is kept under as the newest version, saved at `now`: its time is `now`, or 1ms after the newest
/// version `newest` when `now` falls in the same millisecond or earlier, so the names keep the order of the saves.
fn version_id(now: jiff::Timestamp, newest: Option<&str>, text: &[u8]) -> String {
    let mut at = now;
    if let Some(newest) = newest.and_then(date_of)
        && newest.as_millisecond() >= at.as_millisecond()
    {
        at = newest + jiff::SignedDuration::from_millis(1);
    }
    format!("{}-{}", stamp_of(at), &sha256(text)[..12])
}

/// What a save of a workflow or prompt decides on, read under the write lock: the file's current bytes (`None`: no
/// file), its version ids, newest first, and the time.
#[derive(Debug)]
pub struct SaveInput {
    pub current: Option<Vec<u8>>,
    pub versions: Vec<String>,
    pub now: jiff::Timestamp,
}

/// The text a save replaces, kept as the version `id`.
#[derive(Debug, PartialEq, Eq)]
pub struct Kept {
    pub id: String,
    pub text: Vec<u8>,
}

/// What a save does: answer the current version of a file that already holds the text, refuse a base that is not the
/// file's current version, or write the text, keeping the text it replaces and pruning the versions past `KEPT`.
#[derive(Debug, PartialEq, Eq)]
pub enum Save {
    Unchanged(String),
    Exists(String),
    Changed(Option<String>),
    Write {
        keep: Option<Kept>,
        prune: Vec<String>,
    },
}

/// Decides the save of `text` over `input` when the file's current version is `base` (`None`: the file is absent).
/// The `base` check comes first; the same text writes nothing and keeps no version; otherwise the replaced text is
/// kept as the newest version and the versions past the `KEPT` newest are pruned.
pub fn plan_save(input: &SaveInput, text: &[u8], base: Option<&str>) -> Save {
    let version = input.current.as_deref().map(sha256);
    if let (None, Some(v)) = (base, &version) {
        return Save::Exists(v.clone());
    }
    if version.as_deref() != base {
        return Save::Changed(version);
    }
    match (&input.current, version) {
        (Some(current), Some(v)) if current.as_slice() == text => Save::Unchanged(v),
        (Some(current), _) => Save::Write {
            keep: Some(Kept {
                id: version_id(
                    input.now,
                    input.versions.first().map(String::as_str),
                    current,
                ),
                text: current.clone(),
            }),
            prune: input.versions.iter().skip(KEPT - 1).cloned().collect(),
        },
        (None, _) => Save::Write {
            keep: None,
            prune: Vec::new(),
        },
    }
}

/// Reads what a save of the file `name` decides on: its current bytes, its version ids and the time; the 500 answer
/// of a file that cannot be read, and 409 `file exists` with no version when something that is not a file (a folder,
/// a dangling link) is at its path.
fn resolve_save(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &StepFileName,
) -> Result<SaveInput, Answer> {
    let path = abs_path(ctx, project, name);
    let current = if is_file(&path) {
        Some(fs::read(&path).map_err(|e| cannot_read(&path, e))?)
    } else if fs::symlink_metadata(&path).is_ok() {
        return Err(conflict("file exists", None));
    } else {
        None
    };
    Ok(SaveInput {
        current,
        versions: version_ids(&history_dir(ctx, project, name)),
        now: jiff::Timestamp::now(),
    })
}

/// Writes `text` to `path` as a save decided: keeps the replaced text in the history folder `dir` first, creates the
/// file's folder when missing, writes the file atomically, then prunes the old versions. A failed write removes the
/// version it kept and prunes nothing.
fn apply_save(
    path: &Path,
    dir: &Path,
    keep: Option<&Kept>,
    prune: &[String],
    text: &[u8],
) -> Result<(), PathError> {
    let mut kept: Option<PathBuf> = None;
    let written = (|| -> Result<(), PathError> {
        if let Some(k) = keep {
            create_dir_all(dir)?;
            let at = dir.join(&k.id);
            write_atomic(&at, &k.text, None)?;
            kept = Some(at);
        }
        if let Some(parent) = path.parent() {
            create_dir_all(parent)?;
        }
        write_atomic(path, text, None)
    })();
    if let Err(e) = written {
        if let Some(k) = kept {
            let _ = remove_file(&k);
        }
        return Err(e);
    }
    for old in prune {
        let _ = remove_file(&dir.join(old));
    }
    Ok(())
}

/// Writes `text` to the file `name` in the global folder (`None`) or the project's own, when its current version is
/// `base` (`None`: the file is absent), as `plan_save` decides. It holds the home's write lock from the read of the
/// current text to the write: with no `.await` inside, the base check and the write are one step for every handler.
pub fn write_file(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &StepFileName,
    text: &str,
    base: Option<&str>,
) -> Answer {
    let _held = ctx.writes.lock().unwrap_or_else(PoisonError::into_inner);
    let input = match resolve_save(ctx, project, name) {
        Ok(input) => input,
        Err(a) => return a,
    };
    let bytes = text.as_bytes();
    match plan_save(&input, bytes, base) {
        Save::Unchanged(v) => Answer::ok(json!({ "version": v })),
        Save::Exists(v) => conflict("file exists", Some(&v)),
        Save::Changed(v) => conflict("changed on disk", v.as_deref()),
        Save::Write { keep, prune } => {
            let path = abs_path(ctx, project, name);
            let dir = history_dir(ctx, project, name);
            match apply_save(&path, &dir, keep.as_ref(), &prune, bytes) {
                Ok(()) => Answer::ok(json!({ "version": sha256(bytes) })),
                Err(e) => cannot_write(&e),
            }
        }
    }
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
pub fn list_versions(ctx: &Ctx, project: Option<&ProjectKey>, name: &StepFileName) -> Answer {
    let dir = history_dir(ctx, project, name);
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
    project: Option<&ProjectKey>,
    name: &StepFileName,
    id: &str,
) -> Result<String, Answer> {
    let dir = history_dir(ctx, project, name);
    if !VERSION_ID.is_match(id) || !version_ids(&dir).iter().any(|v| v == id) {
        return Err(Answer::error(StatusCode::NOT_FOUND, "unknown version"));
    }
    let path = dir.join(id);
    fs::read(&path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|e| cannot_read(&path, e))
}

/// `GET /api/<kind>/<file>/history/:id`.
pub fn read_version(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &StepFileName,
    id: &str,
) -> Answer {
    match version_text(ctx, project, name, id) {
        Ok(text) => Answer::ok(json!({ "text": text })),
        Err(a) => a,
    }
}

/// `POST /api/<kind>/<file>/history/:id/restore`: the version's text written as `PUT` writes it, checked once.
pub fn restore_version(
    ctx: &Ctx,
    project: Option<&ProjectKey>,
    name: &StepFileName,
    id: &str,
    base: Option<&str>,
) -> Answer {
    match version_text(ctx, project, name, id) {
        Ok(text) => write_file(ctx, project, name, &text, base),
        Err(a) => a,
    }
}

/// `PUT /api/projects/:key/changes/:id/files/:name` once its project is listed: writes `text` to the file `name` of
/// the active change `id` when its current version is `base`. With a `base`, `name` is `change.yaml` or one of the
/// change's listed Markdown files, and must exist; the `base` check comes first; the same text writes nothing;
/// otherwise the store writes the file in place, keeping its mode. With no `base` (`null`), the store creates the file
/// when `name` passes the store's name rule and nothing is at its path: 409 `file exists` otherwise.
/// `changes/` and the change folder are each listed once.
pub fn write_change_file(
    ctx: &Ctx,
    key: &ProjectKey,
    id: &ChangeId,
    name: &str,
    text: &str,
    base: Option<&str>,
) -> Answer {
    let store = &ctx.store;
    let active = store.active_ids(key).unwrap_or_default();
    let Some(listing) = store.listing(key, id, &active) else {
        return Answer::error(StatusCode::NOT_FOUND, "unknown change");
    };
    match store.write_in(&listing, name, text.as_bytes(), base) {
        Err(e) if e.code() == Some(StoreCode::Missing) => {
            Answer::error(StatusCode::NOT_FOUND, "unknown file")
        }
        Ok(WriteResult::Conflict(None)) => Answer::failed(
            "cannot be read",
            format!("cannot be read: {name} of the change {id} of {key}"),
        ),
        Ok(WriteResult::Conflict(Some(v))) => conflict("changed on disk", Some(&v)),
        Ok(WriteResult::Exists(v)) => conflict("file exists", v.as_deref()),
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
    let written = create_dir_all(&ctx.home).and_then(|()| {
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
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

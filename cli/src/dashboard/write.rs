//! The dashboard's writes: a file saved or created under `<home>/workflows`, `<home>/prompts` or the same two folders
//! of a project, the text it replaces kept as a version under `<home>/history/`, and those versions listed, read and
//! restored; a file of an active change saved in place; and the sidebar's settings, `<home>/dashboard.json`, read and
//! written. Every path is built from a listed project key, a listed change, a listed file name, a name matching the
//! name rule and a version id matching its pattern, never taken from the request.

use regex::Regex;
use serde_json::{Map, Value as Json, json};
use similar::{Algorithm, ChangeTag, TextDiff};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::io::{PathError, is_file, read_bytes, read_names, write_atomic};
use crate::output::warning;
use crate::step_files::Kind;
use crate::store::files::sha256;
use crate::store::{ChangeRef, ChangeStore, WriteResult};
use crate::text::escaped;

use super::context::{Answer, Ctx, known_project, unknown_project};
use super::files::{abs_path, refused};

/// How many versions a file keeps: the newest.
const KEPT: usize = 20;

/// A version's file name: `YYYYMMDDTHHMMSSmmmZ-<first 12 hex characters of the text's SHA-256>`.
static VERSION_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d{4})(\d{2})(\d{2})T(\d{2})(\d{2})(\d{2})(\d{3})Z-[0-9a-f]{12}$")
        .expect("VERSION_ID")
});

/// The answer to a write that failed with `e`.
fn cannot_write(e: &dyn std::fmt::Display) -> Answer {
    Answer::error(500, &format!("cannot write: {e}"))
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

/// `write_file` once its project and name are checked.
fn write_checked(
    ctx: &Ctx,
    kind: Kind,
    project: Option<&str>,
    name: &str,
    text: &str,
    base: Option<&str>,
) -> Answer {
    let path = abs_path(ctx, kind, project, name);
    let exists = is_file(&path);
    let current = if exists { read_bytes(&path) } else { None };
    if exists && current.is_none() {
        return Answer::error(500, "cannot be read");
    }
    let version = current.as_deref().map(sha256);
    if base.is_none() && version.is_some() {
        return Answer {
            status: 409,
            body: json!({ "error": "file exists", "version": version }),
        };
    }
    if version.as_deref() != base {
        return Answer {
            status: 409,
            body: json!({ "error": "changed on disk", "version": version }),
        };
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
        return Err(Answer::error(404, "unknown version"));
    }
    read_bytes(&dir.join(id))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .ok_or_else(|| Answer::error(500, "cannot be read"))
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
        return Answer::error(404, "unknown change");
    }
    let change = ChangeRef::Active(id.to_string());
    if !store.file_names(key, &change).iter().any(|n| n == name) {
        return Answer::error(404, "unknown file");
    }
    match store.write_file(key, id, name, text.as_bytes(), base) {
        Ok(WriteResult::Conflict(None)) => Answer::error(500, "cannot be read"),
        Ok(WriteResult::Conflict(Some(v))) => Answer {
            status: 409,
            body: json!({ "error": "changed on disk", "version": v }),
        },
        Ok(WriteResult::Written(v) | WriteResult::Unchanged(v)) => {
            Answer::ok(json!({ "version": v }))
        }
        Err(e) => cannot_write(&e),
    }
}

/// The settings of a home with no `dashboard.json`.
fn empty_settings() -> Json {
    json!({ "pinned": [], "groups": [], "recent": [], "dismissed": [] })
}

/// An entry of `pinned` and `recent`: `project:<key>` or `group:<id>`; the id's 1 to 80 characters are checked by
/// `sidebar_id`.
static SIDEBAR_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:project:[^\n\r\x{2028}\x{2029}]+|group:([^\n\r\x{2028}\x{2029}]+))$")
        .expect("SIDEBAR_ID")
});

/// Whether `s` is an entry of `pinned` and `recent`, as `DashboardSettingsSchema` has it: a group id of 1 to 80 UTF-16
/// code units.
fn sidebar_id(s: &str) -> bool {
    SIDEBAR_ID
        .captures(s)
        .is_some_and(|c| c.get(1).is_none_or(|id| js_len(id.as_str()) <= 80))
}

/// A text's length in UTF-16 code units.
fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `v` when it is an object with exactly the keys `keys`.
fn exactly<'a>(v: &'a Json, keys: &[&str]) -> Option<&'a Map<String, Json>> {
    let o = v.as_object()?;
    (o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k))).then_some(o)
}

/// `v` when it is an array of at most `max` strings, each passing `ok`, none twice when `distinct`; else `None`.
fn strings(
    v: Option<&Json>,
    max: usize,
    ok: impl Fn(&str) -> bool,
    distinct: bool,
) -> Option<Vec<String>> {
    let items = v?.as_array()?;
    if items.len() > max {
        return None;
    }
    let out: Vec<String> = items
        .iter()
        .map(|s| s.as_str().filter(|s| ok(s)).map(str::to_string))
        .collect::<Option<_>>()?;
    if distinct && out.iter().collect::<HashSet<_>>().len() != out.len() {
        return None;
    }
    Some(out)
}

/// The settings `body` holds, its group names trimmed, or `None` when it breaks a rule of `DashboardSettingsSchema`:
/// no other field; `recent` 10 entries at most, `pinned` 50, `groups` 50, `dismissed` 200; ids of 1 to 80
/// characters, names of 1 to 80 once trimmed; no id twice; a project key in one group at most.
pub fn settings_of(body: &Json) -> Option<Json> {
    let o = exactly(body, &["pinned", "groups", "recent", "dismissed"])?;
    let entry = sidebar_id;
    let pinned = strings(o.get("pinned"), 50, entry, true)?;
    let recent = strings(o.get("recent"), 10, entry, true)?;
    let dismissed = strings(o.get("dismissed"), 200, |_| true, false)?;
    let raw = o.get("groups")?.as_array()?;
    if raw.len() > 50 {
        return None;
    }
    let mut groups = Vec::new();
    let mut ids = HashSet::new();
    let mut keys = HashSet::new();
    for g in raw {
        let g = exactly(g, &["id", "name", "projects"])?;
        let id = g.get("id")?.as_str()?;
        let name = g.get("name")?.as_str()?;
        let projects = strings(g.get("projects"), usize::MAX, |s| !s.is_empty(), false)?;
        if !(1..=80).contains(&js_len(id)) {
            return None;
        }
        let trimmed = name.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if !(1..=80).contains(&js_len(trimmed)) {
            return None;
        }
        if !ids.insert(id.to_string()) {
            return None;
        }
        for k in &projects {
            if !keys.insert(k.clone()) {
                return None;
            }
        }
        groups.push(json!({ "id": id, "name": trimmed, "projects": projects }));
    }
    Some(json!({ "pinned": pinned, "groups": groups, "recent": recent, "dismissed": dismissed }))
}

/// `<home>/dashboard.json`, the sidebar's settings.
fn settings_path(ctx: &Ctx) -> PathBuf {
    ctx.home.join("dashboard.json")
}

/// `GET /api/dashboard`: the settings of `<home>/dashboard.json`; the empty settings when it is missing, and with a
/// `theway: warning:` line on stderr when it cannot be read, is not JSON or breaks a rule.
pub fn read_settings(ctx: &Ctx) -> Json {
    let path = settings_path(ctx);
    if !is_file(&path) {
        return empty_settings();
    }
    let settings = read_bytes(&path)
        .and_then(|b| serde_json::from_slice::<Json>(&b).ok())
        .and_then(|v| settings_of(&v));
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
pub fn write_settings(ctx: &Ctx, settings: Json) -> Answer {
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
        Ok(()) => Answer::ok(settings),
        Err(e) => cannot_write(&e),
    }
}

#[cfg(test)]
mod tests;

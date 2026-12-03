//! The changes of a project as the dashboard reads them: `GET /api/projects/:key/changes` and one change's page.

use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;
use std::path::{MAIN_SEPARATOR_STR, Path};

use crate::change::check_read;
use crate::change::names::{CHANGE_FILE, MEMBER};
use crate::change::text::{ChangeTask, change_status, change_text_errors};
use crate::ids::{ChangeId, ProjectKey};
use crate::io::shown;
use crate::store::{ArchiveEntry, ChangeRef, ChangeStore};

use super::context::Ctx;

/// A dated archive entry: the only kind the dashboard lists.
#[derive(Clone, Debug)]
pub struct Dated {
    pub reference: String,
    pub id: ChangeId,
    pub date: String,
}

/// The dated archive entries of a project, oldest first.
pub fn dated_archives(ctx: &Ctx, key: &ProjectKey) -> Vec<Dated> {
    ctx.store
        .archived(key)
        .unwrap_or_default()
        .into_iter()
        .filter_map(
            |ArchiveEntry {
                 reference,
                 id,
                 date,
             }| {
                Some(Dated {
                    reference,
                    id: id?,
                    date: date?,
                })
            },
        )
        .collect()
}

/// The state of a change read through the store: its status, description, tasks, counts and issues.
struct State {
    status: &'static str,
    description: Option<String>,
    tasks: Vec<ChangeTask>,
    done: usize,
    total: usize,
    issues: Vec<String>,
}

fn read_state(ctx: &Ctx, key: &ProjectKey, change: &ChangeRef) -> State {
    let c = check_read(ctx.store.read_file(key, change, CHANGE_FILE).as_ref());
    let status = change_status(&c).as_str();
    match c {
        Err(issues) => State {
            status,
            description: None,
            tasks: Vec::new(),
            done: 0,
            total: 0,
            issues,
        },
        Ok(change) => State {
            status,
            done: change.tasks.iter().filter(|t| t.done).count(),
            total: change.tasks.len(),
            description: Some(change.description),
            tasks: change.tasks,
            issues: Vec::new(),
        },
    }
}

fn tasks_json(tasks: &[ChangeTask]) -> Json {
    Json::Array(
        tasks
            .iter()
            .map(|t| json!({ "text": t.text, "done": t.done }))
            .collect(),
    )
}

fn updated(ctx: &Ctx, key: &ProjectKey, change: &ChangeRef) -> Result<String, String> {
    ctx.store.updated(key, change).map_err(|e| e.to_string())
}

/// One active change of the project `key`, as the list route gives it.
fn active_row(ctx: &Ctx, key: &ProjectKey, id: &ChangeId) -> Result<(State, Json), String> {
    let change = ChangeRef::Active(id.clone());
    let s = read_state(ctx, key, &change);
    let row = json!({
        "id": id,
        "description": s.description,
        "status": s.status,
        "done": s.done,
        "total": s.total,
        "issues": s.issues,
        "updated": updated(ctx, key, &change)?,
    });
    Ok((s, row))
}

/// The body of `GET /api/projects/:key/changes`: active by ID, archived newest first: by date, then by the time their
/// `change.yaml` was last written (the folder's name holds the day only), then by folder, last first.
pub fn list_changes(ctx: &Ctx, key: &ProjectKey) -> Result<Json, String> {
    let active = ctx
        .store
        .active_ids(key)
        .unwrap_or_default()
        .iter()
        .map(|id| active_row(ctx, key, id).map(|(_, row)| row))
        .collect::<Result<Vec<_>, _>>()?;
    let mut archived: Vec<(String, String, Json)> = dated_archives(ctx, key)
        .into_iter()
        .rev()
        .map(|e| {
            let at = updated(ctx, key, &ChangeRef::Archived(e.reference.clone()))?;
            let row = json!({ "dir": e.reference, "id": e.id, "date": e.date, "updated": at });
            Ok((e.date, at, row))
        })
        .collect::<Result<Vec<_>, String>>()?;
    archived.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    Ok(json!({
        "active": active,
        "archived": archived.into_iter().map(|(_, _, r)| r).collect::<Vec<_>>(),
    }))
}

/// `path` with `home` written `~` when the path is under it, else the path unchanged.
pub fn tilde_path(path: &str, home: &str) -> String {
    if home.is_empty() || home == MAIN_SEPARATOR_STR {
        return path.to_string();
    }
    let base = home.strip_suffix(MAIN_SEPARATOR_STR).unwrap_or(home);
    if path == base {
        return "~".to_string();
    }
    match path.strip_prefix(base) {
        Some(rest) if rest.starts_with(MAIN_SEPARATOR_STR) => format!("~{rest}"),
        _ => path.to_string(),
    }
}

/// `path` with the user's home directory, taken at start, written `~`.
pub fn tilde(ctx: &Ctx, path: &Path) -> String {
    // Without a home folder, no path is under it.
    let home = ctx.user_home.as_deref().map(shown).unwrap_or_default();
    tilde_path(&shown(path), &home)
}

/// The Markdown files of a change, in `file_names` order, each with its text and version; one that cannot be read is
/// left out.
fn markdown_files(
    ctx: &Ctx,
    key: &ProjectKey,
    change: &ChangeRef,
) -> Vec<(String, String, String)> {
    ctx.store
        .file_names(key, change)
        .into_iter()
        .filter(|name| name != CHANGE_FILE)
        .filter_map(|name| {
            let read = ctx.store.read_file(key, change, &name)?;
            Some((
                name,
                String::from_utf8_lossy(&read.bytes).into_owned(),
                read.version,
            ))
        })
        .collect()
}

/// The series of the change `id` in the project `key`, null unless the ID ends in `-NN`: one member per ordinal from
/// `01` to the highest found among the active and dated archived changes; an active change fills an ordinal before
/// archived ones, and the last archived one in the store's order before earlier ones.
fn series_of(ctx: &Ctx, key: &ProjectKey, id: &ChangeId) -> Result<Json, String> {
    let Some(m) = MEMBER.captures(id.as_str()) else {
        return Ok(Json::Null);
    };
    let series_id = m[1].to_string();
    let ordinal_of = |change_id: &ChangeId| -> Option<usize> {
        let mm = MEMBER.captures(change_id.as_str())?;
        (mm[1] == *series_id)
            .then(|| mm[2].parse::<usize>().ok())
            .flatten()
    };
    let mut active: BTreeMap<usize, ChangeId> = BTreeMap::new();
    for a in ctx.store.active_ids(key).unwrap_or_default() {
        if let Some(n) = ordinal_of(&a) {
            active.insert(n, a);
        }
    }
    let mut archived: BTreeMap<usize, Dated> = BTreeMap::new();
    for e in dated_archives(ctx, key) {
        if let Some(n) = ordinal_of(&e.id) {
            archived.insert(n, e);
        }
    }
    let highest = active
        .keys()
        .chain(archived.keys())
        .copied()
        .max()
        .unwrap_or(0);
    let mut members = Vec::new();
    for n in 1..=highest {
        let ordinal = format!("{n:02}");
        if let Some(a) = active.get(&n) {
            let (s, _) = active_row(ctx, key, a)?;
            members.push(json!({
                "ordinal": ordinal, "id": a, "active": a, "archived": null,
                "status": s.status, "done": s.done, "total": s.total,
            }));
        } else if let Some(e) = archived.get(&n) {
            members.push(json!({
                "ordinal": ordinal, "id": e.id, "active": null, "archived": e.reference,
                "status": "archived", "done": null, "total": null,
            }));
        } else {
            members.push(json!({
                "ordinal": ordinal, "id": format!("{series_id}-{ordinal}"), "active": null, "archived": null,
                "status": null, "done": null, "total": null,
            }));
        }
    }
    Ok(json!({ "id": series_id, "members": members }))
}

/// The page of the active change `id`, or of the dated archive entry `archive` when given.
pub fn change_detail(
    ctx: &Ctx,
    key: &ProjectKey,
    id: &ChangeId,
    archive: Option<&Dated>,
) -> Result<Json, String> {
    let change = match archive {
        None => ChangeRef::Active(id.clone()),
        Some(a) => ChangeRef::Archived(a.reference.clone()),
    };
    let s = read_state(ctx, key, &change);
    let files: Vec<Json> = markdown_files(ctx, key, &change)
        .into_iter()
        .map(|(name, text, version)| match archive {
            None => json!({ "name": name, "text": text, "version": version }),
            Some(_) => json!({ "name": name, "text": text }),
        })
        .collect();
    let folder = ctx.store.dir_of(key, &change).map_err(|e| e.to_string())?;
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    out.insert("archived".into(), json!(archive.map(|a| a.date.clone())));
    out.insert("ref".into(), json!(archive.map(|a| a.reference.clone())));
    out.insert("description".into(), json!(s.description));
    out.insert(
        "status".into(),
        json!(if archive.is_none() {
            s.status
        } else {
            "archived"
        }),
    );
    out.insert("done".into(), json!(s.done));
    out.insert("total".into(), json!(s.total));
    out.insert("issues".into(), json!(s.issues));
    out.insert("tasks".into(), tasks_json(&s.tasks));
    out.insert("updated".into(), json!(updated(ctx, key, &change)?));
    out.insert("folder".into(), json!(tilde(ctx, &folder)));
    out.insert("files".into(), Json::Array(files));
    if archive.is_none() {
        let change_file =
            ctx.store
                .read_file(key, &change, CHANGE_FILE)
                .map_or(Json::Null, |read| {
                    let text = String::from_utf8_lossy(&read.bytes).into_owned();
                    let errors: Vec<Json> = change_text_errors(&text)
                        .into_iter()
                        .map(|e| json!({ "text": e.text, "line": e.line }))
                        .collect();
                    json!({ "text": text, "version": read.version, "errors": errors })
                });
        out.insert("changeFile".into(), change_file);
    }
    out.insert("series".into(), series_of(ctx, key, id)?);
    Ok(Json::Object(out))
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

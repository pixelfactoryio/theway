//! The route handlers: the read API, the stream of the home's changes, a draft's check and edit, each file's routes, a
//! change's files and the settings.

use axum::Router;
use axum::extract::rejection::PathRejection;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use futures_util::Stream;
use futures_util::stream::unfold;
use serde_json::{Value as Json, json};
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

use crate::change::text::change_text_errors;
use crate::ids::{ChangeId, Kind, ProjectKey, StepFileName};
use crate::store::ChangeStore;

use crate::dashboard::changes::{change_detail, dated_archives, list_changes};
use crate::dashboard::context::{Answer, Ctx, listed_project};
use crate::dashboard::files::{check_draft, edit_workflow, prompt_file, refused, workflow_file};
use crate::dashboard::new_file_text::empty_text;
use crate::dashboard::projects::projects;
use crate::dashboard::requests::{
    ChangeFileBody, CheckBody, EditBody, FileAt, NewFileBody, RestoreBody, SaveBody, Settings,
    TextBody, decode, invalid,
};
use crate::dashboard::write::{
    list_versions, read_settings, read_version, restore_version, write_change_file, write_file,
    write_settings,
};

use super::guards::Collected;
use super::respond::{not_found, ok, params, reply};
use super::{HandlerError, S, Shared};

/// How often an `/api/events` stream sends a keep-alive comment.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// `GET /api/events`: an event `changed` for each batch of changes under the home, and a keep-alive comment every 15 s.
/// The stream subscribes before the response is returned, so a change made once its headers have arrived is sent. A
/// stream that fell behind sends one `changed`. A browser dispatches no event without a data line, so each carries
/// `data: changed`.
pub(super) async fn api_events(State(s): S) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let changes = s.changed.subscribe();
    let stream = unfold(changes, |mut changes| async move {
        match changes.recv().await {
            Ok(()) | Err(RecvError::Lagged(_)) => Some((
                Ok(Event::default().event("changed").data("changed")),
                changes,
            )),
            Err(RecvError::Closed) => None,
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
}

pub(super) async fn api_projects(State(s): S) -> Response {
    let list = projects(&s.ctx);
    let start = s
        .start
        .as_ref()
        .filter(|k| list.iter().any(|p| p["key"].as_str() == Some(k.as_str())));
    ok(json!({ "projects": list, "start": start }))
}

pub(super) async fn api_changes(
    State(s): S,
    p: Result<Path<String>, PathRejection>,
) -> Result<Response, HandlerError> {
    let Some(key) = params(p) else {
        return Ok(not_found());
    };
    let key = match listed_project(&s.ctx, &key) {
        Ok(k) => k,
        Err(a) => return Ok(reply(a)),
    };
    Ok(ok(list_changes(&s.ctx, &key)?))
}

pub(super) async fn api_archive(
    State(s): S,
    p: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, HandlerError> {
    let Some((key, dir)) = params(p) else {
        return Ok(not_found());
    };
    let key = match listed_project(&s.ctx, &key) {
        Ok(k) => k,
        Err(a) => return Ok(reply(a)),
    };
    let Some(archive) = dated_archives(&s.ctx, &key)
        .into_iter()
        .find(|e| e.reference == dir)
    else {
        return Ok(reply(Answer::error(
            StatusCode::NOT_FOUND,
            "unknown archive folder",
        )));
    };
    Ok(ok(change_detail(
        &s.ctx,
        &key,
        &archive.id,
        Some(&archive),
    )?))
}

pub(super) async fn api_change(
    State(s): S,
    p: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, HandlerError> {
    let Some((key, id)) = params(p) else {
        return Ok(not_found());
    };
    let key = match listed_project(&s.ctx, &key) {
        Ok(k) => k,
        Err(a) => return Ok(reply(a)),
    };
    let Some(id) = ChangeId::parse(&id).ok().filter(|id| {
        s.ctx
            .store
            .active_ids(&key)
            .unwrap_or_default()
            .contains(id)
    }) else {
        return Ok(reply(unknown_change()));
    };
    Ok(ok(change_detail(&s.ctx, &key, &id, None)?))
}

pub(super) async fn api_check(State(s): S, Extension(body): Extension<Collected>) -> Response {
    let b: CheckBody = match decode(&body.0) {
        Ok(b) => b,
        Err(a) => return reply(a),
    };
    match refused(&s.ctx, b.kind, b.project.as_deref(), &b.name) {
        Ok((project, name)) => reply(check_draft(&s.ctx, project.as_ref(), &name, &b.text)),
        Err(a) => reply(a),
    }
}

pub(super) async fn api_edit(State(s): S, Extension(body): Extension<Collected>) -> Response {
    let b = match decode::<EditBody>(&body.0).and_then(EditBody::checked) {
        Ok(b) => b,
        Err(a) => return reply(a),
    };
    match refused(&s.ctx, Kind::Workflows, b.project.as_deref(), &b.name) {
        Ok((project, StepFileName::Workflow(name))) => reply(edit_workflow(
            &s.ctx,
            project.as_ref(),
            &name,
            &b.text,
            &b.edit,
        )),
        Ok((_, StepFileName::Prompt(_))) => reply(unknown_file()),
        Err(a) => reply(a),
    }
}

pub(super) async fn api_new_file_text(Extension(body): Extension<Collected>) -> Response {
    match decode::<NewFileBody>(&body.0) {
        Ok(b) => ok(json!({ "text": empty_text(b.kind.folder(), &b.description) })),
        Err(a) => reply(a),
    }
}

pub(super) async fn api_change_check(Extension(body): Extension<Collected>) -> Response {
    let b: TextBody = match decode(&body.0) {
        Ok(b) => b,
        Err(a) => return reply(a),
    };
    let errors: Vec<Json> = change_text_errors(&b.text)
        .into_iter()
        .map(|e| json!({ "text": e.text, "line": e.line }))
        .collect();
    ok(json!({ "errors": errors }))
}

type FileParams = Result<Path<FileAt>, PathRejection>;

/// The project and the name of `kind` a file route names, parsed by `refused`.
fn file_of(
    ctx: &Ctx,
    kind: Kind,
    at: &FileAt,
) -> Result<(Option<ProjectKey>, StepFileName), Answer> {
    refused(ctx, kind, at.key.as_deref(), &at.name)
}

/// The answer to a route naming a change the store does not list as active.
fn unknown_change() -> Answer {
    Answer::error(StatusCode::NOT_FOUND, "unknown change")
}

/// The answer to a route naming a file that is not listed.
fn unknown_file() -> Answer {
    Answer::error(StatusCode::NOT_FOUND, "unknown file")
}

/// The routes of one kind of file in one scope: the file, its `PUT`, its history, a version and its restore.
pub(super) fn file_routes(kind: Kind, global: bool) -> Router<Arc<Shared>> {
    let base = if global {
        format!("/api/{}/global/{{name}}", kind.folder())
    } else {
        format!("/api/{}/projects/{{key}}/{{name}}", kind.folder())
    };
    let read = move |State(s): S, p: FileParams| async move {
        let Some(at) = params(p) else {
            return not_found();
        };
        reply(match file_of(&s.ctx, kind, &at) {
            Ok((project, StepFileName::Workflow(name))) => {
                workflow_file(&s.ctx, project.as_ref(), &name)
            }
            Ok((project, StepFileName::Prompt(name))) => {
                prompt_file(&s.ctx, project.as_ref(), &name)
            }
            Err(a) => a,
        })
    };
    let save = move |State(s): S, p: FileParams, Extension(body): Extension<Collected>| async move {
        let Some(at) = params(p) else {
            return not_found();
        };
        let b: SaveBody = match decode(&body.0) {
            Ok(b) => b,
            Err(a) => return reply(a),
        };
        reply(match file_of(&s.ctx, kind, &at) {
            Ok((project, name)) => {
                write_file(&s.ctx, project.as_ref(), &name, &b.text, b.base.as_deref())
            }
            Err(a) => a,
        })
    };
    let history = move |State(s): S, p: FileParams| async move {
        let Some(at) = params(p) else {
            return not_found();
        };
        reply(match file_of(&s.ctx, kind, &at) {
            Ok((project, name)) => list_versions(&s.ctx, project.as_ref(), &name),
            Err(a) => a,
        })
    };
    let version = move |State(s): S, p: FileParams| async move {
        let Some(at) = params(p) else {
            return not_found();
        };
        reply(match file_of(&s.ctx, kind, &at) {
            Ok((project, name)) => read_version(
                &s.ctx,
                project.as_ref(),
                &name,
                at.id.as_deref().unwrap_or_default(),
            ),
            Err(a) => a,
        })
    };
    let restore = move |State(s): S, p: FileParams, Extension(body): Extension<Collected>| async move {
        let Some(at) = params(p) else {
            return not_found();
        };
        let b: RestoreBody = match decode(&body.0) {
            Ok(b) => b,
            Err(a) => return reply(a),
        };
        reply(match file_of(&s.ctx, kind, &at) {
            Ok((project, name)) => restore_version(
                &s.ctx,
                project.as_ref(),
                &name,
                at.id.as_deref().unwrap_or_default(),
                b.base.as_deref(),
            ),
            Err(a) => a,
        })
    };
    Router::new()
        .route(&base, get(read).put(save))
        .route(&format!("{base}/history"), get(history))
        .route(&format!("{base}/history/{{id}}"), get(version))
        .route(&format!("{base}/history/{{id}}/restore"), post(restore))
}

pub(super) async fn api_change_file(
    State(s): S,
    p: Result<Path<(String, String, String)>, PathRejection>,
    Extension(body): Extension<Collected>,
) -> Response {
    let Some((key, id, name)) = params(p) else {
        return not_found();
    };
    let b: ChangeFileBody = match decode(&body.0) {
        Ok(b) => b,
        Err(a) => return reply(a),
    };
    let key = match listed_project(&s.ctx, &key) {
        Ok(k) => k,
        Err(a) => return reply(a),
    };
    let Ok(id) = ChangeId::parse(&id) else {
        return reply(unknown_change());
    };
    reply(write_change_file(
        &s.ctx,
        &key,
        &id,
        &name,
        &b.text,
        b.base.as_deref(),
    ))
}

pub(super) async fn api_settings(State(s): S) -> Response {
    ok(json!(read_settings(&s.ctx)))
}

pub(super) async fn api_save_settings(
    State(s): S,
    Extension(body): Extension<Collected>,
) -> Response {
    match decode::<Settings>(&body.0).map(Settings::validate) {
        Ok(Some(settings)) => reply(write_settings(&s.ctx, settings)),
        Ok(None) => reply(invalid()),
        Err(a) => reply(a),
    }
}

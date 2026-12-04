//! The dashboard's HTTP app: the Content-Security-Policy with a style nonce, the Host guard, the write guard, the page
//! and its embedded assets, the read API over the home, the stream of the home's changes, the check and write routes
//! of workflow and prompt files, the save route of a change's files, and the read and write routes of the sidebar's
//! settings.

mod api;
mod guards;
mod page;
mod respond;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast::Sender;

use crate::ids::{Kind, ProjectKey};

use super::context::Ctx;
use super::files::{list_prompts, list_workflows};

use api::{
    api_archive, api_change, api_change_check, api_change_file, api_changes, api_check, api_edit,
    api_events, api_new_file_text, api_projects, api_save_settings, api_settings, file_routes,
};
use guards::{body_limit, error_log, host_guard, no_store, secure_headers, write_guard};
use page::{APP_CSS, APP_JS, GEIST_MONO, INTER, asset, index};
use respond::{failed, json_response, not_found, ok};

/// Receives one line for each request answered with a status of 400 or more.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// The largest body a write route takes, in bytes.
pub const MAX_BODY: usize = 1_048_576;

/// An error that escaped a route: answered as a JSON 500, its message logged by the error log.
#[derive(Debug)]
pub struct HandlerError(pub String);

/// The cause of an answer of 500 or more, carried on its response for the error log.
#[derive(Clone, Debug)]
struct HandlerMessage(String);

impl IntoResponse for HandlerError {
    fn into_response(self) -> Response {
        failed(
            json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &json!({ "error": self.0 }),
            ),
            self.0,
        )
    }
}

impl From<String> for HandlerError {
    fn from(message: String) -> Self {
        HandlerError(message)
    }
}

/// What every route and guard reads.
struct Shared {
    ctx: Ctx,
    port: u16,
    start: Option<ProjectKey>,
    token: String,
    /// Sends `()` for each batch of changes under the home; each `/api/events` stream subscribes to it.
    changed: Sender<()>,
    log: Log,
}

type S = State<Arc<Shared>>;

/// `n` random bytes as lowercase hex.
pub fn random_hex(n: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; n];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// What the app's routes and guards read, for the home `home`: `user_home` is the user's home folder the paths are
/// shown under as `~`, `port` the port the Host and Origin guards compare with, `start` the key of the project the
/// command was started in, `token` the process's write token, `changed` the channel of the home's changes, `log` the
/// sink of the error log.
fn shared(
    home: PathBuf,
    user_home: Option<PathBuf>,
    port: u16,
    start: Option<ProjectKey>,
    token: String,
    changed: Sender<()>,
    log: Log,
) -> Arc<Shared> {
    Arc::new(Shared {
        ctx: Ctx::new(home, user_home),
        port,
        start,
        token,
        changed,
        log,
    })
}

/// Every route of the app.
fn routes(shared: Arc<Shared>) -> Router {
    let mut routes: Router<Arc<Shared>> = Router::new()
        .route("/", get(index))
        .route(
            "/app.js",
            get(|| async { asset("text/javascript; charset=utf-8", APP_JS.as_bytes()) }),
        )
        .route(
            "/app.css",
            get(|| async { asset("text/css; charset=utf-8", APP_CSS.as_bytes()) }),
        )
        .route(
            "/fonts/geist-mono.woff2",
            get(|| async { asset("font/woff2", GEIST_MONO) }),
        )
        .route(
            "/fonts/inter.woff2",
            get(|| async { asset("font/woff2", INTER) }),
        )
        // The page declares no icon: a browser's own request for one gets an empty answer, not a 404.
        .route("/favicon.ico", get(|| async { StatusCode::NO_CONTENT }))
        .route("/api/events", get(api_events))
        .route("/api/projects", get(api_projects))
        // Route parameters arrive decoded (`%2F` is `/`), so each is checked against the names the store lists
        // before it is passed to the store.
        .route("/api/projects/{key}/changes", get(api_changes))
        .route(
            "/api/projects/{key}/changes/archive/{dir}",
            get(api_archive),
        )
        .route("/api/projects/{key}/changes/{id}", get(api_change))
        .route(
            "/api/projects/{key}/changes/{id}/files/{name}",
            put(api_change_file),
        )
        .route(
            "/api/workflows",
            get(|State(s): S| async move { ok(list_workflows(&s.ctx)) }),
        )
        .route(
            "/api/prompts",
            get(|State(s): S| async move { ok(list_prompts(&s.ctx)) }),
        )
        .route("/api/check", post(api_check))
        .route("/api/workflows/edit", post(api_edit))
        .route("/api/new-file-text", post(api_new_file_text))
        .route("/api/changes/check", post(api_change_check))
        .route("/api/dashboard", get(api_settings).put(api_save_settings));
    for kind in [Kind::Workflows, Kind::Prompts] {
        for global in [true, false] {
            routes = routes.merge(file_routes(kind, global));
        }
    }
    routes.with_state(shared)
}

/// `routes` with the fallbacks and the layers: every layer wraps every route.
fn layered(routes: Router, state: Arc<Shared>) -> Router {
    routes
        .fallback(|| async { not_found() })
        .method_not_allowed_fallback(|| async { not_found() })
        .layer(from_fn(body_limit))
        .layer(from_fn_with_state(state.clone(), write_guard))
        .layer(from_fn(no_store))
        .layer(from_fn_with_state(state.clone(), host_guard))
        .layer(from_fn(secure_headers))
        .layer(from_fn_with_state(state, error_log))
}

/// The app for the home `home`, as `shared` describes its arguments.
pub fn app(
    home: PathBuf,
    user_home: Option<PathBuf>,
    port: u16,
    start: Option<ProjectKey>,
    token: String,
    changed: Sender<()>,
    log: Log,
) -> Router {
    let state = shared(home, user_home, port, start, token, changed, log);
    layered(routes(state.clone()), state)
}

/// `app` with `extra`'s routes merged in before the fallbacks and the layers, on a channel of changes nothing sends to.
#[cfg(test)]
fn app_with(
    home: PathBuf,
    user_home: Option<PathBuf>,
    port: u16,
    start: Option<ProjectKey>,
    token: String,
    log: Log,
    extra: Router,
) -> Router {
    let (changed, _) = tokio::sync::broadcast::channel(1);
    let state = shared(home, user_home, port, start, token, changed, log);
    layered(routes(state.clone()).merge(extra), state)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

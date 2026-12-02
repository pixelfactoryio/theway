//! The dashboard's HTTP app: the Content-Security-Policy with a style nonce, the Host guard, the write guard, the page
//! and its embedded assets, the read API over the home, the check and write routes of workflow and prompt files, the
//! save route of a change's files, and the read and write routes of the sidebar's settings.

use axum::Router;
use axum::body::{Body, Bytes, HttpBody};
use axum::extract::rejection::PathRejection;
use axum::extract::{Extension, Path, Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, HOST, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::future::poll_fn;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use crate::change_text::change_text_errors;
use crate::step_files::Kind;
use crate::text::escaped;

use super::changes::{change_detail, dated_archives, list_changes};
use super::context::{Answer, Ctx, known_project, unknown_project};
use super::files::{
    check_draft, edit_workflow, list_prompts, list_workflows, prompt_file, workflow_file,
};
use super::new_file_text::empty_text;
use super::projects::projects;
use super::view::workflow_edit_of;
use super::write::{
    list_versions, read_settings, read_version, restore_version, settings_of, write_change_file,
    write_file, write_settings,
};

/// Receives one line for each request answered with a status of 400 or more.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

const JSON_TYPE: &str = "application/json; charset=utf-8";

/// The largest body a write route takes, in bytes.
pub const MAX_BODY: usize = 1_048_576;

const APP_JS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../src/dashboard/generated/app.js.txt"
));
const APP_CSS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../src/dashboard/generated/app.css.txt"
));
const GEIST_MONO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../node_modules/@fontsource-variable/geist-mono/files/geist-mono-latin-wght-normal.woff2"
));
const INTER: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2"
));

/// An error that escaped a route: answered as a JSON 500, its message logged by the error log.
#[derive(Debug)]
pub struct HandlerError(pub String);

/// The message of a `HandlerError`, carried on its response for the error log.
#[derive(Clone, Debug)]
struct HandlerMessage(String);

impl IntoResponse for HandlerError {
    fn into_response(self) -> Response {
        let mut res = json_response(500, &json!({ "error": self.0 }));
        res.extensions_mut().insert(HandlerMessage(self.0));
        res
    }
}

impl From<String> for HandlerError {
    fn from(message: String) -> Self {
        HandlerError(message)
    }
}

/// The response's style nonce, set by the secure-headers layer for the page to read.
#[derive(Clone, Debug)]
struct Nonce(String);

/// What every route and guard reads.
struct Shared {
    ctx: Ctx,
    port: u16,
    start: Option<String>,
    token: String,
    log: Log,
}

type S = State<Arc<Shared>>;

/// `n` random bytes as lowercase hex.
pub fn random_hex(n: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; n];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn json_response(status: u16, body: &Json) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (
        status,
        [(CONTENT_TYPE, JSON_TYPE)],
        serde_json::to_string(body).unwrap_or_default(),
    )
        .into_response()
}

fn reply(a: Answer) -> Response {
    json_response(a.status, &a.body)
}

fn ok(body: Json) -> Response {
    json_response(200, &body)
}

fn not_found() -> Response {
    json_response(404, &json!({ "error": "not found" }))
}

fn invalid() -> Response {
    json_response(400, &json!({ "error": "invalid body" }))
}

/// A path's parameters; `None` for a parameter that cannot be decoded, which gets 404.
fn params<T>(p: Result<Path<T>, PathRejection>) -> Option<T> {
    p.ok().map(|Path(t)| t)
}

/// A request body as JSON, `None` when it is not JSON.
fn body_json(body: &Bytes) -> Option<Json> {
    serde_json::from_slice(body).ok()
}

/// The string fields of a JSON object body, in the order of `spec` (`(key, nullable)`): a string, or null when
/// nullable; `None` when the body is not an object or a field is missing or of another type.
fn fields(body: Option<&Json>, spec: &[(&str, bool)]) -> Option<Vec<Option<String>>> {
    let o = body?.as_object()?;
    spec.iter()
        .map(|(key, nullable)| match o.get(*key)? {
            Json::String(s) => Some(Some(s.clone())),
            Json::Null if *nullable => Some(None),
            _ => None,
        })
        .collect()
}

fn escape_attr(v: &str) -> String {
    v.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

/// The page: the app's script and stylesheet, the response's style nonce, the write token and theway's version.
fn page(nonce: &str, token: &str) -> String {
    format!(
        "<!doctype html>
<html lang=\"en\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<meta name=\"theway-nonce\" content=\"{}\">
<meta name=\"theway-token\" content=\"{}\">
<meta name=\"theway-version\" content=\"{}\">
<title>theway</title>
<link rel=\"stylesheet\" href=\"/app.css\">
<script type=\"module\" src=\"/app.js\"></script>
</head>
<body>
<div id=\"root\"></div>
</body>
</html>
",
        escape_attr(nonce),
        escape_attr(token),
        escape_attr(env!("THEWAY_VERSION"))
    )
}

/// This server's own hosts, `<loopback name>:<port>`, and the bare names on port 80.
fn loopback(port: u16) -> Vec<String> {
    let mut hosts = vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if port == 80 {
        hosts.push("127.0.0.1".to_string());
        hosts.push("localhost".to_string());
    }
    hosts
}

fn header(req: &Request, name: HeaderName) -> Option<&str> {
    req.headers().get(name).and_then(|v| v.to_str().ok())
}

/// Whether two strings are equal, compared in constant time over their SHA-256.
fn same_secret(a: &str, b: &str) -> bool {
    let x: [u8; 32] = Sha256::digest(a.as_bytes()).into();
    let y: [u8; 32] = Sha256::digest(b.as_bytes()).into();
    constant_time_eq::constant_time_eq_32(&x, &y)
}

/// First, so it sees every final status, the guards' and the handler errors' included. The path is the URL's own,
/// still percent-encoded, so no control character reaches the terminal; the query string is left out.
async fn error_log(State(s): S, req: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let res = next.run(req).await;
    let status = res.status().as_u16();
    if status >= 400 {
        if let Some(HandlerMessage(m)) = res.extensions().get::<HandlerMessage>() {
            (s.log)(&format!("{method} {path}: {}", escaped(m)));
        }
        let ms = (start.elapsed().as_secs_f64() * 1000.0).round() as u64;
        (s.log)(&format!("{method} {path} {status} {ms}ms"));
    }
    res
}

/// The security headers of hono's `secureHeaders` with the dashboard's policy, on every response, with a fresh style
/// nonce.
async fn secure_headers(mut req: Request, next: Next) -> Response {
    let nonce = random_hex(16).unwrap_or_default();
    req.extensions_mut().insert(Nonce(nonce.clone()));
    let mut res = next.run(req).await;
    let csp = format!(
        "default-src 'none'; script-src 'self'; style-src 'self' 'nonce-{nonce}'; img-src 'self'; font-src 'self'; \
         connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    let h = res.headers_mut();
    for (name, value) in [
        ("cross-origin-resource-policy", "same-origin"),
        ("cross-origin-opener-policy", "same-origin"),
        ("origin-agent-cluster", "?1"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("x-dns-prefetch-control", "off"),
        ("x-download-options", "noopen"),
        ("x-frame-options", "SAMEORIGIN"),
        ("x-permitted-cross-domain-policies", "none"),
        ("x-xss-protection", "0"),
    ] {
        h.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
    if let Ok(v) = HeaderValue::from_str(&csp) {
        h.insert(HeaderName::from_static("content-security-policy"), v);
    }
    h.remove("x-powered-by");
    res
}

/// DNS-rebinding defence: only the loopback names of this server's own port. On port 80 a browser omits the port
/// from the Host header (RFC 9110, 7.2), so the bare loopback names pass there, and only there.
async fn host_guard(State(s): S, req: Request, next: Next) -> Response {
    let host = header(&req, HOST).unwrap_or("").to_lowercase();
    if !loopback(s.port).contains(&host) {
        return json_response(403, &json!({ "error": "forbidden host" }));
    }
    next.run(req).await
}

/// `Cache-Control: no-store` on every `/api/*` response.
async fn no_store(req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let api = path == "/api" || path.starts_with("/api/");
    let mut res = next.run(req).await;
    if api {
        res.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

fn is_read(method: &Method) -> bool {
    method == Method::GET || method == Method::HEAD
}

/// Write guard, on every request that is not a read: this server's Origin and the process token (the same answer
/// for either), then a JSON media type.
async fn write_guard(State(s): S, req: Request, next: Next) -> Response {
    if is_read(req.method()) {
        return next.run(req).await;
    }
    let origin = header(&req, HeaderName::from_static("origin")).unwrap_or("");
    let given = header(&req, HeaderName::from_static("x-theway-token"));
    let own_origin = loopback(s.port)
        .iter()
        .any(|h| origin == format!("http://{h}"));
    if !own_origin || !given.is_some_and(|g| same_secret(g, &s.token)) {
        return json_response(403, &json!({ "error": "forbidden" }));
    }
    let media = header(&req, CONTENT_TYPE)
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if media != "application/json" {
        return json_response(415, &json!({ "error": "unsupported media type" }));
    }
    next.run(req).await
}

/// Bodies over `MAX_BODY` get 413. Past the limit the body is read and dropped to its end, so the client always
/// reads the answer.
async fn body_limit(req: Request, next: Next) -> Response {
    if is_read(req.method()) {
        return next.run(req).await;
    }
    let (parts, mut body) = req.into_parts();
    let mut kept: Vec<u8> = Vec::new();
    let mut over = false;
    while let Some(frame) = poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
        let Ok(frame) = frame else {
            return invalid();
        };
        if let Ok(data) = frame.into_data()
            && !over
        {
            if kept.len() + data.len() > MAX_BODY {
                over = true;
                kept = Vec::new();
            } else {
                kept.extend_from_slice(&data);
            }
        }
    }
    if over {
        return json_response(413, &json!({ "error": "body too large" }));
    }
    next.run(Request::from_parts(parts, Body::from(kept))).await
}

async fn index(State(s): S, Extension(Nonce(nonce)): Extension<Nonce>) -> Response {
    (
        [
            (CONTENT_TYPE, "text/html; charset=utf-8"),
            (CACHE_CONTROL, "no-store"),
        ],
        page(&nonce, &s.token),
    )
        .into_response()
}

fn asset(kind: &'static str, body: &'static [u8]) -> Response {
    ([(CONTENT_TYPE, kind)], body).into_response()
}

async fn api_projects(State(s): S) -> Response {
    let list = projects(&s.ctx);
    let start = s
        .start
        .as_ref()
        .filter(|k| list.iter().any(|p| p["key"].as_str() == Some(k.as_str())));
    ok(json!({ "projects": list, "start": start }))
}

async fn api_changes(
    State(s): S,
    p: Result<Path<String>, PathRejection>,
) -> Result<Response, HandlerError> {
    let Some(key) = params(p) else {
        return Ok(not_found());
    };
    if !known_project(&s.ctx, &key) {
        return Ok(reply(unknown_project()));
    }
    Ok(ok(list_changes(&s.ctx, &key)?))
}

async fn api_archive(
    State(s): S,
    p: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, HandlerError> {
    let Some((key, dir)) = params(p) else {
        return Ok(not_found());
    };
    if !known_project(&s.ctx, &key) {
        return Ok(reply(unknown_project()));
    }
    let Some(archive) = dated_archives(&s.ctx, &key)
        .into_iter()
        .find(|e| e.reference == dir)
    else {
        return Ok(reply(Answer::error(404, "unknown archive folder")));
    };
    Ok(ok(change_detail(
        &s.ctx,
        &key,
        &archive.id.clone(),
        Some(&archive),
    )?))
}

async fn api_change(
    State(s): S,
    p: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, HandlerError> {
    let Some((key, id)) = params(p) else {
        return Ok(not_found());
    };
    if !known_project(&s.ctx, &key) {
        return Ok(reply(unknown_project()));
    }
    use crate::store::ChangeStore;
    if !s
        .ctx
        .store
        .active_ids(&key)
        .unwrap_or_default()
        .contains(&id)
    {
        return Ok(reply(Answer::error(404, "unknown change")));
    }
    Ok(ok(change_detail(&s.ctx, &key, &id, None)?))
}

async fn api_check(State(s): S, body: Bytes) -> Response {
    let b = body_json(&body);
    let Some(f) = fields(
        b.as_ref(),
        &[
            ("kind", false),
            ("project", true),
            ("name", false),
            ("text", false),
        ],
    ) else {
        return invalid();
    };
    let kind = match f[0].as_deref() {
        Some("workflows") => Kind::Workflows,
        Some("prompts") => Kind::Prompts,
        _ => return invalid(),
    };
    let (name, text) = (
        f[2].clone().unwrap_or_default(),
        f[3].clone().unwrap_or_default(),
    );
    reply(check_draft(&s.ctx, kind, f[1].as_deref(), &name, &text))
}

async fn api_edit(State(s): S, body: Bytes) -> Response {
    let b = body_json(&body);
    let f = fields(
        b.as_ref(),
        &[("project", true), ("name", false), ("text", false)],
    );
    let edit = b
        .as_ref()
        .and_then(|b| b.as_object())
        .and_then(|o| o.get("edit"))
        .and_then(workflow_edit_of);
    let (Some(f), Some(edit)) = (f, edit) else {
        return invalid();
    };
    let (name, text) = (
        f[1].clone().unwrap_or_default(),
        f[2].clone().unwrap_or_default(),
    );
    reply(edit_workflow(&s.ctx, f[0].as_deref(), &name, &text, &edit))
}

async fn api_new_file_text(body: Bytes) -> Response {
    let b = body_json(&body);
    let Some(f) = fields(b.as_ref(), &[("kind", false), ("description", false)]) else {
        return invalid();
    };
    let kind = f[0].clone().unwrap_or_default();
    if kind != "workflows" && kind != "prompts" {
        return invalid();
    }
    ok(json!({ "text": empty_text(&kind, &f[1].clone().unwrap_or_default()) }))
}

async fn api_change_check(body: Bytes) -> Response {
    let b = body_json(&body);
    let Some(f) = fields(b.as_ref(), &[("text", false)]) else {
        return invalid();
    };
    let errors: Vec<Json> = change_text_errors(&f[0].clone().unwrap_or_default())
        .into_iter()
        .map(|e| json!({ "text": e.text, "line": e.line }))
        .collect();
    ok(json!({ "errors": errors }))
}

/// The file a route names: its project (`None` for a global one) and its name.
type At = (Option<String>, String);

/// The routes of one kind of file in one scope: the file, its `PUT`, its history, a version and its restore.
fn file_routes(kind: Kind, global: bool) -> Router<Arc<Shared>> {
    let base = if global {
        format!("/api/{}/global/{{name}}", kind.folder())
    } else {
        format!("/api/{}/projects/{{key}}/{{name}}", kind.folder())
    };
    // The project and name of a path's parameters: `[name]` or `[key, name]`, then a version id when the route has
    // one.
    let at = move |mut v: Vec<String>| -> (At, Option<String>) {
        let id = if v.len() > if global { 1 } else { 2 } {
            v.pop()
        } else {
            None
        };
        let name = v.pop().unwrap_or_default();
        let project = if global { None } else { v.pop() };
        ((project, name), id)
    };
    let read = move |State(s): S, p: Result<Path<Vec<String>>, PathRejection>| async move {
        let Some(((project, name), _)) = params(p).map(at) else {
            return not_found();
        };
        reply(match kind {
            Kind::Workflows => workflow_file(&s.ctx, project.as_deref(), &name),
            Kind::Prompts => prompt_file(&s.ctx, project.as_deref(), &name),
        })
    };
    let save = move |State(s): S, p: Result<Path<Vec<String>>, PathRejection>, body: Bytes| async move {
        let Some(((project, name), _)) = params(p).map(at) else {
            return not_found();
        };
        let Some(f) = fields(
            body_json(&body).as_ref(),
            &[("text", false), ("base", true)],
        ) else {
            return invalid();
        };
        let text = f[0].clone().unwrap_or_default();
        reply(write_file(
            &s.ctx,
            kind,
            project.as_deref(),
            &name,
            &text,
            f[1].as_deref(),
        ))
    };
    let history = move |State(s): S, p: Result<Path<Vec<String>>, PathRejection>| async move {
        let Some(((project, name), _)) = params(p).map(at) else {
            return not_found();
        };
        reply(list_versions(&s.ctx, kind, project.as_deref(), &name))
    };
    let version = move |State(s): S, p: Result<Path<Vec<String>>, PathRejection>| async move {
        let Some(((project, name), id)) = params(p).map(at) else {
            return not_found();
        };
        reply(read_version(
            &s.ctx,
            kind,
            project.as_deref(),
            &name,
            &id.unwrap_or_default(),
        ))
    };
    let restore = move |State(s): S, p: Result<Path<Vec<String>>, PathRejection>, body: Bytes| async move {
        let Some(((project, name), id)) = params(p).map(at) else {
            return not_found();
        };
        let Some(f) = fields(body_json(&body).as_ref(), &[("base", true)]) else {
            return invalid();
        };
        reply(restore_version(
            &s.ctx,
            kind,
            project.as_deref(),
            &name,
            &id.unwrap_or_default(),
            f[0].as_deref(),
        ))
    };
    Router::new()
        .route(&base, get(read).put(save))
        .route(&format!("{base}/history"), get(history))
        .route(&format!("{base}/history/{{id}}"), get(version))
        .route(&format!("{base}/history/{{id}}/restore"), post(restore))
}

async fn api_change_file(
    State(s): S,
    p: Result<Path<(String, String, String)>, PathRejection>,
    body: Bytes,
) -> Response {
    let Some((key, id, name)) = params(p) else {
        return not_found();
    };
    let Some(f) = fields(
        body_json(&body).as_ref(),
        &[("text", false), ("base", false)],
    ) else {
        return invalid();
    };
    let (text, base) = (
        f[0].clone().unwrap_or_default(),
        f[1].clone().unwrap_or_default(),
    );
    reply(write_change_file(&s.ctx, &key, &id, &name, &text, &base))
}

async fn api_settings(State(s): S) -> Response {
    ok(read_settings(&s.ctx))
}

async fn api_save_settings(State(s): S, body: Bytes) -> Response {
    match body_json(&body).as_ref().and_then(settings_of) {
        None => invalid(),
        Some(settings) => reply(write_settings(&s.ctx, settings)),
    }
}

/// The app for the home `home`: `port` is the port the Host and Origin guards compare with, `start` the key of the
/// project the command was started in, `token` the process's write token, `log` the sink of the error log. `extra`'s
/// routes are merged in before the fallbacks and the layers, so every layer wraps them.
pub fn app(
    home: PathBuf,
    port: u16,
    start: Option<String>,
    token: String,
    log: Log,
    extra: Router,
) -> Router {
    let shared = Arc::new(Shared {
        ctx: Ctx::new(home),
        port,
        start,
        token,
        log,
    });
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
    let state = shared.clone();
    routes
        .with_state(shared.clone())
        .merge(extra)
        .fallback(|| async { not_found() })
        .method_not_allowed_fallback(|| async { not_found() })
        .layer(from_fn(body_limit))
        .layer(from_fn_with_state(state.clone(), write_guard))
        .layer(from_fn(no_store))
        .layer(from_fn_with_state(state.clone(), host_guard))
        .layer(from_fn(secure_headers))
        .layer(from_fn_with_state(state, error_log))
}

#[cfg(test)]
mod tests;

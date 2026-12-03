//! The dashboard's HTTP app: the Content-Security-Policy with a style nonce, the Host guard, the write guard, the page
//! and its embedded assets, the read API over the home, the check and write routes of workflow and prompt files, the
//! save route of a change's files, and the read and write routes of the sidebar's settings.

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::rejection::PathRejection;
use axum::extract::{Extension, Path, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONNECTION, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HOST, HeaderName,
    HeaderValue, ORIGIN, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_DNS_PREFETCH_CONTROL,
    X_FRAME_OPTIONS,
};
use axum::http::{Method, StatusCode};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::change::text::change_text_errors;
use crate::ids::{ChangeId, Kind, ProjectKey, StepFileName};
use crate::store::ChangeStore;
use crate::text::escaped;

use super::changes::{change_detail, dated_archives, list_changes};
use super::context::{Answer, Ctx, listed_project};
use super::files::{
    check_draft, edit_workflow, list_prompts, list_workflows, prompt_file, refused, workflow_file,
};
use super::new_file_text::empty_text;
use super::projects::projects;
use super::requests::{
    ChangeFileBody, CheckBody, EditBody, FileAt, NewFileBody, RestoreBody, SaveBody, Settings,
    TextBody, decode, invalid,
};
use super::write::{
    list_versions, read_settings, read_version, restore_version, write_change_file, write_file,
    write_settings,
};

/// Receives one line for each request answered with a status of 400 or more.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

const JSON_TYPE: &str = "application/json; charset=utf-8";

/// The largest body a write route takes, in bytes.
pub const MAX_BODY: usize = 1_048_576;

/// The most of a body the server reads. A body over `MAX_BODY` is read on up to this cap before the 413 is sent:
/// hyper reads an unread body once and then stops reading, so a fetch client still sending would get a connection
/// reset instead of the answer. Past the cap the 413 is sent and the connection closed.
const DRAIN_CAP: usize = 2 * MAX_BODY;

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

/// The page's style nonce, set on its response for the security-headers layer to put in the policy.
#[derive(Clone, Debug)]
struct Nonce(String);

/// The header of the process's write token.
const TOKEN_HEADER: HeaderName = HeaderName::from_static("x-theway-token");

/// What every route and guard reads.
struct Shared {
    ctx: Ctx,
    port: u16,
    start: Option<ProjectKey>,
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

fn json_response(status: StatusCode, body: &Json) -> Response {
    (
        status,
        [(CONTENT_TYPE, JSON_TYPE)],
        serde_json::to_string(body).unwrap_or_default(),
    )
        .into_response()
}

/// `res` carrying `cause` for the error log.
fn failed(mut res: Response, cause: String) -> Response {
    res.extensions_mut().insert(HandlerMessage(cause));
    res
}

/// The response of an answer; one of 500 or more carries its cause (its error message when it names none).
fn reply(a: Answer) -> Response {
    let res = json_response(a.status, &a.body);
    if !a.status.is_server_error() {
        return res;
    }
    let cause = a.cause.unwrap_or_else(|| {
        a.body["error"]
            .as_str()
            .map_or_else(|| a.body.to_string(), str::to_string)
    });
    failed(res, cause)
}

fn ok(body: Json) -> Response {
    json_response(StatusCode::OK, &body)
}

fn not_found() -> Response {
    json_response(StatusCode::NOT_FOUND, &json!({ "error": "not found" }))
}

/// The 413 answer, closing the connection: the rest of the body is not read.
fn too_large() -> Response {
    let mut res = json_response(
        StatusCode::PAYLOAD_TOO_LARGE,
        &json!({ "error": "body too large" }),
    );
    res.headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("close"));
    res
}

/// A path's parameters; `None` for a parameter that cannot be decoded, which gets 404.
fn params<T>(p: Result<Path<T>, PathRejection>) -> Option<T> {
    p.ok().map(|Path(t)| t)
}

/// A write's body, collected by `body_limit`.
#[derive(Clone, Debug)]
struct Collected(Bytes);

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

/// Whether two strings are equal, compared in constant time; only their length, which is not a secret, can end the
/// comparison early.
fn same_secret(a: &str, b: &str) -> bool {
    constant_time_eq::constant_time_eq(a.as_bytes(), b.as_bytes())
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
        let ms = start.elapsed().as_millis();
        (s.log)(&format!("{method} {path} {status} {ms}ms"));
    }
    res
}

/// The dashboard's security headers, on every response. The policy allows the page's own style nonce on the page
/// alone; every other response gets `style-src 'self'`.
async fn secure_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let style = match res.extensions().get::<Nonce>() {
        Some(Nonce(nonce)) => format!("'self' 'nonce-{nonce}'"),
        None => "'self'".to_string(),
    };
    let csp = format!(
        "default-src 'none'; script-src 'self'; style-src {style}; img-src 'self'; font-src 'self'; \
         connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    let h = res.headers_mut();
    for (name, value) in [
        (
            HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ),
        (
            HeaderName::from_static("cross-origin-opener-policy"),
            "same-origin",
        ),
        (HeaderName::from_static("origin-agent-cluster"), "?1"),
        (REFERRER_POLICY, "no-referrer"),
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (X_DNS_PREFETCH_CONTROL, "off"),
        (X_FRAME_OPTIONS, "DENY"),
        (
            HeaderName::from_static("x-permitted-cross-domain-policies"),
            "none",
        ),
    ] {
        h.insert(name, HeaderValue::from_static(value));
    }
    if let Ok(v) = HeaderValue::from_str(&csp) {
        h.insert(CONTENT_SECURITY_POLICY, v);
    }
    res
}

/// DNS-rebinding defence: only the loopback names of this server's own port. On port 80 a browser omits the port
/// from the Host header (RFC 9110, 7.2), so the bare loopback names pass there, and only there.
async fn host_guard(State(s): S, req: Request, next: Next) -> Response {
    let host = header(&req, HOST).unwrap_or("").to_lowercase();
    if !loopback(s.port).contains(&host) {
        return json_response(StatusCode::FORBIDDEN, &json!({ "error": "forbidden host" }));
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
    let origin = header(&req, ORIGIN).unwrap_or("");
    let given = header(&req, TOKEN_HEADER);
    let own_origin = loopback(s.port)
        .iter()
        .any(|h| origin == format!("http://{h}"));
    if !own_origin || !given.is_some_and(|g| same_secret(g, &s.token)) {
        return json_response(StatusCode::FORBIDDEN, &json!({ "error": "forbidden" }));
    }
    let media = header(&req, CONTENT_TYPE)
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if media != "application/json" {
        return json_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            &json!({ "error": "unsupported media type" }),
        );
    }
    next.run(req).await
}

/// Whether collecting a body failed on its length limit, not on the body itself: the limit's error is not an
/// `axum::Error`, the body's own errors are.
pub(super) fn over_limit(e: &axum::Error) -> bool {
    std::error::Error::source(e).is_none_or(|s| !s.is::<axum::Error>())
}

/// Collects the body of every request that is not a read, up to `DRAIN_CAP` bytes, for the handlers to read as
/// `Collected`: a body over `MAX_BODY` gets 413, one that cannot be read 400.
async fn body_limit(req: Request, next: Next) -> Response {
    if is_read(req.method()) {
        return next.run(req).await;
    }
    let (mut parts, body) = req.into_parts();
    let bytes = match to_bytes(body, DRAIN_CAP).await {
        Ok(b) if b.len() <= MAX_BODY => b,
        Ok(_) => return too_large(),
        Err(e) if over_limit(&e) => return too_large(),
        Err(_) => return reply(invalid()),
    };
    parts.extensions.insert(Collected(bytes));
    next.run(Request::from_parts(parts, Body::empty())).await
}

/// The page, with a fresh style nonce; a 500 when no random bytes can be had for it.
async fn index(State(s): S) -> Result<Response, HandlerError> {
    let nonce =
        random_hex(16).map_err(|e| HandlerError(format!("cannot make a style nonce: {e}")))?;
    let mut res = (
        [
            (CONTENT_TYPE, "text/html; charset=utf-8"),
            (CACHE_CONTROL, "no-store"),
        ],
        page(&nonce, &s.token),
    )
        .into_response();
    res.extensions_mut().insert(Nonce(nonce));
    Ok(res)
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
    let key = match listed_project(&s.ctx, &key) {
        Ok(k) => k,
        Err(a) => return Ok(reply(a)),
    };
    Ok(ok(list_changes(&s.ctx, &key)?))
}

async fn api_archive(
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

async fn api_change(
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

async fn api_check(State(s): S, Extension(body): Extension<Collected>) -> Response {
    let b: CheckBody = match decode(&body.0) {
        Ok(b) => b,
        Err(a) => return reply(a),
    };
    match refused(&s.ctx, b.kind, b.project.as_deref(), &b.name) {
        Ok((project, name)) => reply(check_draft(&s.ctx, project.as_ref(), &name, &b.text)),
        Err(a) => reply(a),
    }
}

async fn api_edit(State(s): S, Extension(body): Extension<Collected>) -> Response {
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

async fn api_new_file_text(Extension(body): Extension<Collected>) -> Response {
    match decode::<NewFileBody>(&body.0) {
        Ok(b) => ok(json!({ "text": empty_text(b.kind.folder(), &b.description) })),
        Err(a) => reply(a),
    }
}

async fn api_change_check(Extension(body): Extension<Collected>) -> Response {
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
fn file_routes(kind: Kind, global: bool) -> Router<Arc<Shared>> {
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

async fn api_change_file(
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
        &s.ctx, &key, &id, &name, &b.text, &b.base,
    ))
}

async fn api_settings(State(s): S) -> Response {
    ok(json!(read_settings(&s.ctx)))
}

async fn api_save_settings(State(s): S, Extension(body): Extension<Collected>) -> Response {
    match decode::<Settings>(&body.0).map(Settings::validate) {
        Ok(Some(settings)) => reply(write_settings(&s.ctx, settings)),
        Ok(None) => reply(invalid()),
        Err(a) => reply(a),
    }
}

/// What the app's routes and guards read, for the home `home`: `user_home` is the user's home folder the paths are
/// shown under as `~`, `port` the port the Host and Origin guards compare with, `start` the key of the project the
/// command was started in, `token` the process's write token, `log` the sink of the error log.
fn shared(
    home: PathBuf,
    user_home: Option<PathBuf>,
    port: u16,
    start: Option<ProjectKey>,
    token: String,
    log: Log,
) -> Arc<Shared> {
    Arc::new(Shared {
        ctx: Ctx::new(home, user_home),
        port,
        start,
        token,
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
    log: Log,
) -> Router {
    let state = shared(home, user_home, port, start, token, log);
    layered(routes(state.clone()), state)
}

/// `app` with `extra`'s routes merged in before the fallbacks and the layers.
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
    let state = shared(home, user_home, port, start, token, log);
    layered(routes(state.clone()).merge(extra), state)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

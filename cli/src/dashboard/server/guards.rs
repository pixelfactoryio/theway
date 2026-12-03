//! The request layers: the error log, the security headers, the Host and write guards, `no-store` and the body limit.

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HOST, HeaderName, HeaderValue, ORIGIN,
    REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_DNS_PREFETCH_CONTROL, X_FRAME_OPTIONS,
};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use serde_json::json;
use std::time::Instant;

use crate::dashboard::requests::invalid;
use crate::text::escaped;

use super::respond::{json_response, reply, too_large};
use super::{HandlerMessage, MAX_BODY, S};

/// The most of a body the server reads. A body over `MAX_BODY` is read on up to this cap before the 413 is sent:
/// hyper reads an unread body once and then stops reading, so a fetch client still sending would get a connection
/// reset instead of the answer. Past the cap the 413 is sent and the connection closed.
const DRAIN_CAP: usize = 2 * MAX_BODY;

/// The page's style nonce, set on its response for the security-headers layer to put in the policy.
#[derive(Clone, Debug)]
pub(super) struct Nonce(pub(super) String);

/// The header of the process's write token.
const TOKEN_HEADER: HeaderName = HeaderName::from_static("x-theway-token");

/// A write's body, collected by `body_limit`.
#[derive(Clone, Debug)]
pub(super) struct Collected(pub(super) Bytes);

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
pub(super) async fn error_log(State(s): S, req: Request, next: Next) -> Response {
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
pub(super) async fn secure_headers(req: Request, next: Next) -> Response {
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
pub(super) async fn host_guard(State(s): S, req: Request, next: Next) -> Response {
    let host = header(&req, HOST).unwrap_or("").to_lowercase();
    if !loopback(s.port).contains(&host) {
        return json_response(StatusCode::FORBIDDEN, &json!({ "error": "forbidden host" }));
    }
    next.run(req).await
}

/// `Cache-Control: no-store` on every `/api/*` response.
pub(super) async fn no_store(req: Request, next: Next) -> Response {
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
pub(super) async fn write_guard(State(s): S, req: Request, next: Next) -> Response {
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
pub(super) async fn body_limit(req: Request, next: Next) -> Response {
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

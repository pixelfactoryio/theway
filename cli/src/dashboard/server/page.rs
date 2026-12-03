//! The page and its embedded assets: the app's script and stylesheet and the two fonts.

use axum::extract::State;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};

use super::guards::Nonce;
use super::{HandlerError, S, random_hex};

pub(super) const APP_JS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../src/dashboard/generated/app.js.txt"
));
pub(super) const APP_CSS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../src/dashboard/generated/app.css.txt"
));
pub(super) const GEIST_MONO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../node_modules/@fontsource-variable/geist-mono/files/geist-mono-latin-wght-normal.woff2"
));
pub(super) const INTER: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2"
));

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

/// The page, with a fresh style nonce; a 500 when no random bytes can be had for it.
pub(super) async fn index(State(s): S) -> Result<Response, HandlerError> {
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

pub(super) fn asset(kind: &'static str, body: &'static [u8]) -> Response {
    ([(CONTENT_TYPE, kind)], body).into_response()
}

//! The JSON responses of the routes and the guards, and a route's decoded path parameters.

use axum::extract::Path;
use axum::extract::rejection::PathRejection;
use axum::http::StatusCode;
use axum::http::header::{CONNECTION, CONTENT_TYPE, HeaderValue};
use axum::response::{IntoResponse, Response};
use serde_json::{Value as Json, json};

use crate::dashboard::context::Answer;

use super::HandlerMessage;

const JSON_TYPE: &str = "application/json; charset=utf-8";

pub(super) fn json_response(status: StatusCode, body: &Json) -> Response {
    (
        status,
        [(CONTENT_TYPE, JSON_TYPE)],
        serde_json::to_string(body).unwrap_or_default(),
    )
        .into_response()
}

/// `res` carrying `cause` for the error log.
pub(super) fn failed(mut res: Response, cause: String) -> Response {
    res.extensions_mut().insert(HandlerMessage(cause));
    res
}

/// The response of an answer; one of 500 or more carries its cause (its error message when it names none).
pub(super) fn reply(a: Answer) -> Response {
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

pub(super) fn ok(body: Json) -> Response {
    json_response(StatusCode::OK, &body)
}

pub(super) fn not_found() -> Response {
    json_response(StatusCode::NOT_FOUND, &json!({ "error": "not found" }))
}

/// The 413 answer, closing the connection: the rest of the body is not read.
pub(super) fn too_large() -> Response {
    let mut res = json_response(
        StatusCode::PAYLOAD_TOO_LARGE,
        &json!({ "error": "body too large" }),
    );
    res.headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("close"));
    res
}

/// A path's parameters; `None` for a parameter that cannot be decoded, which gets 404.
pub(super) fn params<T>(p: Result<Path<T>, PathRejection>) -> Option<T> {
    p.ok().map(|Path(t)| t)
}

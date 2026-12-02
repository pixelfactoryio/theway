//! What every dashboard server module takes: the home and its store, and the answer a route gives.

use axum::http::StatusCode;
use serde_json::{Value as Json, json};
use std::path::PathBuf;

use crate::store::ChangeStore;
use crate::store::files::{FileStore, file_store};

/// The home of the dashboard and its store.
pub struct Ctx {
    pub home: PathBuf,
    pub store: FileStore,
}

impl Ctx {
    pub fn new(home: PathBuf) -> Self {
        let store = file_store(&home);
        Self { home, store }
    }
}

/// What a route answers: its status and JSON body, and for a status of 500 or more the cause the error log prints.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub status: StatusCode,
    pub body: Json,
    pub cause: Option<String>,
}

impl Answer {
    pub fn ok(body: Json) -> Self {
        Self::with(StatusCode::OK, body)
    }

    /// An answer of `status` with `body`.
    pub fn with(status: StatusCode, body: Json) -> Self {
        Self {
            status,
            body,
            cause: None,
        }
    }

    /// An error answer: `{"error": <message>}`.
    pub fn error(status: StatusCode, message: &str) -> Self {
        Self::with(status, json!({ "error": message }))
    }

    /// A 500 answering `{"error": <message>}`, with `cause` for the error log.
    pub fn failed(message: &str, cause: String) -> Self {
        Self {
            cause: Some(cause),
            ..Self::error(StatusCode::INTERNAL_SERVER_ERROR, message)
        }
    }
}

/// Whether `key` is a project the store lists. Route parameters arrive decoded, so each is checked before use.
pub fn known_project(ctx: &Ctx, key: &str) -> bool {
    ctx.store.project_keys().iter().any(|k| k == key)
}

/// The answer to a route naming a project the store does not list.
pub fn unknown_project() -> Answer {
    Answer::error(StatusCode::NOT_FOUND, "unknown project")
}

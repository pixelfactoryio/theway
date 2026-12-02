//! What every dashboard server module takes: the home and its store, and the answer a route gives.

use axum::http::StatusCode;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Mutex;

use crate::ids::ProjectKey;
use crate::store::ChangeStore;
use crate::store::files::{FileStore, file_store};

/// The home of the dashboard, its store, the user's home folder taken at start (`None` when it cannot be found), and
/// the lock its file writes hold from their base check to their write.
pub struct Ctx {
    pub home: PathBuf,
    pub store: FileStore,
    pub user_home: Option<PathBuf>,
    pub writes: Mutex<()>,
}

impl Ctx {
    pub fn new(home: PathBuf, user_home: Option<PathBuf>) -> Self {
        let store = file_store(&home);
        Self {
            home,
            store,
            user_home,
            writes: Mutex::new(()),
        }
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

/// Whether `key` is a project the store lists.
pub fn known_project(ctx: &Ctx, key: &ProjectKey) -> bool {
    ctx.store.project_keys().contains(key)
}

/// The answer to a route naming a project the store does not list.
pub fn unknown_project() -> Answer {
    Answer::error(StatusCode::NOT_FOUND, "unknown project")
}

/// The project a request names, parsed and listed by the store; else the `unknown project` answer. Route parameters
/// arrive decoded, so each is parsed before use.
pub fn listed_project(ctx: &Ctx, raw: &str) -> Result<ProjectKey, Answer> {
    ProjectKey::parse(raw)
        .ok()
        .filter(|k| known_project(ctx, k))
        .ok_or_else(unknown_project)
}

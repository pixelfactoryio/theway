//! What every dashboard server module takes: the home and its store, and the answer a route gives.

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

/// What a route answers: its status and JSON body.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub body: Json,
}

impl Answer {
    pub fn ok(body: Json) -> Self {
        Self { status: 200, body }
    }

    /// An error answer: `{"error": <message>}`.
    pub fn error(status: u16, message: &str) -> Self {
        Self {
            status,
            body: json!({ "error": message }),
        }
    }
}

/// Whether `key` is a project the store lists. Route parameters arrive decoded, so each is checked before use.
pub fn known_project(ctx: &Ctx, key: &str) -> bool {
    ctx.store.project_keys().iter().any(|k| k == key)
}

/// The answer to a route naming a project the store does not list.
pub fn unknown_project() -> Answer {
    Answer::error(404, "unknown project")
}

//! What every dashboard server module takes: the home, the answer a route gives, and a path written with `~`.

use axum::http::StatusCode;
use serde_json::{Value as Json, json};
use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf};
use std::sync::Mutex;

use crate::ids::ProjectKey;
use crate::io::shown;
use crate::project::project_keys;

/// The home of the dashboard, the user's home folder taken at start (`None` when it cannot be found), and the lock its
/// file writes hold from their base check to their write.
pub struct Ctx {
    pub home: PathBuf,
    pub user_home: Option<PathBuf>,
    pub writes: Mutex<()>,
}

impl Ctx {
    pub fn new(home: PathBuf, user_home: Option<PathBuf>) -> Self {
        Self {
            home,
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

/// Whether `key` is a project of the home.
pub fn known_project(ctx: &Ctx, key: &ProjectKey) -> bool {
    project_keys(&ctx.home).contains(key)
}

/// The answer to a route naming a project the home does not have.
pub fn unknown_project() -> Answer {
    Answer::error(StatusCode::NOT_FOUND, "unknown project")
}

/// The project a request names, parsed and a project of the home; else the `unknown project` answer. Route parameters
/// arrive decoded, so each is parsed before use.
pub fn listed_project(ctx: &Ctx, raw: &str) -> Result<ProjectKey, Answer> {
    ProjectKey::parse(raw)
        .ok()
        .filter(|k| known_project(ctx, k))
        .ok_or_else(unknown_project)
}

/// `path` with `home` written `~` when the path is under it, else the path unchanged.
pub fn tilde_path(path: &str, home: &str) -> String {
    if home.is_empty() || home == MAIN_SEPARATOR_STR {
        return path.to_string();
    }
    let base = home.strip_suffix(MAIN_SEPARATOR_STR).unwrap_or(home);
    if path == base {
        return "~".to_string();
    }
    match path.strip_prefix(base) {
        Some(rest) if rest.starts_with(MAIN_SEPARATOR_STR) => format!("~{rest}"),
        _ => path.to_string(),
    }
}

/// `path` with the user's home directory, taken at start, written `~`.
pub fn tilde(ctx: &Ctx, path: &Path) -> String {
    // Without a home folder, no path is under it.
    let home = ctx.user_home.as_deref().map(shown).unwrap_or_default();
    tilde_path(&shown(path), &home)
}

#[cfg(test)]
mod tests;

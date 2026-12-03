//! The home's workflow and prompt files as the dashboard reads them: `GET /api/workflows`, `GET /api/prompts` and
//! each file's route, the check of a draft and a workflow's edit. A global file is read with the global folders only;
//! a project's file as that project resolves it.

mod file;
mod prompts;
mod workflows;

pub use file::{check_draft, edit_workflow, prompt_file, workflow_file};
pub use prompts::list_prompts;
pub use workflows::list_workflows;

use axum::http::StatusCode;
use serde_json::{Value as Json, json};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::ids::{Kind, ProjectKey, StepFileName};
use crate::io::PathError;
use crate::project::project_dir;

use super::context::{Answer, Ctx, listed_project};

/// The absolute path of a file of the global folder (`None`) or of the project's own.
pub fn abs_path(ctx: &Ctx, project: Option<&ProjectKey>, name: &StepFileName) -> PathBuf {
    let kind = name.kind();
    let dir = match project {
        None => ctx.home.join(kind.folder()),
        Some(p) => project_dir(&ctx.home, p).join(kind.folder()),
    };
    dir.join(format!("{name}{}", kind.ext()))
}

/// A line without the prefix naming its own file.
fn own(line: &str, prefix: &str) -> String {
    line.strip_prefix(prefix).unwrap_or(line).to_string()
}

/// Files by name, then a global file before a project's, then by project key.
fn by_file(a: (&str, Option<&str>), b: (&str, Option<&str>)) -> Ordering {
    a.0.cmp(b.0).then_with(|| match (a.1, b.1) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(x), Some(y)) => x.cmp(y),
    })
}

/// The project (`None`: the global folder) and the name of `kind` a request names, parsed: the project first, then
/// the name. Else the answer refusing them: an invalid or unlisted project, then an invalid name.
pub fn refused(
    ctx: &Ctx,
    kind: Kind,
    project: Option<&str>,
    name: &str,
) -> Result<(Option<ProjectKey>, StepFileName), Answer> {
    let project = project.map(|p| listed_project(ctx, p)).transpose()?;
    let name = StepFileName::parse(kind, name)
        .map_err(|_| Answer::error(StatusCode::NOT_FOUND, "unknown file"))?;
    Ok((project, name))
}

/// The 500 answer to a file that cannot be read, its error kept for the error log.
pub fn cannot_read(path: &Path, e: std::io::Error) -> Answer {
    Answer::failed(
        "cannot be read",
        format!("cannot be read: {}", PathError::new(path, e)),
    )
}

/// A check line with the line of the file it names.
fn file_error(text: String, line: Option<usize>) -> Json {
    json!({ "text": text, "line": line })
}

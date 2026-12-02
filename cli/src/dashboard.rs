//! `theway dashboard`: the HTTP server, its API over the home, and the workflow views and edits it serves.

pub mod changes;
pub mod context;
pub mod files;
pub mod find_prompt;
pub mod new_file_text;
pub mod projects;
pub mod requests;
pub mod server;
mod workflow;
pub mod write;

pub use workflow::{draw, edit, view};

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::error::CliError;
use crate::ids::{PROJECT_KEY_MAX, ProjectKey};
use crate::io::{Env, shown};
use crate::output::{info, print, warning};
use crate::project::{Claim, claim_key, project_root};

/// The start project's key: the key derived from the current directory once it claims its folder (`claim_key`), with
/// the warnings to print. `None`, with a warning, when that key is longer than 200 characters or its folder is claimed
/// by another root; the error when the current directory cannot be read.
fn start_key(env: &Env) -> Result<(Option<ProjectKey>, Vec<String>), CliError> {
    let home: &Path = &env.home;
    let root = shown(&project_root(env)?);
    let Ok(key) = ProjectKey::from_root(&root) else {
        return Ok((
            None,
            vec![format!(
                "project key for {root} is longer than {PROJECT_KEY_MAX} characters; the dashboard has no start project"
            )],
        ));
    };
    Ok(match claim_key(home, &key, &root) {
        Claim::Taken(recorded) => (
            None,
            vec![format!(
                "project key {key} is used by {recorded}; the dashboard has no start project for {root}"
            )],
        ),
        Claim::Ok(w) => (Some(key), w.into_iter().collect()),
    })
}

/// Resolves when the process gets SIGINT or SIGTERM (Ctrl-C on Windows). The signal streams are made before it is
/// returned, so a signal sent once it exists is handled.
#[cfg(unix)]
fn stopped() -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut int = signal(SignalKind::interrupt())?;
    let mut term = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = int.recv() => {}
            _ = term.recv() => {}
        }
    })
}

#[cfg(windows)]
fn stopped() -> std::io::Result<impl Future<Output = ()>> {
    let mut c = tokio::signal::windows::ctrl_c()?;
    Ok(async move {
        c.recv().await;
    })
}

/// How long the requests in flight when the server is stopped are given to finish.
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(1);

/// `theway dashboard [--port <n>]`: serves the dashboard on `127.0.0.1` until SIGINT or SIGTERM, then stops accepting
/// and gives the requests in flight `SHUTDOWN_DEADLINE` to finish, so a client holding a request open does not hold
/// the process; the error when the server cannot start.
pub fn run(env: &Env, port: u16) -> Result<(), CliError> {
    let token = server::random_hex(32).map_err(CliError::Message)?;
    let (start, warnings) = start_key(env)?;
    for w in warnings {
        warning(&w);
    }
    let message = |e: std::io::Error| CliError::Message(e.to_string());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(message)?;
    let home = env.home.clone();
    let user_home = env.user_home.clone();
    runtime.block_on(async move {
        let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                return Err(CliError::Message(format!(
                    "port {port} is in use; pass --port <n>"
                )));
            }
            Err(e) => return Err(message(e)),
        };
        let bound = listener.local_addr().map_err(message)?.port();
        // Two listeners of the same signals: one starts the graceful shutdown, the other its deadline.
        let stop = stopped().map_err(message)?;
        let deadline = stopped().map_err(message)?;
        let app = server::app(home, user_home, bound, start, token, Arc::new(info));
        print(&format!("theway dashboard: http://127.0.0.1:{bound}/\n"));
        tokio::select! {
            served = axum::serve(listener, app).with_graceful_shutdown(stop) => served.map_err(message),
            () = async {
                deadline.await;
                tokio::time::sleep(SHUTDOWN_DEADLINE).await;
            } => Ok(()),
        }
    })
}

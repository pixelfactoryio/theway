//! `theway dashboard`: the HTTP server, its API over the home, and the workflow views and edits it serves.

pub mod changes;
pub mod context;
pub mod files;
pub mod find_prompt;
pub mod new_file_text;
pub mod projects;
pub mod server;
mod workflow;
pub mod write;

pub use workflow::{draw, edit, form, view, yaml_nodes};

use axum::Router;
use std::path::Path;
use std::sync::Arc;

use crate::io::{shown, theway_home};
use crate::output::{error, info, print, warning};
use crate::project::{Claim, claim_key, key_of, project_root};

/// The start project's key: the key derived from the current directory once it claims its folder (`claim_key`), with
/// the warnings to print. `None`, with a warning, when that key is longer than 200 characters or its folder is claimed
/// by another root; the error line when the current directory cannot be read.
fn start_key(home: &Path) -> Result<(Option<String>, Vec<String>), String> {
    let root = shown(&project_root()?);
    let key = key_of(&root);
    if key.chars().count() > 200 {
        return Ok((
            None,
            vec![format!(
                "project key for {root} is longer than 200 characters; the dashboard has no start project"
            )],
        ));
    }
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

/// `theway dashboard [--port <n>]`: serves the dashboard on `127.0.0.1` until SIGINT or SIGTERM. Returns the exit
/// code: 0 once stopped by a signal, 1 when the server cannot start.
pub fn cmd_dashboard(port: u16) -> i32 {
    let token = match server::random_hex(32) {
        Ok(t) => t,
        Err(e) => return error(&e),
    };
    let home = theway_home();
    let (start, warnings) = match start_key(&home) {
        Ok(s) => s,
        Err(e) => return error(&e),
    };
    for w in warnings {
        warning(&w);
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => return error(&e.to_string()),
    };
    runtime.block_on(async move {
        let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                return error(&format!("port {port} is in use; pass --port <n>"));
            }
            Err(e) => return error(&e.to_string()),
        };
        let bound = match listener.local_addr() {
            Ok(a) => a.port(),
            Err(e) => return error(&e.to_string()),
        };
        let stop = match stopped() {
            Ok(s) => s,
            Err(e) => return error(&e.to_string()),
        };
        let app = server::app(home, bound, start, token, Arc::new(info), Router::new());
        print(&format!("theway dashboard: http://127.0.0.1:{bound}/\n"));
        match axum::serve(listener, app)
            .with_graceful_shutdown(stop)
            .await
        {
            Ok(()) => 0,
            Err(e) => error(&e.to_string()),
        }
    })
}

//! The watch of the home: a recursive OS watcher through a debouncer, which sends `()` on the dashboard's broadcast
//! channel after each batch of file events, each rescan and each watcher error.

use notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, Debouncer, new_debouncer};
use std::path::Path;
use std::time::Duration;
use tokio::sync::broadcast::Sender;

/// How long the debouncer gathers a burst of file events into one batch.
const DEBOUNCE: Duration = Duration::from_millis(200);

/// A running watch of the home; dropping it stops the watch.
pub type Watch = Debouncer<RecommendedWatcher>;

/// Watches `home` recursively and sends `()` on `changed` after each debounced batch, rescan or watcher error; the
/// error when the watcher cannot be created or cannot watch `home`. Its `watch` call has returned when it returns.
pub fn watch(home: &Path, changed: Sender<()>) -> Result<Watch, notify::Error> {
    let mut debouncer = new_debouncer(DEBOUNCE, move |_: DebounceEventResult| {
        // No receiver (no page open) is not an error: the next page refetches on its own load.
        let _ = changed.send(());
    })?;
    debouncer.watcher().watch(home, RecursiveMode::Recursive)?;
    Ok(debouncer)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

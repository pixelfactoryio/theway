//! The watch of the home: a recursive OS watcher through a debouncer, which sends `()` on the dashboard's broadcast
//! channel after each batch of file events, each rescan and each watcher error. A batch whose every path is under
//! `<home>/cache`, the cache of locked commits, sends nothing.

use notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, Debouncer, new_debouncer};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::broadcast::Sender;

/// How long the debouncer gathers a burst of file events into one batch.
const DEBOUNCE: Duration = Duration::from_millis(200);

/// A running watch of the home; dropping it stops the watch.
pub type Watch = Debouncer<RecommendedWatcher>;

/// `<home>/cache` as the events may name it: under the home as given, and under the home's canonical path, which
/// macOS reports events under when the home is reached through a symlink. The home is canonicalized once.
fn cache_prefixes(home: &Path) -> Vec<PathBuf> {
    let mut prefixes = vec![home.join("cache")];
    if let Ok(canonical) = dunce::canonicalize(home) {
        let cache = canonical.join("cache");
        if !prefixes.contains(&cache) {
            prefixes.push(cache);
        }
    }
    prefixes
}

/// Whether a batch is worth a `changed` event: a rescan, or a batch with a path outside every cache prefix.
fn worth_sending(batch: &DebounceEventResult, cache: &[PathBuf]) -> bool {
    match batch {
        Ok(DebouncedEventBatch::Events(events)) => {
            events.is_empty()
                || events
                    .iter()
                    .any(|e| !cache.iter().any(|c| e.path.starts_with(c)))
        }
        _ => true,
    }
}

/// Watches `home` recursively and sends `()` on `changed` after each debounced batch, rescan or watcher error, except
/// a batch whose every path is under `<home>/cache`; the error when the watcher cannot be created or cannot watch
/// `home`. Its `watch` call has returned when it returns.
pub fn watch(home: &Path, changed: Sender<()>) -> Result<Watch, notify::Error> {
    let cache = cache_prefixes(home);
    let mut debouncer = new_debouncer(DEBOUNCE, move |batch: DebounceEventResult| {
        if worth_sending(&batch, &cache) {
            // No receiver (no page open) is not an error: the next page refetches on its own load.
            let _ = changed.send(());
        }
    })?;
    debouncer.watcher().watch(home, RecursiveMode::Recursive)?;
    Ok(debouncer)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;

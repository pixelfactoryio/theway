//! The watch of a temporary home: a write is sent as `()`, a home that cannot be watched is an error.

use std::time::Duration;
use tokio::sync::broadcast::channel;

use super::watch;

#[tokio::test]
async fn a_write_under_the_home_is_sent() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join("projects").join("p")).unwrap();
    let (changed, mut changes) = channel(16);
    let _watch = watch(home.path(), changed).unwrap();
    std::fs::write(
        home.path().join("projects").join("p").join("change.yaml"),
        "x",
    )
    .unwrap();
    let got = tokio::time::timeout(Duration::from_secs(5), changes.recv()).await;
    assert_eq!(got, Ok(Ok(())));
}

#[test]
fn a_home_that_does_not_exist_is_an_error() {
    let home = tempfile::tempdir().unwrap();
    let (changed, _) = channel(16);
    assert!(watch(&home.path().join("missing"), changed).is_err());
}

#[tokio::test]
async fn a_write_under_the_cache_is_not_sent_and_one_elsewhere_is() {
    // A tempdir is under a symlink on macOS (/var -> /private/var), where events name the canonical path.
    let home = tempfile::tempdir().unwrap();
    let cached = home.path().join("cache").join("acme").join("tools");
    std::fs::create_dir_all(&cached).unwrap();
    std::fs::create_dir_all(home.path().join("projects").join("p")).unwrap();
    let (changed, mut changes) = channel(16);
    let _watch = watch(home.path(), changed).unwrap();
    // FSEvents may still report the folders made before the watch: wait for a quiet second first.
    for _ in 0..10 {
        if tokio::time::timeout(Duration::from_secs(1), changes.recv())
            .await
            .is_err()
        {
            break;
        }
    }
    std::fs::create_dir_all(cached.join("sha").join("prompts")).unwrap();
    std::fs::write(cached.join("sha").join("prompts").join("a.md"), "x").unwrap();
    let got = tokio::time::timeout(Duration::from_secs(2), changes.recv()).await;
    assert!(got.is_err(), "a write under the cache was sent: {got:?}");
    std::fs::write(home.path().join("lock.yaml"), "x").unwrap();
    let got = tokio::time::timeout(Duration::from_secs(5), changes.recv()).await;
    assert_eq!(got, Ok(Ok(())));
}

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

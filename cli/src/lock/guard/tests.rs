//! The lock of the home: waiting, its one warning, and release.

use std::fs::{OpenOptions, TryLockError};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::{HomeLock, lock_file};

/// A second handle on the lock file of `home`, as another process holds one.
fn other_handle(home: &std::path::Path) -> std::fs::File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_file(home))
        .unwrap()
}

#[test]
fn acquire_creates_the_cache_and_an_empty_lock_file_and_warns_nothing() {
    let home = tempfile::tempdir().unwrap();
    let mut warned = Vec::new();
    let guard = HomeLock::acquire(home.path(), &mut |w| warned.push(w.to_string())).unwrap();
    assert!(guard.is_locked());
    assert!(warned.is_empty());
    // Its length, not its bytes: on Windows the lock covers reads from another handle.
    assert_eq!(std::fs::metadata(lock_file(home.path())).unwrap().len(), 0);
    drop(guard);
    // Released on drop, and the file is kept.
    assert!(lock_file(home.path()).is_file());
    other_handle(home.path()).try_lock().unwrap();
}

#[test]
fn a_held_lock_makes_try_report_it_would_block() {
    let home = tempfile::tempdir().unwrap();
    let guard = HomeLock::acquire(home.path(), &mut |_| {}).unwrap();
    assert!(matches!(
        other_handle(home.path()).try_lock(),
        Err(TryLockError::WouldBlock)
    ));
    drop(guard);
    other_handle(home.path()).try_lock().unwrap();
}

#[test]
fn a_second_acquire_waits_for_the_holder_and_warns_once() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().to_path_buf();
    // The holder: a second handle on the file, locked.
    HomeLock::acquire(&path, &mut |_| {}).unwrap();
    let holder = other_handle(&path);
    holder.lock().unwrap();
    let (warned, warnings) = mpsc::channel::<String>();
    let (acquired, done) = mpsc::channel::<()>();
    let waiter = thread::spawn(move || {
        let guard = HomeLock::acquire(&path, &mut |w| warned.send(w.to_string()).unwrap()).unwrap();
        acquired.send(()).unwrap();
        guard.is_locked()
    });
    let line = warnings.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(
        line,
        format!(
            "waiting for the file lock on {}",
            lock_file(home.path()).display()
        )
    );
    // It does not return while the holder holds the lock.
    assert!(done.recv_timeout(Duration::from_millis(300)).is_err());
    holder.unlock().unwrap();
    done.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(waiter.join().unwrap());
    // The sink was called exactly once.
    assert!(warnings.try_recv().is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn a_temporary_folder_and_a_missing_path_are_not_nfs() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!super::on_nfs(dir.path()));
    assert!(!super::on_nfs(&dir.path().join("missing")));
}

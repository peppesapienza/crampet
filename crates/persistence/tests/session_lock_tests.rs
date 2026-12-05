//! SessionLockTests.swift.

mod support;

use crampet_persistence::SessionLock;
use crampet_persistence::lock::State;
use crampet_primitives::error::Code;
use support::{TemporaryFolder, settled_probe};

#[tokio::test]
async fn a_held_lock_is_held_and_a_released_one_free() {
    let folder = TemporaryFolder::new();
    let path = folder.join("session/session.lock");

    let mut lock = SessionLock::take(&path).unwrap();
    assert_eq!(SessionLock::probe(&path), State::Held);

    lock.release();
    assert_eq!(settled_probe(&path).await, State::Free);
}

#[tokio::test]
async fn dropping_the_lock_lets_go() {
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    let lock = SessionLock::take(&path).unwrap();
    assert_eq!(SessionLock::probe(&path), State::Held);

    drop(lock);

    assert_eq!(settled_probe(&path).await, State::Free);
}

#[test]
fn releasing_twice_changes_nothing() {
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    let mut lock = SessionLock::take(&path).unwrap();
    lock.release();
    let mut next = SessionLock::take(&path).unwrap();

    lock.release();

    assert_eq!(SessionLock::probe(&path), State::Held);
    next.release();
}

#[test]
fn without_a_lock_file_the_lock_is_unknown() {
    let folder = TemporaryFolder::new();
    assert_eq!(
        SessionLock::probe(&folder.join("session.lock")),
        State::Unknown
    );
}

#[tokio::test]
async fn probing_does_not_take_the_lock_from_its_writer() {
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    let mut lock = SessionLock::take(&path).unwrap();

    for _ in 0..3 {
        assert_eq!(SessionLock::probe(&path), State::Held);
    }

    lock.release();
    // A probe of a free lock mustn't keep it either.
    assert_eq!(settled_probe(&path).await, State::Free);
    let mut next = SessionLock::take(&path).unwrap();
    next.release();
}

#[test]
fn a_session_has_one_writer() {
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    let mut lock = SessionLock::take(&path).unwrap();

    let error = SessionLock::take(&path).unwrap_err();

    assert_eq!(error.code, Code::StorageFailed);
    assert!(
        error.message.contains("another process holds it"),
        "{error}"
    );
    lock.release();
}

/// The processes a session starts mustn't keep its lock when its own process dies.
#[tokio::test]
async fn a_child_process_does_not_inherit_the_lock() {
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    let mut lock = SessionLock::take(&path).unwrap();
    let mut child = if cfg!(windows) {
        std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
    } else {
        std::process::Command::new("sleep").arg("30").spawn()
    }
    .unwrap();

    lock.release();

    let state = settled_probe(&path).await;
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(state, State::Free);
}

/// Unix only: Windows has no mode bits that keep a file's owner from opening it.
#[cfg(unix)]
#[test]
fn a_lock_file_it_cant_open_is_unreadable_not_missing() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    SessionLock::take(&path).unwrap().release();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();

    let state = SessionLock::probe(&path);
    let readable = fs::File::open(&path).is_ok();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

    // Root opens anything.
    assert_eq!(
        state,
        if readable {
            State::Free
        } else {
            State::Unreadable
        }
    );
}

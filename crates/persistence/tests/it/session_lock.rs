use crate::support;

use crampet_persistence::SessionLock;
use crampet_persistence::lock::State;
use crampet_primitives::error::Code;
use support::{TemporaryFolder, settled_probe};

#[tokio::test]
async fn dropping_the_lock_lets_go() {
    // Given a held lock
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    let lock = SessionLock::take(&path).unwrap();
    assert_eq!(SessionLock::probe(&path), State::Held);

    // When it's dropped
    drop(lock);

    // Then it's free
    assert_eq!(settled_probe(&path).await, State::Free);
}

#[test]
fn releasing_twice_leaves_the_next_holders_lock() {
    // Given a released lock that another took
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    let mut lock = SessionLock::take(&path).unwrap();
    lock.release();
    let mut next = SessionLock::take(&path).unwrap();

    // When the first is released again
    lock.release();

    // Then the second still holds
    assert_eq!(SessionLock::probe(&path), State::Held);
    next.release();
}

#[test]
fn without_a_lock_file_the_lock_is_unknown() {
    // Given no lock file
    let folder = TemporaryFolder::new();

    // When / Then probing says so
    assert_eq!(
        SessionLock::probe(&folder.join("session.lock")),
        State::Unknown
    );
}

#[tokio::test]
async fn probing_never_takes_the_lock() {
    // Given a held lock
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    let mut lock = SessionLock::take(&path).unwrap();

    // When probed again and again; Then it stays held
    for _ in 0..3 {
        assert_eq!(SessionLock::probe(&path), State::Held);
    }

    // And once released, a probe doesn't keep it from the next writer
    lock.release();
    assert_eq!(settled_probe(&path).await, State::Free);
    let mut next = SessionLock::take(&path).unwrap();
    next.release();
}

#[test]
fn a_session_has_one_writer() {
    // Given a held lock
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    let mut lock = SessionLock::take(&path).unwrap();

    // When a second writer takes it
    let error = SessionLock::take(&path).unwrap_err();

    // Then it's refused
    assert_eq!(error.code, Code::StorageFailed);
    assert!(
        error.message.contains("another process holds it"),
        "{error}"
    );
    lock.release();
}

/// The processes a session starts mustn't keep its lock when its own process dies.
#[tokio::test]
async fn a_child_process_doesnt_inherit_the_lock() {
    // Given a child started while the lock is held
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

    // When the writer lets go
    lock.release();
    let state = settled_probe(&path).await;
    let _ = child.kill();
    let _ = child.wait();

    // Then the lock is free although the child still runs
    assert_eq!(state, State::Free);
}

/// Unix only: Windows has no mode bits that keep a file's owner from opening it.
#[cfg(unix)]
#[test]
fn a_lock_file_it_cant_open_is_unreadable_not_missing() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    // Given a lock file with no permissions
    let folder = TemporaryFolder::new();
    let path = folder.join("session.lock");
    SessionLock::take(&path).unwrap().release();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();

    // When probed
    let state = SessionLock::probe(&path);
    let readable = fs::File::open(&path).is_ok();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

    // Then it's unreadable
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

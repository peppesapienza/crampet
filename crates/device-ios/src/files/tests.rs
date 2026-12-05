//! `ExclusiveLockTests.swift`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crampet_primitives::error::Code;

use super::{with_exclusive_lock, with_exclusive_lock_if_free};
use crate::test_support::Temporary;

#[tokio::test]
async fn if_free_does_not_run_while_someone_holds_the_lock() {
    let file = Temporary::path("crampet-lock");
    let ran = with_exclusive_lock(&file.0, || async {
        with_exclusive_lock_if_free(&file.0, || async { Ok(true) }).await
    })
    .await
    .unwrap();
    assert_eq!(ran, None);
    let again = with_exclusive_lock_if_free(&file.0, || async { Ok(true) })
        .await
        .unwrap();
    assert_eq!(again, Some(true), "free again once released");
}

#[tokio::test(flavor = "multi_thread")]
async fn waits_for_the_holder() {
    let file = Temporary::path("crampet-lock");
    let ran = Arc::new(AtomicBool::new(false));
    // The waiter starts once the holder has the lock, so the order doesn't depend on scheduling.
    let waiter = with_exclusive_lock(&file.0, || async {
        let waiter = {
            let (path, ran) = (file.0.clone(), ran.clone());
            tokio::spawn(async move {
                with_exclusive_lock(&path, || async {
                    ran.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .await
            })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            !ran.load(Ordering::SeqCst),
            "the waiter doesn't run while the lock is held"
        );
        Ok(waiter)
    })
    .await
    .unwrap();
    waiter.await.unwrap().unwrap();
    assert!(ran.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_lock_file_removed_while_held_is_another_lock() {
    let file = Temporary::path("crampet-lock");
    let ran = with_exclusive_lock(&file.0, || async {
        std::fs::remove_file(&file.0).unwrap();
        with_exclusive_lock_if_free(&file.0, || async { Ok(true) }).await
    })
    .await
    .unwrap();
    assert_eq!(ran, Some(true), "a new file is a new lock");
    assert!(file.0.exists());
}

#[tokio::test]
async fn a_folder_that_cant_be_created_is_a_crampet_error() {
    let file = Temporary::path("crampet-lock");
    std::fs::write(&file.0, "").unwrap();
    let lock = file.0.join("inside/x.lock");
    let error = with_exclusive_lock(&lock, || async { Ok(()) })
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Internal);
}

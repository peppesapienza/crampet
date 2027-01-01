//! Tool calls log, turns write `trace.json`, and a restart starts both over.

use std::collections::HashMap;
use std::fs;
use std::future::Future;
use std::sync::Arc;
use std::time::SystemTime;

use crampet_agent_tools::{SecretScope, TraceRecorder};
use crampet_device::trace::{Action, Entry, Kind, Outcome};
use crampet_persistence::{EventLog, SessionFolder};
use crampet_primitives::{SecretRedaction, SessionId};

use super::{Screen, TraceLog};
use crate::live_session::LiveSession;
use crate::session_event::SessionEvent;

#[tokio::test]
async fn logging_leaves_the_trace_file_to_the_turns_save() {
    with_trace_log(None, |trace, recorder, folder| async move {
        // Given an entry, logged
        recorder.record_user("Tap the second item");
        trace.log().await.unwrap();
        assert!(!folder.trace().exists());

        // When the turn saves, with nothing new to log
        trace.save().await.unwrap();

        // Then the file holds the entry
        assert_eq!(folder.read_trace().unwrap().entries().len(), 1);
    })
    .await;
}

#[tokio::test]
async fn restarting_writes_only_the_new_recording() {
    with_trace_log(None, |trace, recorder, folder| async move {
        // Given a saved recording
        recorder.record_user("Tap the first item");
        recorder.record_user("Go back");
        trace.save().await.unwrap();

        // When it starts over
        trace.restart().await;
        recorder.record_user("Tap the second item");
        trace.save().await.unwrap();

        // Then the file holds only the new entry
        let saved = folder.read_trace().unwrap();
        let entries = saved.entries();
        assert_eq!(entries.len(), 1);
        assert!(
            matches!(&entries[0], Entry::User { text, .. } if text == "Tap the second item"),
            "Not the new recording: {entries:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn actions_keep_the_screen_they_left_and_a_restart_does_not_reuse_its_name() {
    with_trace_log(Some(vec![1, 2, 3]), |trace, recorder, folder| async move {
        // Given two actions logged at once
        recorder.record(action());
        recorder.record(action());
        trace.log().await.unwrap();
        // Words alone leave the screen as it was.
        recorder.record_user("Again");
        trace.log().await.unwrap();

        // When the recording starts over and records another
        trace.restart().await;
        recorder.record(action());
        trace.save().await.unwrap();

        // Then one picture per log, never overwritten
        let shape: Vec<String> = events(&folder)
            .into_iter()
            .map(|event| match event {
                SessionEvent::TraceAction { .. } => "action".to_owned(),
                SessionEvent::ArtifactCreated { path } => path,
                event => format!("{event:?}"),
            })
            .collect();
        assert_eq!(
            shape,
            [
                "action",
                "action",
                "walk~screens/001.jpg",
                "action",
                "walk~screens/002.jpg"
            ]
        );
        let first = fs::read(folder.artifacts().join("walk~screens").join("001.jpg")).unwrap();
        assert_eq!(first, [1, 2, 3]);
    })
    .await;
}

#[tokio::test]
async fn no_picture_logs_nothing() {
    // Given a driver with no picture
    with_trace_log(None, |trace, recorder, folder| async move {
        recorder.record(action());

        // When the action is logged
        trace.log().await.unwrap();

        // Then no picture is stored
        assert_eq!(events(&folder).len(), 1);
        assert!(!folder.artifacts().exists());
    })
    .await;
}

fn action() -> Entry {
    Entry::Action(
        Action::new(
            SystemTime::now(),
            Kind::HideKeyboard,
            None,
            Outcome::Changed,
        )
        .unwrap(),
    )
}

fn events(folder: &SessionFolder) -> Vec<SessionEvent> {
    EventLog::<SessionEvent>::entries(&folder.events(), 1)
        .unwrap()
        .into_iter()
        .map(|entry| entry.event)
        .collect()
}

/// A trace log over a new session in the temporary directory, whose screens are `screen`.
async fn with_trace_log<F, Fut>(screen: Option<Vec<u8>>, body: F)
where
    F: FnOnce(TraceLog, Arc<TraceRecorder>, SessionFolder) -> Fut,
    Fut: Future<Output = ()>,
{
    let id = SessionId::new();
    let root = std::env::temp_dir().join(id.to_string());
    fs::create_dir_all(&root).unwrap();
    let folder = SessionFolder::new(&root);
    let session =
        Arc::new(LiveSession::new(id, folder.clone(), SecretRedaction::default()).unwrap());
    let recorder = Arc::new(TraceRecorder::new(SecretScope::new(HashMap::new())));
    let screens: Screen = Arc::new(move |_| {
        let screen = screen.clone();
        Box::pin(async move { screen })
    });
    let trace = TraceLog::new(Arc::clone(&recorder), session, Some(screens));
    body(trace, recorder, folder).await;
    let _ = fs::remove_dir_all(&root);
}

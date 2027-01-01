use crate::support;

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use async_trait::async_trait;
use crampet_engine::session_event::SessionState;
use crampet_engine::{SessionKind, SessionSummary};

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, RunId, SessionId};
use crampet_projects::Project;
use crampet_workspace::sessions::{SessionListModel, SessionListing};

/// Answers each call with the next canned list.
#[derive(Debug, Default)]
struct FakeListing {
    answers: Vec<Vec<SessionSummary>>,
    failure: Mutex<Option<CrampetError>>,
    calls: Mutex<usize>,
}

impl FakeListing {
    fn new(answers: Vec<Vec<SessionSummary>>) -> Arc<Self> {
        Arc::new(Self {
            answers,
            ..Self::default()
        })
    }

    fn calls(&self) -> usize {
        *self.calls.lock().unwrap()
    }
}

#[async_trait]
impl SessionListing for FakeListing {
    async fn sessions(
        &self,
        _project: &Project,
        _limit: usize,
    ) -> Result<Vec<SessionSummary>, CrampetError> {
        let call = {
            let mut calls = self.calls.lock().unwrap();
            *calls += 1;
            *calls - 1
        };
        let answer = self.answers[call.min(self.answers.len() - 1)].clone();
        if let Some(failure) = self.failure.lock().unwrap().clone() {
            return Err(failure);
        }
        Ok(answer)
    }
}

fn sample() -> SessionSummary {
    SessionSummary {
        id: SessionId::new(),
        kind: SessionKind::Run,
        state: SessionState::Completed,
        started_at: SystemTime::now(),
        ended_at: Some(SystemTime::now()),
        run: Some(RunId::new()),
        flows: Vec::new(),
    }
}

#[tokio::test]
async fn opens_with_the_projects_sessions() {
    // Given a project with one session
    let session = sample();
    let listing = FakeListing::new(vec![vec![session.clone()]]);
    let mut model = SessionListModel::new(listing);

    // When it's opened
    model.open(support::fake()).await;

    // Then it's listed
    assert_eq!(model.sessions, [session]);
    assert!(model.failure.is_none());
}

#[tokio::test]
async fn refreshing_before_opening_lists_nothing() {
    // Given a model with no project
    let listing = FakeListing::new(vec![vec![sample()]]);
    let mut model = SessionListModel::new(listing.clone());

    // When it refreshes
    model.refresh().await;

    // Then nothing is read
    assert_eq!(model.sessions, [] as [crampet_engine::SessionSummary; 0]);
    assert_eq!(listing.calls(), 0);
}

#[tokio::test]
async fn a_failed_read_keeps_the_list_and_says_why() {
    // Given a listed project whose next read fails
    let first = sample();
    let listing = FakeListing::new(vec![vec![first.clone()]]);
    let mut model = SessionListModel::new(listing.clone());
    model.open(support::fake()).await;
    *listing.failure.lock().unwrap() = Some(CrampetError::new(Code::StorageFailed, "locked"));

    // When it refreshes
    model.refresh().await;

    // Then the list stays and the failure shows
    assert_eq!(model.sessions, [first]);
    assert_eq!(
        model.failure.as_ref().map(|e| e.code),
        Some(Code::StorageFailed)
    );
}

#[tokio::test]
async fn an_earlier_read_that_answers_late_doesnt_overwrite_a_later_one() {
    // Given an opening read that has its answer but hasn't handed it back
    let (older, newer) = (sample(), sample());
    let listing = FakeListing::new(vec![
        vec![older.clone()],
        vec![newer.clone(), older.clone()],
    ]);
    let mut model = SessionListModel::new(listing);
    let late = model.opening(support::fake()).unwrap().run().await;

    // When a refresh answers before it's applied
    model.refresh().await;
    model.apply(late);

    // Then the later list stays
    assert_eq!(model.sessions, [newer, older]);
}

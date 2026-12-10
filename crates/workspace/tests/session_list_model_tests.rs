//! `SessionListModelTests.swift`.

mod support;

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_engine::{SessionKind, SessionState, SessionSummary};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, RunId, SessionId};
use crampet_projects::Project;
use crampet_workspace::sessions::{SessionListModel, SessionListing};

/// Answers each call with the next canned list, after its delay.
#[derive(Debug, Default)]
struct FakeListing {
    answers: Vec<Vec<SessionSummary>>,
    delays: Vec<Duration>,
    failure: Mutex<Option<CrampetError>>,
    calls: Mutex<usize>,
}

impl FakeListing {
    fn new(answers: Vec<Vec<SessionSummary>>, delays: Vec<Duration>) -> Arc<Self> {
        Arc::new(Self {
            answers,
            delays,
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
        // Chosen before the delay, so a slow call keeps the answer it was asked for.
        let answer = self.answers[call.min(self.answers.len() - 1)].clone();
        if let Some(delay) = self.delays.get(call) {
            tokio::time::sleep(*delay).await;
        }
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
    let session = sample();
    let listing = FakeListing::new(vec![vec![session.clone()]], Vec::new());
    let mut model = SessionListModel::new(listing);

    model.open(support::fake()).await;

    assert_eq!(model.sessions, [session]);
    assert!(model.failure.is_none());
}

#[tokio::test]
async fn refreshing_before_opening_lists_nothing() {
    let listing = FakeListing::new(vec![vec![sample()]], Vec::new());
    let mut model = SessionListModel::new(listing.clone());

    model.refresh().await;

    assert_eq!(model.sessions, [] as [crampet_engine::SessionSummary; 0]);
    assert_eq!(listing.calls(), 0);
}

#[tokio::test]
async fn a_failed_read_keeps_the_list_and_says_why() {
    let first = sample();
    let listing = FakeListing::new(vec![vec![first.clone()]], Vec::new());
    let mut model = SessionListModel::new(listing.clone());
    model.open(support::fake()).await;
    *listing.failure.lock().unwrap() = Some(CrampetError::new(Code::StorageFailed, "locked"));

    model.refresh().await;

    assert_eq!(model.sessions, [first]);
    assert_eq!(
        model.failure.as_ref().map(|e| e.code),
        Some(Code::StorageFailed)
    );
}

/// Swift starts `open`, then a `refresh` while it waits; here the view runs the two reads apart
/// and hands their answers back in the order they come.
#[tokio::test]
async fn a_slow_earlier_read_doesnt_overwrite_a_later_one() {
    let (older, newer) = (sample(), sample());
    let listing = FakeListing::new(
        vec![vec![older.clone()], vec![newer.clone(), older.clone()]],
        vec![Duration::from_millis(300), Duration::ZERO],
    );
    let mut model = SessionListModel::new(listing);

    let slow = model.opening(support::fake()).unwrap();
    let slow = tokio::spawn(slow.run());
    tokio::time::sleep(Duration::from_millis(100)).await;
    model.refresh().await;
    model.apply(slow.await.unwrap());

    assert_eq!(model.sessions, [newer, older]);
}

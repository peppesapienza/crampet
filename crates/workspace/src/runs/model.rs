//! `RunModel.swift`.

use std::sync::Arc;

use crampet_primitives::{CrampetError, SessionId};

use super::RunViewState;
use crate::sessions::{SessionEvents, follow};

/// A run session as the Runs screen shows it: follows `SessionEvents` and folds each entry into
/// `state`. Dropping `follow`'s future (leaving the screen) stops following while the session
/// goes on in Engine.
#[derive(Debug)]
pub struct RunModel {
    pub state: RunViewState,
    /// Why following stopped, if it did not end with the session or a cancellation.
    pub failure: Option<CrampetError>,
    sessions: Arc<dyn SessionEvents>,
    session: Option<SessionId>,
}

impl RunModel {
    pub fn new(sessions: Arc<dyn SessionEvents>) -> Self {
        Self {
            state: RunViewState::default(),
            failure: None,
            sessions,
            session: None,
        }
    }

    /// Applies the entries of `id` until the session ends or the stream fails. Following the same
    /// session again resumes after the last entry applied; another session starts from an empty
    /// state.
    pub async fn follow(&mut self, id: &SessionId) {
        if self.session.as_ref() != Some(id) {
            self.session = Some(*id);
            self.state = RunViewState::default();
        }
        self.failure = None;
        let sessions = Arc::clone(&self.sessions);
        let state = &mut self.state;
        let seq = state.last_seq + 1;
        let followed = follow(sessions.as_ref(), id, seq, |entries| {
            let mut next = state.clone();
            for entry in &entries {
                next.apply(entry);
            }
            *state = next;
        })
        .await;
        if let Err(error) = followed {
            self.failure = Some(error);
        }
    }
}

//! `RunModel.swift`.

use std::sync::Arc;

use crampet_primitives::{CrampetError, SessionId};

use super::RunViewState;
use crate::sessions::{SessionEvents, following};
use crate::step::Step;

/// A run session as the Runs screen shows it: follows `SessionEvents` and folds each entry into
/// `state`. Dropping `follow`'s step (leaving the screen) stops following while the session goes
/// on in Engine.
#[derive(Debug)]
pub struct RunModel {
    pub state: RunViewState,
    /// Why following stopped, if it did not end with the session or a cancellation.
    pub failure: Option<CrampetError>,
    sessions: Arc<dyn SessionEvents>,
    session: Option<SessionId>,
    /// The latest `follow`: an earlier one's entries, still arriving, are dropped.
    following: u64,
}

impl RunModel {
    pub fn new(sessions: Arc<dyn SessionEvents>) -> Self {
        Self {
            state: RunViewState::default(),
            failure: None,
            sessions,
            session: None,
            following: 0,
        }
    }

    /// Applies the entries of `id` until the session ends or the stream fails. Following the same
    /// session again resumes after the last entry applied; another session starts from an empty
    /// state.
    pub async fn follow(&mut self, id: &SessionId) {
        self.begin_follow(id).run(self).await;
    }

    pub fn begin_follow(&mut self, id: &SessionId) -> Step<Self> {
        if self.session.as_ref() != Some(id) {
            self.session = Some(*id);
            self.state = RunViewState::default();
        }
        self.failure = None;
        self.following += 1;
        let generation = self.following;
        following(
            Arc::clone(&self.sessions),
            *id,
            self.state.last_seq + 1,
            move |model: &mut Self, entries| {
                if model.following == generation {
                    // Applied to a copy, so the view sees the batch at once or not at all.
                    let mut next = model.state.clone();
                    for entry in &entries {
                        next.apply(entry);
                    }
                    model.state = next;
                }
            },
            move |model: &mut Self, error| {
                if model.following == generation {
                    model.failure = Some(error);
                }
            },
        )
    }
}

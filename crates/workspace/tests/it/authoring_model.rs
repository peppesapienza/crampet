//! The Author screen's model on a fake engine: what it asks to
//! start, the replies its buttons send, and following the recorded session.

use crate::support;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use crampet_device::DeviceId;
use crampet_engine::session_event::{AuthoringState, PlanRecord};
use crampet_engine::{AuthoringReply, AuthoringRequest};

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::Project;
use crampet_workspace::authoring::{AuthoringModel, AuthoringSessions, AuthoringViewState};
use crampet_workspace::evidence::PreviewEvidence;
use crampet_workspace::sessions::{Pacing, SessionReplay};

#[derive(Debug)]
struct FakeAuthoring {
    session: SessionId,
    requests: Mutex<Vec<AuthoringRequest>>,
    replies: Mutex<Vec<AuthoringReply>>,
    cancelled: Mutex<Vec<SessionId>>,
    start_fails: Mutex<bool>,
    replies_fail: Mutex<bool>,
}

impl FakeAuthoring {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            session: SessionId::new(),
            requests: Mutex::default(),
            replies: Mutex::default(),
            cancelled: Mutex::default(),
            start_fails: Mutex::new(false),
            replies_fail: Mutex::new(false),
        })
    }
}

#[async_trait]
impl AuthoringSessions for FakeAuthoring {
    async fn start_authoring_session(
        &self,
        _project: &Project,
        request: AuthoringRequest,
    ) -> Result<SessionId, CrampetError> {
        if *self.start_fails.lock().unwrap() {
            return Err(CrampetError::new(
                Code::AgentBackendUnavailable,
                "claude isn't installed",
            ));
        }
        self.requests.lock().unwrap().push(request);
        Ok(self.session)
    }

    async fn reply(&self, _session: &SessionId, reply: AuthoringReply) -> Result<(), CrampetError> {
        if *self.replies_fail.lock().unwrap() {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                "Nothing waits for that",
            ));
        }
        self.replies.lock().unwrap().push(reply);
        Ok(())
    }

    async fn cancel(&self, session: &SessionId) {
        self.cancelled.lock().unwrap().push(*session);
    }
}

fn project(environments: &[&str]) -> Project {
    support::project(environments, Some("iPhone 17"))
}

fn model(control: &Arc<FakeAuthoring>) -> AuthoringModel {
    let mut model = AuthoringModel::new(
        control.clone(),
        Arc::new(SessionReplay::fixture(
            "authored-flow",
            control.session,
            Pacing::Immediate,
        )),
        None,
    );
    model.open(project(&["staging"]));
    model
}

fn plan(intents: &[&str]) -> PlanRecord {
    PlanRecord {
        intents: intents.iter().map(|i| (*i).to_owned()).collect(),
        reused_flows: Vec::new(),
        vars: Vec::new(),
        secrets: Vec::new(),
        questions: Vec::new(),
    }
}

#[tokio::test]
async fn the_only_environment_is_picked() {
    // Given a project with one environment
    let mut model = model(&FakeAuthoring::new());

    // Then it's picked on opening
    assert_eq!(model.environments(), ["staging"]);
    assert_eq!(model.environment.as_deref(), Some("staging"));

    // When a project that still has it opens
    model.open(project(&["local", "staging"]));

    // Then the pick stays
    assert_eq!(model.environment.as_deref(), Some("staging"));

    // When a project without it opens
    model.open(project(&["local", "prod"]));

    // Then nothing is picked
    assert_eq!(model.environment, None);
}

#[tokio::test]
async fn starts_the_trimmed_intent_in_the_environment_on_the_device() {
    // Given a model with no intent, which can't start
    let control = FakeAuthoring::new();
    let mut model = model(&control);
    assert!(!model.can_start());
    model.intent = "  Continue past the welcome \n".to_owned();
    assert!(model.can_start());

    // When a padded intent is started on a simulator
    model.start(Some(DeviceId::new("SIM-1"))).await;

    // Then the request carries it trimmed
    assert_eq!(model.session(), Some(&control.session));
    assert!(!model.can_start());
    let request = control.requests.lock().unwrap()[0].clone();
    assert_eq!(request.intent, "Continue past the welcome");
    assert_eq!(request.environment.as_deref(), Some("staging"));
    assert_eq!(request.device, Some(DeviceId::new("SIM-1")));
}

#[tokio::test]
async fn a_start_that_fails_shows_why() {
    // Given an agent backend that's missing
    let control = FakeAuthoring::new();
    let mut model = model(&control);
    *control.start_fails.lock().unwrap() = true;
    model.intent = "Tap".to_owned();

    // When a session is started
    model.start(None).await;

    // Then there's none, and the failure shows
    assert_eq!(model.session(), None);
    assert_eq!(
        model.failure.as_ref().map(|e| e.code),
        Some(Code::AgentBackendUnavailable)
    );
}

#[tokio::test]
async fn follows_the_session_to_its_end() {
    // Given a started session
    let mut model = model(&FakeAuthoring::new());
    model.intent = "Continue past the welcome".to_owned();
    model.start(None).await;

    // When it's followed
    model.follow().await;

    // Then it ends done and can't be cancelled
    assert_eq!(model.state().phase, Some(AuthoringState::Done));
    assert_eq!(model.state().last_seq, 54);
    assert!(!model.can_cancel());
    assert!(model.stream_failure().is_none());
}

#[tokio::test]
async fn the_screens_are_found_among_the_sessions_files() {
    // Given a followed session with one of its two screens on disk
    let control = FakeAuthoring::new();
    let folder = PathBuf::from("/sessions/x");
    let mut model = AuthoringModel::new(
        control.clone(),
        Arc::new(SessionReplay::fixture(
            "authored-flow",
            control.session,
            Pacing::Immediate,
        )),
        Some(Arc::new(PreviewEvidence::new(
            &folder,
            &[("walk~screens/001.jpg", 10), ("driver.log", 5)],
            HashMap::new(),
            None,
        ))),
    );
    model.open(project(&["staging"]));
    model.intent = "Continue past the welcome".to_owned();
    model.start(None).await;
    model.follow().await;

    // When the screens are looked for
    model.find_screens().await;

    // Then only the one on disk is found
    // The second isn't among the files yet: it waits for the next read.
    assert_eq!(
        model.screens(),
        &HashMap::from([(
            "walk~screens/001.jpg".to_owned(),
            folder
                .join("artifacts")
                .join("walk~screens")
                .join("001.jpg"),
        )])
    );
}

#[tokio::test]
async fn an_approved_plan_is_sent_as_an_edit_first_only_if_it_differs() {
    // Given whether the session's plan has been read before approving
    for (is_followed, edits) in [(false, true), (true, false)] {
        let control = FakeAuthoring::new();
        let mut model = model(&control);
        model.intent = "Tap".to_owned();
        model.start(None).await;
        if is_followed {
            model.follow().await;
        }
        let approved = model.state().plan.clone().unwrap_or_else(|| plan(&["Tap"]));

        // When the plan is approved
        model.approve(approved.clone()).await;

        // Then an unchanged plan is only approved
        let mut expected = vec![AuthoringReply::ApprovePlan];
        if edits {
            expected.insert(0, AuthoringReply::EditPlan(approved));
        }
        assert_eq!(*control.replies.lock().unwrap(), expected, "{is_followed}");
    }
}

#[tokio::test]
async fn a_refused_reply_shows_why() {
    // Given a session that waits for nothing
    let control = FakeAuthoring::new();
    let mut model = model(&control);
    model.intent = "Tap".to_owned();
    model.start(None).await;
    *control.replies_fail.lock().unwrap() = true;

    // When a reply is sent
    model.reply(AuthoringReply::ApproveRecording).await;

    // Then the refusal shows
    assert_eq!(
        model.failure.as_ref().map(|e| e.code),
        Some(Code::InvalidArguments)
    );
    assert!(!model.is_replying());
}

#[tokio::test]
async fn cancels_a_live_session_only() {
    // Given no session yet
    let control = FakeAuthoring::new();
    let mut model = model(&control);

    // When cancel is pressed
    model.cancel().await;

    // Then nothing happens
    assert!(control.cancelled.lock().unwrap().is_empty());

    // Given a live session
    model.intent = "Tap".to_owned();
    model.start(None).await;
    assert!(model.can_cancel());

    // When cancel is pressed
    model.cancel().await;

    // Then it's cancelled
    assert_eq!(*control.cancelled.lock().unwrap(), [control.session]);
}

#[tokio::test]
async fn reset_clears_an_ended_session_only() {
    // Given a live session
    let control = FakeAuthoring::new();
    let mut model = model(&control);
    model.intent = "Continue past the welcome".to_owned();
    model.start(None).await;

    // When it's reset
    model.reset();

    // Then it stays
    assert_eq!(model.session(), Some(&control.session));

    // Given the session ended
    model.follow().await;

    // When it's reset
    model.reset();

    // Then the screen is empty again, keeping the environment
    assert_eq!(model.session(), None);
    assert_eq!(model.intent, "");
    assert_eq!(model.environment.as_deref(), Some("staging"));
    assert_eq!(model.state(), &AuthoringViewState::default());
}

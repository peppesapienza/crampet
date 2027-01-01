//! The reducer over `authored-flow`, a scripted session
//! recorded from Engine's authoring pipeline (read in place): the plan sent back once, then
//! answered and approved; a dangerous tap allowed once; the recording approved, polished by the
//! Synthesiser pass, verified and saved. Then a few events for what it doesn't show.

use crate::support;

use std::sync::LazyLock;

use crampet_engine::Engine;
use crampet_engine::session_event::{
    AuthoringState, FlowRecord, FlowText, TraceAction, TraceOutcome,
};
use crampet_engine::session_event::{SessionEntry, SessionEvent};

use crampet_execution::RunResultStatus;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use crampet_workspace::authoring::{
    AuthoringViewState, Change, ChangeKind, Item, PlanProgress, Question, Recording, Saved,
};
use crampet_workspace::sessions::SessionReplay;

static ENTRIES: LazyLock<Vec<SessionEntry>> = LazyLock::new(|| {
    Engine::recorded_events(&SessionReplay::fixture_folder("authored-flow"), 1)
        .expect("the fixture reads")
});

/// The fold through the entry that reaches `phase` for the `occurrence`th time.
fn through(phase: AuthoringState, occurrence: usize) -> AuthoringViewState {
    let mut seen = 0;
    let mut state = AuthoringViewState::default();
    for entry in ENTRIES.iter() {
        state.apply(entry);
        if matches!(&entry.event, SessionEvent::AuthoringStateChanged { state, .. } if *state == phase)
        {
            seen += 1;
            if seen == occurrence {
                return state;
            }
        }
    }
    panic!("The log never reaches {phase:?} {occurrence} times");
}

fn state(events: Vec<SessionEvent>) -> AuthoringViewState {
    let entries: Vec<SessionEntry> = events
        .into_iter()
        .zip(1u32..)
        .map(|(event, seq)| {
            support::entry(u64::from(seq), support::date(99.0 + f64::from(seq)), event)
        })
        .collect();
    AuthoringViewState::of(&entries)
}

fn tap() -> TraceAction {
    TraceAction {
        tool: "tap".to_owned(),
        target: Some("#a".to_owned()),
        detail: None,
        outcome: TraceOutcome::Changed,
        message: None,
    }
}

fn artifact(path: &str) -> SessionEvent {
    SessionEvent::ArtifactCreated {
        path: path.to_owned(),
    }
}

fn changed(state: AuthoringState) -> SessionEvent {
    SessionEvent::AuthoringStateChanged { state, error: None }
}

fn screens(state: &AuthoringViewState) -> Vec<Option<String>> {
    state
        .timeline
        .iter()
        .filter_map(|entry| match &entry.item {
            Item::Action { screen, .. } => Some(screen.clone()),
            _ => None,
        })
        .collect()
}

fn failed_record() -> FlowRecord {
    FlowRecord {
        flow_id: FlowId::new("a.b"),
        status: RunResultStatus::Failed,
        duration_ms: 10,
        stopped_at: None,
        error: None,
        app_state: None,
    }
}

fn text(raw: &str) -> FlowText {
    FlowText {
        id: FlowId::new("a.b"),
        text: raw.to_owned(),
    }
}

#[test]
fn the_plan_waits_for_review_with_its_question() {
    // When the log is folded to the first plan review
    let state = through(AuthoringState::AwaitingPlanReview, 1);

    // Then the plan and its open question await a reply
    assert_eq!(state.intent.as_deref(), Some("Continue past the welcome"));
    assert_eq!(
        state.flow_id,
        Some(FlowId::new("authored.continue-past-the-welcome"))
    );
    assert_eq!(state.environment.as_deref(), Some("staging"));
    assert!(state.awaits_reply());
    let plan = state.plan.as_ref().unwrap();
    assert_eq!(plan.intents, ["Continue past the welcome"]);
    assert_eq!(plan.reused_flows, [FlowId::new("app.home")]);
    let answers: Vec<Option<&str>> = plan.questions.iter().map(|q| q.answer.as_deref()).collect();
    assert_eq!(answers, [None]);
    assert!(!state.is_plan_approved);
}

#[test]
fn the_plans_progress_leads_up_to_its_approval() {
    // When / Then each point of the log reads as its progress
    assert_eq!(
        AuthoringViewState::default().plan_progress(),
        Some(PlanProgress::Drafting)
    );
    assert_eq!(
        through(AuthoringState::Planning, 1).plan_progress(),
        Some(PlanProgress::Drafting)
    );
    assert_eq!(
        through(AuthoringState::AwaitingPlanReview, 1).plan_progress(),
        Some(PlanProgress::InReview { steps: 1 })
    );
    assert_eq!(
        through(AuthoringState::Planning, 2).plan_progress(),
        Some(PlanProgress::Revising)
    );
    assert_eq!(through(AuthoringState::Exploring, 1).plan_progress(), None);
}

#[test]
fn a_revised_plan_replaces_the_first() {
    // When the log is folded to the second plan review
    let state = through(AuthoringState::AwaitingPlanReview, 2);

    // Then the new plan shows, with the feedback in the timeline
    assert_eq!(state.plan.as_ref().unwrap().intents, ["Tap Continue"]);
    assert!(
        state
            .timeline
            .iter()
            .any(|e| e.item == Item::PlanRevisionRequested("Say what the step taps".to_owned()))
    );
}

#[test]
fn the_question_names_the_dangerous_label() {
    // When the log is folded to the question
    let state = through(AuthoringState::NeedsInput, 1);

    // Then it names the label to confirm, after a refused tap
    assert!(state.is_plan_approved);
    assert_eq!(
        state.plan.as_ref().unwrap().questions[0].answer.as_deref(),
        Some("The default one")
    );
    assert_eq!(
        state.question,
        Some(Question {
            text: "May I tap Continue?".to_owned(),
            confirms: vec!["Continue".to_owned()],
        })
    );
    assert_eq!(state.current_model(), Some("claude-sonnet-5-5"));
    let outcomes: Vec<TraceOutcome> = state
        .timeline
        .iter()
        .filter_map(|entry| match &entry.item {
            Item::Action { action, .. } => Some(action.outcome),
            _ => None,
        })
        .collect();
    assert_eq!(outcomes, [TraceOutcome::Failed]);
}

#[test]
fn each_action_has_the_screen_it_left() {
    // When the whole log is folded
    let state = AuthoringViewState::of(ENTRIES.iter());

    // Then each action has its screen
    assert_eq!(
        state.screens,
        ["walk~screens/001.jpg", "walk~screens/002.jpg"]
    );
    let shown: Vec<Option<String>> = screens(&state);
    assert_eq!(
        shown,
        [
            Some("walk~screens/001.jpg".to_owned()),
            Some("walk~screens/002.jpg".to_owned())
        ]
    );
}

#[test]
fn only_the_walks_screens_are_screens_and_go_with_the_latest_action() {
    // Given a screen logged after a mark, then flows' evidence, some in folders like `walk`
    let state = state(vec![
        SessionEvent::TraceAction { action: tap() },
        SessionEvent::TraceAction { action: tap() },
        SessionEvent::TraceStepMarked {
            intent: "Tap a".to_owned(),
            assertions: Vec::new(),
        },
        artifact("walk~screens/001.jpg"),
        // The verification's evidence isn't a screen of the walk.
        artifact("authored.a/001-s1.snapshot.json"),
        // Nor a flow's whose id is `trace`, or `walk`.
        artifact("trace/001-s1.snapshot.json"),
        artifact("walk/001-s1.snapshot.json"),
    ]);

    // Then only the walk's screen counts, on the last action
    assert_eq!(state.screens, ["walk~screens/001.jpg"]);
    assert_eq!(
        screens(&state),
        [None, Some("walk~screens/001.jpg".to_owned())]
    );
}

#[test]
fn the_synthesiser_pass_shows_as_a_diff_of_the_deterministic_draft() {
    // When the log is folded to verification
    let state = through(AuthoringState::Verifying, 1);

    // Then the changes show by step, before the draft they made
    let review = state.review.clone().unwrap();
    assert_eq!(review.flow_fields, [] as [std::string::String; 0]);
    let change =
        |id: &str, kind: ChangeKind, intent: &str, was: Option<&str>, action: &str| Change {
            id: id.to_owned(),
            kind,
            intent: intent.to_owned(),
            was: was.map(str::to_owned),
            action: action.to_owned(),
        };
    let intent = || ChangeKind::Changed {
        fields: vec!["intent".to_owned()],
    };
    assert_eq!(
        review.changes,
        [
            change(
                "s1",
                intent(),
                "Open the app on its welcome",
                Some("Run app.home"),
                "runFlow"
            ),
            change(
                "s2",
                intent(),
                "Continue past the welcome",
                Some("Tap Continue"),
                "tapOn"
            ),
            change(
                "a1",
                ChangeKind::Added,
                "Continue stays on screen",
                None,
                "assertVisible"
            ),
        ]
    );
    assert!(!review.diff.is_empty());
    // At the review's own entry, before the draft it made.
    let items: Vec<&Item> = state
        .timeline
        .iter()
        .rev()
        .take(3)
        .rev()
        .map(|e| &e.item)
        .collect();
    assert_eq!(
        items[0],
        &Item::Reviewed {
            review,
            is_dropped: false
        }
    );
    assert_eq!(items[1], &Item::Draft { attempt: 1 });
}

#[test]
fn a_new_draft_drops_the_last_verification_and_the_failed_passs_changes() {
    // Given a polished draft that fails, then the deterministic one
    let base = text("crampet: 0\n");

    // When they're folded
    let state = state(vec![
        SessionEvent::DraftReviewed {
            deterministic: base.clone(),
        },
        SessionEvent::DraftSynthesized {
            attempt: 1,
            flow: text("crampet: 0\nname: x\n"),
        },
        SessionEvent::DraftVerified {
            attempt: 1,
            run: 1,
            runs: 3,
            result: failed_record(),
        },
        SessionEvent::DraftSynthesized {
            attempt: 2,
            flow: base,
        },
    ]);

    // Then there's no review or verification, and the changes show dropped
    assert_eq!(state.review, None);
    assert_eq!(state.verification, None);
    assert_eq!(state.draft_attempt, 2);
    // The pass's draft failed: its changes show as dropped.
    let reviews: Vec<bool> = state
        .timeline
        .iter()
        .filter_map(|entry| match &entry.item {
            Item::Reviewed { is_dropped, .. } => Some(*is_dropped),
            _ => None,
        })
        .collect();
    assert_eq!(reviews, [true]);
}

#[test]
fn the_recording_holds_the_marked_steps_and_checks() {
    // When the log is folded to the recording's review
    let state = through(AuthoringState::AwaitingReview, 1);

    // Then the recording and the answer show
    assert_eq!(state.question, None);
    assert_eq!(
        state.recording,
        Some(Recording {
            summary: "Home greets the user".to_owned(),
            steps: vec!["Tap Continue".to_owned()],
            assertions: vec!["The greeting shows".to_owned()],
        })
    );
    assert!(state.timeline.iter().any(|e| e.item
        == Item::Answer {
            answer: "Yes, go ahead".to_owned(),
            confirmed: vec!["Continue".to_owned()],
        }));
}

#[test]
fn the_verified_draft_waits_to_be_saved() {
    // When the log is folded to awaiting save
    let state = through(AuthoringState::AwaitingSave, 1);

    // Then the draft passed its last run and isn't saved
    let draft = state.draft.as_ref().unwrap();
    assert_eq!(draft.id, FlowId::new("authored.continue-past-the-welcome"));
    assert!(draft.text.contains("home.continue"));
    assert_eq!(state.draft_attempt, 1);
    let verification = state.verification.as_ref().unwrap();
    assert_eq!(verification.result.status, RunResultStatus::Passed);
    assert_eq!(verification.run, 3);
    assert_eq!(state.saved, None);
}

#[test]
fn the_whole_log_ends_saved() {
    // When the whole log is folded
    let state = AuthoringViewState::of(ENTRIES.iter());

    // Then it's done and saved, with its agents and cost
    assert_eq!(state.phase, Some(AuthoringState::Done));
    assert!(state.is_over());
    assert_eq!(state.reached_phase(), AuthoringState::AwaitingSave);
    assert_eq!(
        state.saved,
        Some(Saved {
            flow_id: FlowId::new("authored.continue-past-the-welcome"),
            path: "authored/continue-past-the-welcome.flow.yaml".to_owned(),
        })
    );
    let roles: Vec<&str> = state.agents.iter().map(|a| a.role.as_str()).collect();
    assert_eq!(roles, ["operator"]);
    assert_eq!(state.agents[0].turns, 4);
    assert!((state.cost_usd() - 0.02).abs() < 0.0001);
    assert_eq!(state.last_seq, 54);
    assert!(state.ended_at.is_some());
    // A state that waits shows as its card, not a line.
    assert!(
        !state
            .timeline
            .iter()
            .any(|e| e.item == Item::Phase(AuthoringState::AwaitingReview))
    );
    assert_eq!(
        state.timeline.last().map(|e| &e.item),
        Some(&Item::Phase(AuthoringState::Done))
    );
}

#[test]
fn the_recording_lists_step_checks_before_the_final_ones_once() {
    // Given steps and the walk's end sharing a check
    let events = vec![
        marked("One", &["A", "B"]),
        marked("Two", &[]),
        finished(&["B", "C"]),
    ];

    // When they're folded
    let state = state(events);

    // Then each check is listed once, the steps' first
    assert_eq!(
        state.recording.map(|recording| recording.assertions),
        Some(vec!["A".to_owned(), "B".to_owned(), "C".to_owned()])
    );
}

#[test]
fn a_rejected_recording_starts_the_steps_and_checks_over() {
    // Given a recording sent back, and the walk resuming
    let mut events = vec![
        changed(AuthoringState::Exploring),
        marked("Tap the greeting", &["A"]),
        finished(&[]),
        changed(AuthoringState::AwaitingReview),
        SessionEvent::RecordingRejected {
            feedback: "Tap Continue, not the text".to_owned(),
        },
        changed(AuthoringState::Exploring),
    ];

    // When it's folded, then finished again
    let rejected = state(events.clone());
    events.push(finished(&["B"]));
    let finished_again = state(events);

    // Then nothing of the rejected walk remains
    assert_eq!(rejected.recording, None);
    assert_eq!(rejected.marked_steps, [] as [std::string::String; 0]);
    assert_eq!(rejected.phase, Some(AuthoringState::Exploring));
    assert_eq!(
        finished_again
            .recording
            .map(|recording| recording.assertions),
        Some(vec!["B".to_owned()])
    );
}

fn marked(intent: &str, checks: &[&str]) -> SessionEvent {
    SessionEvent::TraceStepMarked {
        intent: intent.to_owned(),
        assertions: checks.iter().map(|&check| check.to_owned()).collect(),
    }
}

fn finished(checks: &[&str]) -> SessionEvent {
    SessionEvent::ExplorationFinished {
        summary: "Done".to_owned(),
        assertions: checks.iter().map(|&check| check.to_owned()).collect(),
    }
}

#[test]
fn a_failure_keeps_where_it_stopped() {
    // Given a session that fails while planning
    let error = CrampetError::new(Code::AgentOutputInvalid, "No plan");

    // When it's folded
    let state = state(vec![
        changed(AuthoringState::Planning),
        SessionEvent::AuthoringStateChanged {
            state: AuthoringState::Failed,
            error: Some(error.clone()),
        },
    ]);

    // Then it's over, showing the error and the phase it reached
    assert_eq!(state.phase, Some(AuthoringState::Failed));
    assert_eq!(state.error, Some(error));
    assert_eq!(state.reached_phase(), AuthoringState::Planning);
    assert!(state.is_over());
    assert!(!state.awaits_reply());
}

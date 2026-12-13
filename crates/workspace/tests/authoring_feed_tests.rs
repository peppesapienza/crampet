//! The feed over `authored-flow`, and the grouping rules it doesn't
//! reach.

mod support;

use std::time::Duration;

use crampet_engine::Engine;
use crampet_engine::session_event::{AuthoringState, TraceAction, TraceOutcome};
use crampet_engine::session_event::{SessionEntry, SessionEvent};

use crampet_workspace::authoring::{
    AuthoringViewState, Block, FeedItem, FeedKind, FeedStep, Note, Question, operator_turns,
};
use crampet_workspace::sessions::SessionReplay;

fn recorded() -> AuthoringViewState {
    let entries = Engine::recorded_events(&SessionReplay::fixture_folder("authored-flow"), 1)
        .expect("the fixture reads");
    AuthoringViewState::of(&entries)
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

/// A phase as Swift prints its case: `exploring`.
fn phase(phase: AuthoringState) -> String {
    let name = format!("{phase:?}");
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

/// A note as Swift prints its case.
fn note(note: &Note) -> String {
    let list = |items: &[String]| {
        let quoted: Vec<String> = items.iter().map(|i| format!("{i:?}")).collect();
        format!("[{}]", quoted.join(", "))
    };
    match note {
        Note::PlanSentBack(feedback) => format!("planSentBack({feedback:?})"),
        Note::PlanApproved { steps, answers } => {
            format!("planApproved(steps: {steps}, answers: {})", list(answers))
        }
        Note::Answered { answer, confirmed } => {
            format!("answered({answer:?}, confirmed: {})", list(confirmed))
        }
        Note::RecordingApproved => "recordingApproved".to_owned(),
        Note::RecordingRejected(feedback) => format!("recordingRejected({feedback:?})"),
        Note::Saved => "saved".to_owned(),
    }
}

fn agent(role: &str) -> SessionEvent {
    SessionEvent::AgentStarted {
        role: role.to_owned(),
        model: "m".to_owned(),
    }
}

fn said(role: &str, text: &str) -> SessionEvent {
    SessionEvent::AgentSaid {
        role: role.to_owned(),
        text: text.to_owned(),
    }
}

fn tap() -> SessionEvent {
    SessionEvent::TraceAction {
        action: TraceAction {
            tool: "tap".to_owned(),
            target: Some("#a".to_owned()),
            detail: None,
            outcome: TraceOutcome::Changed,
            message: None,
        },
    }
}

fn turn(item: &FeedItem) -> Option<&crampet_workspace::authoring::Turn> {
    match &item.kind {
        FeedKind::Turn(turn) => Some(turn),
        _ => None,
    }
}

#[test]
fn the_recorded_session_reads_as_turns_notes_and_markers() {
    let shape: Vec<String> = recorded()
        .feed()
        .iter()
        .map(|item| match &item.kind {
            FeedKind::Marker(p, _) => format!("marker {}", phase(*p)),
            FeedKind::Turn(turn) => format!("turn {} {}", turn.role, turn.blocks.len()),
            FeedKind::Note(n) => format!("note {}", note(n)),
            FeedKind::Work(steps) => format!("work {}", steps.len()),
        })
        .collect();
    assert_eq!(
        shape,
        [
            "turn planner 1",
            "note planSentBack(\"Say what the step taps\")",
            "turn planner 1",
            "note planApproved(steps: 1, answers: [\"The default one\"])",
            "marker exploring",
            "turn operator 3",
            "note answered(\"Yes, go ahead\", confirmed: [\"Continue\"])",
            "turn operator 3",
            "note recordingApproved",
            "marker synthesizing",
            "turn synthesizer 1",
            "work 1",
            "marker verifying",
            "work 3",
            "note saved",
        ]
    );
}

#[test]
fn the_synthesiser_reviews_the_draft_before_crampet_writes_it() {
    let feed = recorded().feed();
    let index = feed
        .iter()
        .position(|item| turn(item).is_some_and(|t| t.role == "synthesizer"))
        .unwrap();
    let Some(Block::Review {
        review,
        is_dropped: false,
    }) = turn(&feed[index]).and_then(|t| t.blocks.first())
    else {
        panic!("No review: {:?}", feed[index]);
    };
    let FeedKind::Work(steps) = &feed[index + 1].kind else {
        panic!("No draft after the review: {:?}", feed[index + 1]);
    };
    assert_eq!(review.changes.len(), 3);
    assert_eq!(steps, &[FeedStep::Draft { attempt: 1 }]);
    assert!(feed[index].id < feed[index + 1].id);
}

#[test]
fn the_second_plan_is_a_revision() {
    let revisions: Vec<bool> = recorded()
        .feed()
        .iter()
        .filter_map(|item| match turn(item)?.blocks.first()? {
            Block::Plan { is_revision, .. } => Some(*is_revision),
            _ => None,
        })
        .collect();
    assert_eq!(revisions, [false, true]);
}

#[test]
fn a_turn_holds_what_the_agent_said_its_steps_and_its_question() {
    let feed = recorded().feed();
    let turn = feed
        .iter()
        .find(|item| item.id == 14)
        .and_then(turn)
        .expect("Entry 14 starts a turn");
    assert_eq!(turn.model.as_deref(), Some("claude-sonnet-5-5"));
    assert_eq!(
        turn.blocks.first(),
        Some(&Block::Text("Looking at the screen.".to_owned()))
    );
    let Block::Steps { steps, .. } = &turn.blocks[1] else {
        panic!("The turn's second block isn't its steps");
    };
    assert_eq!(steps.len(), 1);
    assert_eq!(
        turn.blocks.last(),
        Some(&Block::Question(Question {
            text: "May I tap Continue?".to_owned(),
            confirms: vec!["Continue".to_owned()],
        }))
    );
}

#[test]
fn a_single_call_role_s_start_opens_no_turn_of_its_own() {
    let state = state(vec![agent("planner"), agent("synthesizer")]);

    assert_eq!(state.feed(), []);
    assert_eq!(state.agents.len(), 2);
}

#[test]
fn any_other_role_s_start_opens_its_turn() {
    let feed = state(vec![agent("healer")]).feed();

    assert_eq!(
        turn(&feed[0]).map(|turn| turn.role.as_str()),
        Some("healer")
    );
}

#[test]
fn steps_in_a_row_share_a_block_until_the_agent_speaks() {
    let state = state(vec![
        agent("operator"),
        tap(),
        tap(),
        said("operator", "Now the next screen."),
        tap(),
    ]);
    let feed = state.feed();
    let turn = turn(&feed[0]).expect("a turn");
    assert_eq!(turn.blocks.len(), 3);
    let Block::Steps { steps, from, to } = &turn.blocks[0] else {
        panic!("The first block isn't steps");
    };
    assert_eq!(steps.len(), 2);
    assert_eq!(to.duration_since(*from).unwrap(), Duration::from_secs(1));
}

#[test]
fn another_agent_ends_the_turn_and_a_restart_does_not() {
    let state = state(vec![
        agent("operator"),
        said("operator", "One"),
        agent("operator"),
        said("operator", "Two"),
        agent("synthesiser"),
        said("synthesiser", "Three"),
    ]);
    let roles: Vec<String> = state
        .feed()
        .iter()
        .filter_map(|item| turn(item).map(|t| t.role.clone()))
        .collect();
    assert_eq!(roles, ["operator", "synthesiser"]);
}

#[test]
fn only_the_operators_turns_are_numbered() {
    let feed = state(vec![
        agent("operator"),
        said("operator", "One"),
        agent("synthesiser"),
        said("synthesiser", "Two"),
        agent("operator"),
        said("operator", "Three"),
    ])
    .feed();
    let turns = operator_turns(&feed);
    let numbers: Vec<usize> = feed
        .iter()
        .filter_map(|i| turns.get(&i.id).copied())
        .collect();
    assert_eq!(numbers, [1, 2]);
}

#[test]
fn a_divider_with_nothing_under_it_gives_way_and_an_end_shows_none() {
    let changed = |state| SessionEvent::AuthoringStateChanged { state, error: None };
    let state = state(vec![
        changed(AuthoringState::Preparing),
        changed(AuthoringState::Exploring),
        changed(AuthoringState::Cancelled),
    ]);
    let kinds: Vec<FeedKind> = state.feed().into_iter().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        [FeedKind::Marker(
            AuthoringState::Exploring,
            support::date(101.0)
        )]
    );
}

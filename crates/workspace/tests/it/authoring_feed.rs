//! The feed over `authored-flow`, and the grouping rules it doesn't
//! reach.

use crate::support;

use std::time::Duration;

use crampet_engine::Engine;
use crampet_engine::session_event::{AuthoringState, TraceAction, TraceOutcome};
use crampet_engine::session_event::{SessionEntry, SessionEvent};

use crampet_workspace::authoring::{
    AuthoringViewState, Block, FeedItem, FeedKind, Note, Question, operator_turns,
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

/// A phase in lower camel case: `exploring`.
fn phase(phase: AuthoringState) -> String {
    let name = format!("{phase:?}");
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

/// A note as one short line.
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
    // Given the recorded authoring session
    let state = recorded();

    // When its feed is built
    let feed = state.feed();

    // Then it reads in order, the second plan a revision, the review before the draft it made
    let shape: Vec<String> = feed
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
    let blocks: Vec<&Block> = feed
        .iter()
        .filter_map(|item| turn(item)?.blocks.first())
        .collect();
    let revisions: Vec<bool> = blocks
        .iter()
        .filter_map(|block| match block {
            Block::Plan { is_revision, .. } => Some(*is_revision),
            _ => None,
        })
        .collect();
    assert_eq!(revisions, [false, true]);
    assert!(blocks.iter().any(|block| matches!(
        block,
        Block::Review {
            is_dropped: false,
            ..
        }
    )));
}

#[test]
fn a_turn_holds_what_the_agent_said_its_steps_and_its_question() {
    // Given the recorded session's feed
    let feed = recorded().feed();

    // When the turn that starts at entry 14
    let turn = feed
        .iter()
        .find(|item| item.id == 14)
        .and_then(turn)
        .expect("Entry 14 starts a turn");

    // Then it holds the words, the steps and the question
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
fn only_a_multi_call_role_s_start_opens_a_turn() {
    // Given agents starting, with how many turns that opens
    for (roles, expected) in [
        (&["planner", "synthesizer"][..], &[][..]),
        (&["healer"], &["healer"]),
    ] {
        // When the feed is built
        let state = state(roles.iter().copied().map(agent).collect());
        let feed = state.feed();

        // Then single-call roles wait for their output, others open at once
        let opened: Vec<&str> = feed
            .iter()
            .filter_map(|item| turn(item).map(|turn| turn.role.as_str()))
            .collect();
        assert_eq!(opened, expected, "{roles:?}");
        assert_eq!(state.agents.len(), roles.len(), "{roles:?}");
    }
}

#[test]
fn steps_in_a_row_share_a_block_until_the_agent_speaks() {
    // Given two taps, words, then a tap
    let state = state(vec![
        agent("operator"),
        tap(),
        tap(),
        said("operator", "Now the next screen."),
        tap(),
    ]);

    // When the feed is built
    let feed = state.feed();
    let turn = turn(&feed[0]).expect("a turn");

    // Then the first two taps share a block that spans them
    assert_eq!(turn.blocks.len(), 3);
    let Block::Steps { steps, from, to } = &turn.blocks[0] else {
        panic!("The first block isn't steps");
    };
    assert_eq!(steps.len(), 2);
    assert_eq!(to.duration_since(*from).unwrap(), Duration::from_secs(1));
}

#[test]
fn another_agent_ends_the_turn_and_a_restart_does_not() {
    // Given one agent restarting, then another
    let state = state(vec![
        agent("operator"),
        said("operator", "One"),
        agent("operator"),
        said("operator", "Two"),
        agent("synthesiser"),
        said("synthesiser", "Three"),
    ]);

    // When the feed is built
    let roles: Vec<String> = state
        .feed()
        .iter()
        .filter_map(|item| turn(item).map(|t| t.role.clone()))
        .collect();

    // Then only the other agent starts a new turn
    assert_eq!(roles, ["operator", "synthesiser"]);
}

#[test]
fn only_the_operators_turns_are_numbered() {
    // Given operator turns either side of another agent's
    let feed = state(vec![
        agent("operator"),
        said("operator", "One"),
        agent("synthesiser"),
        said("synthesiser", "Two"),
        agent("operator"),
        said("operator", "Three"),
    ])
    .feed();

    // When they're numbered
    let turns = operator_turns(&feed);

    // Then only the operator's count
    let numbers: Vec<usize> = feed
        .iter()
        .filter_map(|i| turns.get(&i.id).copied())
        .collect();
    assert_eq!(numbers, [1, 2]);
}

#[test]
fn a_divider_with_nothing_under_it_gives_way_and_an_end_shows_none() {
    // Given two phases with nothing under them, then the end
    let changed = |state| SessionEvent::AuthoringStateChanged { state, error: None };
    let state = state(vec![
        changed(AuthoringState::Preparing),
        changed(AuthoringState::Exploring),
        changed(AuthoringState::Cancelled),
    ]);

    // When the feed is built
    let kinds: Vec<FeedKind> = state.feed().into_iter().map(|i| i.kind).collect();

    // Then only the later divider remains
    assert_eq!(
        kinds,
        [FeedKind::Marker(
            AuthoringState::Exploring,
            support::date(101.0)
        )]
    );
}

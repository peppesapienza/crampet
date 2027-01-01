//! The replay's timeline and model over sessions Engine recorded (D61, D62), read in place from
//! `fixtures/recordings/sessions/`: `frame-track` is all green with a track; `failed-step` stops
//! at edit-profile's last step, with every snapshot; `fixture-flows` predates frame tracks.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crampet_engine::session_event::{SessionEntry, SessionState};
use crampet_engine::{Engine, SessionFrame};

use crampet_execution::{RunResultStatus, StepPath, StepStatus};
use crampet_primitives::{FlowId, SessionId};
use crampet_workspace::evidence::{Mark, RecordedEvidence};
use crampet_workspace::replay::{
    Marker, RecordedFrameTracks, ReplayEvent, ReplayEventKind, ReplayModel, ReplayPhase,
    ReplayTimeline,
};
use crampet_workspace::sessions::{Pacing, SessionReplay};

fn folder(name: &str) -> std::path::PathBuf {
    SessionReplay::fixture_folder(name)
}

fn entries(name: &str) -> Vec<SessionEntry> {
    Engine::recorded_events(&folder(name), 1).unwrap()
}

fn timeline(name: &str) -> ReplayTimeline {
    ReplayTimeline::new(
        &entries(name),
        Engine::recorded_frame_track(&folder(name)).unwrap(),
    )
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn step<'a>(timeline: &'a ReplayTimeline, flow: &str, path: &str) -> &'a ReplayEvent {
    timeline
        .events()
        .iter()
        .find(|event| {
            event
                .step()
                .is_some_and(|s| s.flow_id.as_str() == flow && s.path.raw_value() == path)
        })
        .unwrap()
}

fn picture(frame: Option<&crampet_engine::SessionFrame>) -> String {
    frame
        .unwrap()
        .file
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

const SETTINGS: &str = "auth.sign-in-open-settings";
const PROFILE: &str = "auth.sign-in-edit-profile";

#[test]
fn a_green_run_marks_its_flow_and_each_step() {
    // When a green run's timeline is built
    let timeline = timeline("frame-track");

    // Then it marks the flow, its steps and the end
    let markers: Vec<Marker> = timeline.events().iter().map(ReplayEvent::marker).collect();
    let mut expected = vec![Marker::Flow];
    expected.extend([Marker::Step; 6]);
    expected.extend([Marker::Flow, Marker::Flow]);
    assert_eq!(markers, expected);
    assert!(matches!(
        timeline.events().last().unwrap().kind,
        ReplayEventKind::Ended {
            state: SessionState::Completed,
            ..
        }
    ));
}

#[test]
fn steps_are_timed_by_their_result_pictures_and_durations() {
    // When a run with a frame track is laid out
    let timeline = timeline("frame-track");

    // Then steps don't overlap and events never go back
    // The run started at 03:27:54 (to the second); s1's result picture is 03:28:03.371 and it
    // took 4725 ms.
    let s1 = step(&timeline, SETTINGS, "s1");
    assert_eq!((s1.at, s1.step().unwrap().until), (ms(4646), ms(9371)));
    // s2 took longer than the gap the log's seconds leave it, so it starts where s1 ended.
    let s2 = step(&timeline, SETTINGS, "s2");
    assert_eq!((s2.at, s2.step().unwrap().until), (ms(9371), ms(12_100)));
    // The session's end is logged at 03:28:15, after the last picture.
    assert_eq!(timeline.duration(), ms(21_000));
    // Events never go back in time, so the list and the scrubber agree.
    let times: Vec<Duration> = timeline.events().iter().map(|e| e.at).collect();
    assert!(times.is_sorted());
}

#[test]
fn seeking_to_a_step_shows_the_screen_at_its_time_not_its_stale_start_picture() {
    // Given a step whose start line names an older picture
    let timeline = timeline("frame-track");

    // When the step's time is looked up
    // s5's start line names 18.jpg (the filled form, captured before s4 ended); s4's result is
    // 20.jpg (the spinner). By time, s5 starts on the spinner.
    let s5 = step(&timeline, SETTINGS, "s5");

    // Then it shows where the step before left the screen
    assert_eq!(s5.at, step(&timeline, SETTINGS, "s4").step().unwrap().until);
    assert_eq!(picture(timeline.frame_at(s5.at)), "20.jpg");
}

#[test]
fn a_steps_thumbnail_is_the_picture_of_its_end() {
    // Given a run with a frame track
    let timeline = timeline("frame-track");

    // When / Then each step shows how it ended
    assert_eq!(
        picture(timeline.thumbnail(step(&timeline, SETTINGS, "s4"))),
        "20.jpg"
    );
    assert_eq!(
        picture(timeline.thumbnail(step(&timeline, SETTINGS, "s6"))),
        "25.jpg"
    );
}

#[test]
fn the_picture_at_any_time_is_the_latest_captured_by_then() {
    // Given a run with a frame track
    let timeline = timeline("frame-track");

    // When / Then a time shows the latest picture, or the first before any
    // Before the track's first picture (03:27:54.626), the first one stands in.
    assert_eq!(picture(timeline.frame_at(Duration::ZERO)), "1.jpg");
    assert_eq!(picture(timeline.frame_at(ms(626))), "1.jpg");
    assert_eq!(picture(timeline.frame_at(ms(2685))), "2.jpg");
    assert_eq!(picture(timeline.frame_at(timeline.duration())), "25.jpg");
}

#[test]
fn the_step_at_the_playhead_is_the_one_it_is_in_or_the_last_before_it() {
    // Given a run's timeline
    let timeline = timeline("frame-track");
    let events = timeline.events();
    let path = |index: Option<usize>| {
        index
            .and_then(|i| events[i].step())
            .map(|s| s.path.raw_value())
    };

    // When / Then each time names its step
    assert_eq!(timeline.step_at(ms(1000)), None, "before the first step");
    assert_eq!(path(timeline.step_at(ms(10_000))), Some("s2".into()));
    assert_eq!(
        path(timeline.step_at(timeline.duration())),
        Some("s6".into())
    );
}

#[test]
fn a_failed_step_and_its_flow_are_failures_and_the_runs_warnings_show_at_its_start() {
    // Given a run with a failed flow and lint warnings
    let timeline = timeline("failed-step");

    // When its markers are read
    let failures: Vec<&ReplayEvent> = timeline
        .events()
        .iter()
        .filter(|e| e.marker() == Marker::Failure)
        .collect();

    // Then the step and flow fail, warnings sit at the start, the next flow passes
    assert_eq!(failures.len(), 2);
    let s6 = failures[0].step().unwrap();
    assert_eq!(
        (s6.flow_id.as_str(), s6.path.raw_value()),
        (PROFILE, "s6".into())
    );
    assert_eq!(s6.result.as_ref().unwrap().status, StepStatus::Failed);
    assert!(matches!(
        &failures[1].kind,
        ReplayEventKind::FlowFinished { result } if result.status == RunResultStatus::Failed
    ));
    // The flow's lint, logged before the build, at the run's start.
    let warnings: Vec<&ReplayEvent> = timeline
        .events()
        .iter()
        .filter(|e| e.marker() == Marker::Warning)
        .collect();
    assert_eq!(warnings.len(), 2);
    assert!(warnings.iter().all(|w| w.at == Duration::ZERO));
    // The second flow goes on after the first failed.
    assert_eq!(
        step(&timeline, SETTINGS, "s6")
            .step()
            .unwrap()
            .result
            .as_ref()
            .unwrap()
            .status,
        StepStatus::Passed
    );
}

#[test]
fn a_session_without_a_track_still_has_its_steps() {
    // When a session with no frames is laid out
    let timeline = timeline("fixture-flows");

    // Then its steps are there without pictures
    assert!(!timeline.has_frames());
    assert_eq!(timeline.frame_at(Duration::ZERO), None);
    assert_eq!(timeline.thumbnail(&timeline.events()[1]), None);
    let steps = timeline
        .events()
        .iter()
        .filter(|e| e.step().is_some())
        .count();
    assert!(steps > 6, "every flow's steps, not just the first's");
}

#[test]
fn a_session_that_ended_before_its_run_started_has_nothing_to_replay() {
    // When a run that never booted is laid out
    let timeline = timeline("boot-timeout");

    // Then it's empty
    assert!(timeline.is_empty());
    assert_eq!(timeline.duration(), Duration::ZERO);
}

#[test]
fn a_step_the_run_stopped_in_has_no_result_and_is_a_failure() {
    // Given a log that ends inside a step
    let mut entries = entries("orphaned-run");
    // The replay of a log no process writes ends `abandoned` (ADR-0016); the timeline only needs
    // the step left open.
    entries.retain(|e| !e.event.is_end());

    // When it's laid out
    let timeline = ReplayTimeline::new(&entries, Vec::new());

    // Then that step has no result and marks a failure
    let open = timeline
        .events()
        .iter()
        .rev()
        .find_map(ReplayEvent::step)
        .unwrap();
    assert_eq!(open.result, None);
    let last = timeline
        .events()
        .iter()
        .rev()
        .find(|e| e.step().is_some())
        .unwrap();
    assert_eq!(last.marker(), Marker::Failure);
}

fn model(name: &str) -> ReplayModel {
    let session = SessionId::new();
    let folders = HashMap::from([(session, folder(name))]);
    ReplayModel::new(
        session,
        Arc::new(SessionReplay::new(folders.clone(), Pacing::Immediate)),
        Arc::new(RecordedFrameTracks::new(folders.clone())),
        Arc::new(RecordedEvidence::new(folders)),
    )
}

#[tokio::test]
async fn loading_reads_the_pictures_and_each_steps_snapshot() {
    // Given a failed run's replay
    let mut replay = model("failed-step");
    assert_eq!(replay.phase(), &ReplayPhase::Idle);

    // When it loads
    replay.load().await;

    // Then the picture and each step's snapshot are there
    assert_eq!(replay.phase(), &ReplayPhase::Loaded);
    assert_eq!(replay.frames_failure, None);
    let (_, jpeg) = replay.frame().unwrap();
    assert!(jpeg.is_some_and(|jpeg| jpeg.starts_with(&[0xFF, 0xD8])));
    let flow = FlowId::new(SETTINGS);
    // A step's snapshot is the screen it left: s2 typed into the field it found.
    let passed = replay.snapshot(&flow, &StepPath::from_raw("s2")).unwrap();
    assert!(
        passed
            .elements
            .iter()
            .any(|e| e.mark == Some(Mark::Matched))
    );
    // Where the flow stopped, the divergence's snapshot: Settings, with nothing that matched
    // (nor anything near enough to "Edit profile" to mark, as the Evidence tab finds too).
    let failed = replay
        .snapshot(&FlowId::new(PROFILE), &StepPath::from_raw("s6"))
        .unwrap();
    assert!(
        failed
            .elements
            .iter()
            .any(|e| e.title == "button \"Sign out\"")
    );
    assert!(failed.elements.iter().all(|e| e.mark.is_none()));
}

#[tokio::test]
async fn choosing_events_seeks_and_the_arrows_step_through_them() {
    // Given a loaded replay
    let mut replay = model("frame-track");
    replay.load().await;
    let events = replay.timeline().events().to_vec();

    // When an event is chosen
    replay.select(3);

    // Then the playhead is on it
    assert_eq!(
        (replay.position(), replay.cursor()),
        (events[3].at, Some(3))
    );
    assert_eq!(
        replay
            .current_step()
            .unwrap()
            .step()
            .unwrap()
            .path
            .raw_value(),
        "s3"
    );

    // When the arrows are pressed
    replay.next_event();

    // Then they step by event
    assert_eq!(replay.cursor(), Some(4));
    replay.previous_event();
    replay.previous_event();
    assert_eq!(replay.cursor(), Some(2));

    // When previous is pressed past an event
    // Past an event, ← goes back to it first, as a player's previous does.
    replay.seek(events[2].at + ms(100));
    replay.previous_event();

    // Then it returns to that event first
    assert_eq!(
        (replay.position(), replay.cursor()),
        (events[2].at, Some(2))
    );
}

#[tokio::test]
async fn playback_advances_at_its_speed_and_stops_at_the_end() {
    // Given a loaded, paused replay
    let mut replay = model("frame-track");
    replay.load().await;

    replay.advance(ms(500));

    // Then time passing doesn't move it
    assert_eq!(replay.position(), Duration::ZERO, "paused");

    // When it plays, then faster and slower
    replay.toggle_playing();
    replay.advance(ms(500));

    // Then it moves at its speed
    assert_eq!(replay.position(), ms(500));

    replay.faster();
    assert_eq!(replay.speed(), 2.);
    replay.advance(ms(500));
    assert_eq!(replay.position(), ms(1500));
    replay.slower();
    replay.slower();
    assert_eq!(replay.speed(), 0.5);

    // When the playhead passes a step
    replay.seek(ms(4600));
    replay.advance(ms(100));

    // Then the cursor follows
    let s1 = replay
        .timeline()
        .events()
        .iter()
        .position(|e| e.step().is_some());
    assert_eq!(replay.cursor(), s1);

    // When it runs past the end
    replay.advance(Duration::from_mins(1));

    // Then it stops there
    assert_eq!(replay.position(), replay.timeline().duration());
    assert!(!replay.is_playing());

    // When play is pressed again at the end
    replay.toggle_playing();

    // Then it starts over, and pauses
    assert!(replay.is_playing());
    assert_eq!(replay.position(), Duration::ZERO);
    replay.pause();
    assert!(!replay.is_playing());
}

#[tokio::test]
async fn a_session_without_a_track_replays_its_snapshots() {
    // Given a run whose frames are off by policy, or from before #135
    let session = SessionId::new();
    let folders = HashMap::from([(session, folder("failed-step"))]);
    let no_track = HashMap::from([(session, folder("fixture-flows"))]);
    let mut replay = ReplayModel::new(
        session,
        Arc::new(SessionReplay::new(folders.clone(), Pacing::Immediate)),
        Arc::new(RecordedFrameTracks::new(no_track)),
        Arc::new(RecordedEvidence::new(folders)),
    );

    // When it loads and steps to a step
    replay.load().await;
    assert!(replay.current_step().is_none(), "starts before any step");
    replay.next_event();
    replay.next_event();
    replay.next_event();

    // Then there's no picture, but the step's snapshot
    assert!(!replay.timeline().has_frames());
    assert!(replay.frame().is_none());
    let current = replay.current_step().unwrap().step().unwrap();
    assert!(replay.snapshot(&current.flow_id, &current.path).is_some());
}

#[tokio::test]
async fn a_read_another_sessions_replay_receives_is_dropped() {
    // Given a load begun, then the window moved to another session
    let mut first = model("failed-step");
    let step = first.begin_load();
    // The window moved on to another session while the first one's replay was reading.
    let mut second = model("frame-track");

    // When the first read answers
    step.run(&mut second).await;

    // Then the second replay ignores it
    assert_eq!(second.phase(), &ReplayPhase::Idle);
    assert!(second.timeline().is_empty());
    assert!(second.frame().is_none());
}

#[tokio::test]
async fn pictures_are_read_around_the_playhead_and_dropped_far_from_it() {
    // Given a loaded replay, with an early and a late picture
    let mut replay = model("failed-step");
    replay.load().await;
    let timeline = replay.timeline().clone();
    let thumbnails: Vec<_> = timeline
        .events()
        .iter()
        .filter_map(|event| timeline.thumbnail(event))
        .map(|frame| frame.file.clone())
        .collect();
    let start = timeline.start().unwrap();
    let at = |frame: &SessionFrame| frame.at.duration_since(start).unwrap();
    let unmarked: Vec<SessionFrame> = timeline
        .frames()
        .iter()
        .filter(|frame| !thumbnails.contains(&frame.file))
        .cloned()
        .collect();
    // Read 8 s ahead of the playhead, kept 30 s either side of it.
    let early = unmarked
        .iter()
        .find(|frame| at(frame) <= Duration::from_secs(8))
        .unwrap();
    let late = unmarked.last().unwrap();
    assert!(at(late) > at(early) + Duration::from_secs(30));

    // Then only the near one and the thumbnails are read
    assert!(replay.picture(early).is_some());
    assert!(replay.picture(late).is_none(), "far ahead isn't read yet");
    assert!(thumbnails.iter().all(|file| replay.jpeg(file).is_some()));

    // When the playhead moves to the late one
    replay.seek(at(late));
    replay.load_pictures().await;

    // Then the late one is read and the early one dropped
    assert!(replay.picture(late).is_some());
    assert!(replay.picture(early).is_none(), "far behind is dropped");
    assert!(thumbnails.iter().all(|file| replay.jpeg(file).is_some()));
}

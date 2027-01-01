//! Past sessions, the project's list from the index, and following one by id from its folder,
//! as an engine that didn't run it (a relaunched app) does.

use crate::support;

use std::fs::{self, File};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crampet_device::{DeviceLocale, OsVersion};
use crampet_device_test_support::ui_driver;
use crampet_engine::progress::RunProgress;
use crampet_engine::session_event::{SessionEvent, SessionState};
use crampet_engine::{Engine, RunOutcome, RunRequest, SessionKind, SessionSummary, SummaryFlow};

use crampet_execution::{
    HealMode, Run, RunRepository, RunResultStatus, RunSetup, RunStatus, StepPath, Trigger,
};
use crampet_persistence::lock::State;
use crampet_persistence::{
    EventLog, SessionFolder, SessionLock, SessionStore, SqliteRunRepository,
};
use crampet_primitives::error::Code;
use crampet_primitives::{FlowId, Platform, RunId, SecretRedaction, SessionId};
use crampet_projects::Project;
use support::collect;
use support::runs::{HangingDriver, Setup, only, run_to_end, set_up};

/// An engine on the same store and fakes, as a relaunched app's.
fn relaunched(engine: &Engine, platform: &support::FakePlatform) -> Engine {
    Engine::with_adapters(engine.configuration().clone(), platform.adapters())
}

/// The lock's state once a release has had time to land.
async fn settled_probe(lock: &std::path::Path) -> State {
    for _ in 0..50 {
        let state = SessionLock::probe(lock);
        if state != State::Held {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    SessionLock::probe(lock)
}

async fn states(engine: &Engine, project: &Project) -> Vec<SessionState> {
    let sessions = engine.sessions(project, 20).await.unwrap();
    sessions.iter().map(|s| s.state).collect()
}

async fn listed(engine: &Engine, project: &Project, limit: usize) -> Vec<SessionId> {
    let sessions = engine.sessions(project, limit).await.unwrap();
    sessions.iter().map(|s| s.id).collect()
}

#[tokio::test]
async fn the_projects_sessions_are_listed_newest_first_up_to_the_limit() {
    // Given a project with no sessions, then a passing run and a failing one
    let (engine, _, project) = set_up(Setup::default()).await;
    assert_eq!(engine.sessions(&project, 20).await.unwrap(), Vec::new());
    let (first, _) = run_to_end(&engine, &project, only("a.home")).await;
    let (second, logged) = run_to_end(&engine, &project, only("c.missing")).await;

    // When they're listed
    let sessions = engine.sessions(&project, 20).await.unwrap();
    let limited = listed(&engine, &project, 1).await;

    // Then each has its run, state and flows, the newest first
    let ids: Vec<SessionId> = sessions.iter().map(|s| s.id).collect();
    assert_eq!(ids, [second.session, first.session]);
    let runs: Vec<Option<RunId>> = sessions.iter().map(|s| s.run).collect();
    assert_eq!(runs, [Some(second.run), Some(first.run)]);
    let completed =
        |s: &SessionSummary| s.kind == SessionKind::Run && s.state == SessionState::Completed;
    assert!(sessions.iter().all(completed));
    let flow = |id: &str, status| SummaryFlow {
        id: FlowId::new(id),
        status,
    };
    assert_eq!(
        sessions[0].flows,
        [flow("c.missing", RunResultStatus::Failed)]
    );
    assert_eq!(sessions[1].flows, [flow("a.home", RunResultStatus::Passed)]);

    // Then its times are the log's
    let started = logged
        .iter()
        .find(|entry| matches!(entry.event, SessionEvent::RunStarted { .. }));
    assert_eq!(Some(sessions[0].started_at), started.map(|entry| entry.at));
    assert_eq!(sessions[0].ended_at, logged.last().map(|entry| entry.at));
    assert_eq!(limited, [second.session]);
}

#[tokio::test]
async fn a_run_kept_in_another_directory_is_not_listed() {
    // Given a directory outside the store
    let (engine, _, project) = set_up(Setup::default()).await;
    let directory = support::folder();

    // When a run keeps its session there
    let request = RunRequest {
        artifacts_directory: Some(directory.clone()),
        ..only("b.next")
    };
    let (handle, _) = run_to_end(&engine, &project, request).await;

    // Then its log is there and the project doesn't list it
    assert_eq!(handle.folder.path.parent(), Some(directory.as_path()));
    assert!(handle.folder.events().exists());
    assert_eq!(engine.sessions(&project, 20).await.unwrap(), Vec::new());
}

#[tokio::test]
async fn an_ended_session_is_followed_from_its_folder_by_another_engine() {
    // Given an ended run, and a relaunched app
    let (engine, platform, project) = set_up(Setup::default()).await;
    let (handle, all) = run_to_end(&engine, &project, only("b.next")).await;
    let lock = SessionFolder::new(&handle.folder.path).lock();
    assert_eq!(settled_probe(&lock).await, State::Free);
    let relaunched = relaunched(&engine, &platform);

    // When it follows the session
    let replayed = collect(relaunched.events(&handle.session, 1).await).await;
    let rest = collect(relaunched.events(&handle.session, 4).await).await;

    // Then it gets the log, and the session isn't taken for abandoned
    assert_eq!(replayed, all);
    assert_eq!(rest, all[3..]);
    assert_eq!(listed(&relaunched, &project, 20).await, [handle.session]);
    assert_eq!(
        states(&relaunched, &project).await,
        [SessionState::Completed]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_still_running_elsewhere_is_followed_to_its_end() {
    // Given a log that lacks its terminal entry, its writer holding the lock
    let (engine, platform, project) = set_up(Setup::default()).await;
    let (handle, all) = run_to_end(&engine, &project, only("b.next")).await;
    let relaunched = relaunched(&engine, &platform);
    let folder = SessionFolder::new(&handle.folder.path);
    let log = fs::read_to_string(folder.events()).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    fs::write(folder.events(), lines[..lines.len() - 1].join("\n") + "\n").unwrap();
    let mut writer = SessionLock::take(&folder.lock()).unwrap();

    // When it's followed, and the writer ends it later
    let session = handle.session;
    let following =
        tokio::spawn(async move { collect(relaunched.events(&session, 1).await).await });
    // Longer than the follower's poll, so it has read the short log.
    tokio::time::sleep(Duration::from_millis(600)).await;
    fs::write(folder.events(), &log).unwrap();
    writer.release();

    // Then the follower gets the end too
    let followed = tokio::time::timeout(Duration::from_mins(1), following)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(followed, all);
}

#[tokio::test]
async fn an_unknown_session_is_refused() {
    // Given an engine with no sessions
    let engine = support::engine(&[]);
    let session = SessionId::new();

    // When its events, evidence and frames are asked for
    let events = engine.events(&session, 1).await.collect().await;
    let evidence = engine.evidence(&session).await;
    let frames = engine.frame_track(&session).await;

    // Then each is an argument error
    assert_eq!(events.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(evidence.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(frames.unwrap_err().code, Code::InvalidArguments);
}

#[tokio::test]
async fn a_session_whose_folder_is_gone_fails_to_be_read() {
    // Given an indexed session whose folder was deleted
    let (engine, platform, project) = set_up(Setup::default()).await;
    let (handle, _) = run_to_end(&engine, &project, only("b.next")).await;
    let relaunched = relaunched(&engine, &platform);
    fs::remove_dir_all(&handle.folder.path).unwrap();

    // When it's followed
    let events = relaunched.events(&handle.session, 1).await.collect().await;

    // Then it's a storage error
    assert_eq!(events.unwrap_err().code, Code::StorageFailed);
}

// Evidence (D26, D30)

#[tokio::test]
async fn a_sessions_evidence_is_listed_live_and_from_its_folder() {
    // Given an ended run
    let (engine, platform, project) = set_up(Setup::default()).await;
    let (handle, _) = run_to_end(&engine, &project, only("a.home")).await;
    let relaunched = relaunched(&engine, &platform);

    // When its evidence is asked for
    let evidence = engine.evidence(&handle.session).await.unwrap();

    // Then both engines list the same files (the fake driver writes no `driver.log`)
    let paths: Vec<&str> = evidence.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        ["a.home/001-s1.snapshot.json", "a.home/002-s2.snapshot.json"]
    );
    assert!(evidence.files.iter().all(|file| file.bytes > 0));
    assert_eq!(
        relaunched.evidence(&handle.session).await.unwrap(),
        evidence
    );
    let snapshot = Engine::snapshot(&evidence.files[0].file).unwrap();
    assert_ne!(snapshot.app_id, "");
}

#[tokio::test]
async fn a_steps_last_green_evidence_is_from_an_earlier_passing_run() {
    // Given two passing runs of a flow
    let (engine, _, project) = set_up(Setup::default()).await;
    let (first, _) = run_to_end(&engine, &project, only("a.home")).await;
    let (second, _) = run_to_end(&engine, &project, only("a.home")).await;
    let flow = FlowId::new("a.home");
    let s2 = StepPath::new(vec!["s2".into()]);
    let s9 = StepPath::new(vec!["s9".into()]);

    // When a step's last green is asked for
    let green = engine
        .last_green_evidence(&flow, &s2, &second.session)
        .await
        .unwrap()
        .unwrap();
    let before_any = engine
        .last_green_evidence(&flow, &s2, &first.session)
        .await
        .unwrap();
    let unknown_step = engine
        .last_green_evidence(&flow, &s9, &second.session)
        .await
        .unwrap();

    // Then it's the earlier run's, if there's one with that step
    assert_eq!(green.session, first.session);
    assert_eq!(green.run, first.run);
    assert_eq!(green.snapshot.path, "a.home/002-s2.snapshot.json");
    assert_eq!(before_any, None);
    assert_eq!(unknown_step, None);
}

// A session whose process died (ADR-0016)

#[tokio::test]
async fn a_running_session_holds_its_lock_until_it_ends() {
    // Given a run stuck in its step
    let (engine, _, project) = set_up(Setup {
        ui: Some(ui_driver(&Arc::new(HangingDriver))),
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, only("b.next")).await.unwrap();

    // When it's listed mid-run, then cancelled
    let mut mid_run = Vec::new();
    let mut events = engine.events(&handle.session, 1).await;
    while let Some(entry) = events.next().await {
        if let SessionEvent::RunStepStarted { .. } = entry.unwrap().event {
            mid_run = states(&engine, &project).await;
            engine.cancel(&handle.session).await;
        }
    }

    // Then it was executing, and its lock is free once ended
    assert_eq!(mid_run, [SessionState::Executing]);
    assert_eq!(states(&engine, &project).await, [SessionState::Cancelled]);
    let lock = SessionFolder::new(&handle.folder.path).lock();
    assert_eq!(settled_probe(&lock).await, State::Free);
}

#[tokio::test]
async fn a_session_whose_writer_is_gone_is_listed_abandoned() {
    // Given a session a killed process left behind
    let (engine, _, project) = set_up(Setup::default()).await;
    let orphan = Orphan::make(&engine, &project, Lock::Released).await;

    // When the sessions are listed
    let sessions = engine.sessions(&project, 20).await.unwrap();

    // Then it's abandoned, ended at its last write
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, orphan.session);
    assert_eq!(sessions[0].state, SessionState::Abandoned);
    assert_eq!(sessions[0].run, Some(orphan.run));
    assert_eq!(sessions[0].ended_at, Some(orphan.last_write));
    assert!(!Engine::is_writing(orphan.folder.path()));

    // Then the log and the index are as the dead process left them
    let logged = Engine::recorded_events(orphan.folder.path(), 1).unwrap();
    assert_eq!(logged.len(), orphan.entries);
    let row = SqliteRunRepository::new(engine.index().unwrap())
        .run(&orphan.run)
        .await
        .unwrap();
    assert_eq!(row.map(|run| run.status), Some(RunStatus::Running));
}

#[tokio::test]
async fn a_session_whose_writer_holds_its_lock_is_still_executing() {
    // Given a session whose writer is alive
    let (engine, _, project) = set_up(Setup::default()).await;
    let mut orphan = Orphan::make(&engine, &project, Lock::Held).await;

    // When the sessions are listed
    let sessions = engine.sessions(&project, 20).await.unwrap();

    // Then it's executing and being written until the lock is let go
    assert_eq!(sessions[0].state, SessionState::Executing);
    assert_eq!(sessions[0].ended_at, None);
    assert!(Engine::is_writing(orphan.folder.path()));
    orphan.writer.take().unwrap().release();
    assert_eq!(settled_probe(&orphan.folder.lock()).await, State::Free);
    assert!(!Engine::is_writing(orphan.folder.path()));
}

#[tokio::test]
async fn a_session_without_a_lock_is_abandoned_once_its_log_is_an_hour_quiet() {
    // Given a session that never took a lock
    let (engine, _, project) = set_up(Setup::default()).await;
    let orphan = Orphan::make(&engine, &project, Lock::Never).await;

    for (written_ago, expected) in [
        (Duration::from_mins(1), SessionState::Executing),
        (Duration::from_hours(2), SessionState::Abandoned),
    ] {
        // When its log was last written that long ago
        File::options()
            .write(true)
            .open(orphan.folder.events())
            .unwrap()
            .set_modified(SystemTime::now() - written_ago)
            .unwrap();
        let session = engine.sessions(&project, 20).await.unwrap().remove(0);

        // Then only a quiet hour abandons it, ending it at that write
        assert_eq!(session.state, expected, "{written_ago:?}");
        if let Some(ended) = session.ended_at {
            let age = SystemTime::now().duration_since(ended).unwrap();
            assert!(age.abs_diff(written_ago) < Duration::from_mins(1));
        } else {
            assert_eq!(expected, SessionState::Executing);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn following_an_abandoned_session_ends_with_an_entry_that_is_not_logged() {
    // Given an abandoned session
    let (engine, _, project) = set_up(Setup::default()).await;
    let orphan = Orphan::make(&engine, &project, Lock::Released).await;
    let logged = Engine::recorded_events(orphan.folder.path(), 1).unwrap();

    // When it's followed, from the start and from past the log
    let following = collect(engine.events(&orphan.session, 1).await);
    let followed = tokio::time::timeout(Duration::from_mins(1), following)
        .await
        .unwrap();
    let last = followed.last().unwrap().clone();
    let rest = collect(engine.events(&orphan.session, last.seq).await).await;

    // Then an abandoned state closes the stream, and the log stays as it was
    assert_eq!(followed[..followed.len() - 1], logged);
    assert_eq!(
        last.event,
        SessionEvent::state_changed(SessionState::Abandoned)
    );
    assert_eq!(last.seq, logged.len() as u64 + 1);
    assert_eq!(last.at, orphan.last_write);
    assert_eq!(rest, [last]);
    let after = Engine::recorded_events(orphan.folder.path(), 1).unwrap();
    assert_eq!(after, logged);

    // Then its progress is an error
    let mut progress = RunProgress::new();
    for entry in &followed {
        progress.apply(entry);
    }
    assert_eq!(progress.state, Some(SessionState::Abandoned));
    assert_eq!(progress.ended_at, Some(orphan.last_write));
    assert_eq!(progress.outcome(), RunOutcome::Error);
}

#[tokio::test]
async fn a_session_the_index_says_ended_is_not_abandoned_for_having_no_writer() {
    // Given a lost writer, but a run the index has since finished
    let (engine, _, project) = set_up(Setup::default()).await;
    let orphan = Orphan::make(&engine, &project, Lock::Released).await;
    SqliteRunRepository::new(engine.index().unwrap())
        .finish(&orphan.run, RunStatus::Completed, orphan.last_write)
        .await
        .unwrap();

    // When the sessions are listed
    let states = states(&engine, &project).await;

    // Then the index wins
    assert_eq!(states, [SessionState::Completed]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lock {
    Held,
    Released,
    Never,
}

/// A session the way a killed process leaves it: a run in the index and a log that stops
/// mid-step, with its lock held by someone, released, or never taken.
struct Orphan {
    session: SessionId,
    run: RunId,
    folder: SessionFolder,
    entries: usize,
    last_write: SystemTime,
    writer: Option<SessionLock>,
}

fn setup() -> RunSetup {
    RunSetup {
        platform: Platform::Ios,
        device_name: "iPhone 17".to_owned(),
        os_name: "iOS".to_owned(),
        os_version: OsVersion::new(vec![27, 0]),
        locale: DeviceLocale::standard(),
        services_off: std::collections::BTreeSet::new(),
        build: Some("b7e1".to_owned()),
        revision: None,
        trigger: Trigger::Cli,
        environment: Some("staging".to_owned()),
        heal_mode: HealMode::Off,
    }
}

impl Orphan {
    async fn make(engine: &Engine, project: &Project, locked: Lock) -> Self {
        let (session, run) = (SessionId::new(), RunId::new());
        let folder =
            SessionStore::new(&engine.configuration().store).folder(&session, project.id());
        let started = SystemTime::UNIX_EPOCH + Duration::from_mins(29_866_152);
        let mut writer =
            (locked != Lock::Never).then(|| SessionLock::take(&folder.lock()).unwrap());
        let log =
            EventLog::<SessionEvent>::open(folder.events(), SecretRedaction::default()).unwrap();
        let events = vec![
            SessionEvent::state_changed(SessionState::Queued),
            SessionEvent::state_changed(SessionState::Building),
            SessionEvent::state_changed(SessionState::PreparingDevice),
            SessionEvent::RunStarted {
                run_id: run,
                project_id: project.id().clone(),
                setup: setup(),
                flows: Vec::new(),
            },
            SessionEvent::state_changed(SessionState::Executing),
            SessionEvent::RunFlowStarted {
                flow_id: FlowId::new("b.next"),
            },
            SessionEvent::RunStepStarted {
                path: StepPath::from_raw("s1"),
                flow_id: FlowId::new("b.next"),
                intent: "Tap Next".to_owned(),
            },
        ];
        for event in &events {
            log.append(event, started).unwrap();
        }
        log.close().unwrap();
        let mut row = Run::new(project.id().clone(), session, setup(), started);
        row.id = run;
        SqliteRunRepository::new(engine.index().unwrap())
            .insert(&row)
            .await
            .unwrap();
        if locked == Lock::Released {
            if let Some(writer) = &mut writer {
                writer.release();
            }
            settled_probe(&folder.lock()).await;
        }
        let last_write = fs::metadata(folder.events()).unwrap().modified().unwrap();
        Self {
            session,
            run,
            folder,
            entries: events.len(),
            last_write,
            writer: if locked == Lock::Held { writer } else { None },
        }
    }
}

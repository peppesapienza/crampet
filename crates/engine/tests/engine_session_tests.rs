//! Past sessions, the project's list from the index, and following
//! one by id from its folder, as an engine that didn't run it (a relaunched app) does.

mod support;

use std::fs::{self, File};
use std::time::{Duration, SystemTime};

use crampet_device::{DeviceLocale, OsVersion};
use crampet_engine::progress::RunProgress;
use crampet_engine::session_event::{SessionEvent, SessionState};
use crampet_engine::{Engine, RunOutcome, RunRequest, SessionKind, SummaryFlow};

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
use support::runs::{HangingDriver, Setup, set_up};

fn request(flow: &str) -> RunRequest {
    RunRequest {
        flows: vec![FlowId::new(flow)],
        ..support::runs::on_sim_1()
    }
}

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

#[tokio::test]
async fn lists_the_projects_sessions_newest_first() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let first = engine.start_run(&project, request("a.home")).await.unwrap();
    collect(engine.events(&first.session, 1).await).await;
    let second = engine
        .start_run(&project, request("c.missing"))
        .await
        .unwrap();
    let logged = collect(engine.events(&second.session, 1).await).await;

    let sessions = engine.sessions(&project, 20).await.unwrap();

    let ids: Vec<SessionId> = sessions.iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![second.session, first.session]);
    let runs: Vec<Option<RunId>> = sessions.iter().map(|s| s.run).collect();
    assert_eq!(runs, vec![Some(second.run), Some(first.run)]);
    assert!(
        sessions
            .iter()
            .all(|s| s.kind == SessionKind::Run && s.state == SessionState::Completed)
    );
    assert_eq!(
        sessions[0].flows,
        vec![SummaryFlow {
            id: FlowId::new("c.missing"),
            status: RunResultStatus::Failed
        }]
    );
    assert_eq!(
        sessions[1].flows,
        vec![SummaryFlow {
            id: FlowId::new("a.home"),
            status: RunResultStatus::Passed
        }]
    );
    let started = logged
        .iter()
        .find(|entry| matches!(entry.event, SessionEvent::RunStarted { .. }));
    assert_eq!(Some(sessions[0].started_at), started.map(|entry| entry.at));
    assert_eq!(sessions[0].ended_at, logged.last().map(|entry| entry.at));
    let limited: Vec<SessionId> = engine
        .sessions(&project, 1)
        .await
        .unwrap()
        .iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(limited, vec![second.session]);
}

#[tokio::test]
async fn a_project_without_runs_has_no_sessions() {
    let (engine, _, project) = set_up(Setup::default()).await;

    assert_eq!(engine.sessions(&project, 20).await.unwrap(), Vec::new());
}

#[tokio::test]
async fn a_past_session_is_followed_from_its_folder_by_another_engine() {
    let (engine, platform, project) = set_up(Setup::default()).await;
    let handle = engine.start_run(&project, request("b.next")).await.unwrap();
    let all = collect(engine.events(&handle.session, 1).await).await;
    let relaunched = relaunched(&engine, &platform);

    let replayed = collect(relaunched.events(&handle.session, 1).await).await;
    let rest = collect(relaunched.events(&handle.session, 4).await).await;

    assert_eq!(replayed, all);
    assert_eq!(rest, all[3..].to_vec());
    let ids: Vec<SessionId> = relaunched
        .sessions(&project, 20)
        .await
        .unwrap()
        .iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids, vec![handle.session]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_still_running_elsewhere_is_followed_to_its_end() {
    let (engine, platform, project) = set_up(Setup::default()).await;
    let handle = engine.start_run(&project, request("b.next")).await.unwrap();
    let all = collect(engine.events(&handle.session, 1).await).await;
    let relaunched = relaunched(&engine, &platform);
    let folder = SessionFolder::new(&handle.folder.path);
    // Another process is mid-run: its log lacks the terminal entry for now.
    let log = fs::read_to_string(folder.events()).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    fs::write(folder.events(), lines[..lines.len() - 1].join("\n") + "\n").unwrap();
    let mut writer = SessionLock::take(&folder.lock()).unwrap();

    let session = handle.session;
    let following =
        tokio::spawn(async move { collect(relaunched.events(&session, 1).await).await });
    tokio::time::sleep(Duration::from_millis(700)).await;
    fs::write(folder.events(), &log).unwrap();
    writer.release();

    let followed = tokio::time::timeout(Duration::from_mins(1), following)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(followed, all);
}

#[tokio::test]
async fn a_run_whose_log_is_outside_the_store_is_not_listed() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let handle = engine
        .start_run(
            &project,
            RunRequest {
                artifacts_directory: Some(support::folder()),
                ..request("b.next")
            },
        )
        .await
        .unwrap();
    collect(engine.events(&handle.session, 1).await).await;

    assert_eq!(engine.sessions(&project, 20).await.unwrap(), Vec::new());
}

#[tokio::test]
async fn a_session_the_index_doesnt_know_has_no_events() {
    let engine = support::engine(&[]);

    let error = engine
        .events(&SessionId::new(), 1)
        .await
        .collect()
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
}

#[tokio::test]
async fn a_session_whose_folder_is_gone_fails_to_be_read() {
    let (engine, platform, project) = set_up(Setup::default()).await;
    let handle = engine.start_run(&project, request("b.next")).await.unwrap();
    collect(engine.events(&handle.session, 1).await).await;
    let relaunched = relaunched(&engine, &platform);
    fs::remove_dir_all(&handle.folder.path).unwrap();

    let error = relaunched
        .events(&handle.session, 1)
        .await
        .collect()
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::StorageFailed);
}

// Evidence (D26, D30)

#[tokio::test]
async fn lists_a_sessions_evidence_live_and_from_its_folder() {
    let (engine, platform, project) = set_up(Setup::default()).await;
    let handle = engine.start_run(&project, request("a.home")).await.unwrap();
    collect(engine.events(&handle.session, 1).await).await;
    let relaunched = relaunched(&engine, &platform);

    let evidence = engine.evidence(&handle.session).await.unwrap();

    // The fake driver writes no `driver.log`.
    let paths: Vec<&str> = evidence.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        vec!["a.home/001-s1.snapshot.json", "a.home/002-s2.snapshot.json"]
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
async fn finds_the_step_in_the_last_run_that_passed_the_flow_before() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let first = engine.start_run(&project, request("a.home")).await.unwrap();
    collect(engine.events(&first.session, 1).await).await;
    let second = engine.start_run(&project, request("a.home")).await.unwrap();
    collect(engine.events(&second.session, 1).await).await;
    let flow = FlowId::new("a.home");
    let s2 = StepPath::new(vec!["s2".into()]);
    let s9 = StepPath::new(vec!["s9".into()]);

    let green = engine
        .last_green_evidence(&flow, &s2, &second.session)
        .await
        .unwrap()
        .unwrap();
    let none = engine
        .last_green_evidence(&flow, &s2, &first.session)
        .await
        .unwrap();
    let no_step = engine
        .last_green_evidence(&flow, &s9, &second.session)
        .await
        .unwrap();

    assert_eq!(green.session, first.session);
    assert_eq!(green.run, first.run);
    assert_eq!(green.snapshot.path, "a.home/002-s2.snapshot.json");
    assert_eq!(none, None);
    assert_eq!(no_step, None);
}

#[tokio::test]
async fn an_unknown_session_has_no_evidence() {
    let engine = support::engine(&[]);

    assert!(engine.evidence(&SessionId::new()).await.is_err());
}

// A session whose process died (ADR-0016)

#[tokio::test]
async fn a_running_session_holds_its_lock_until_it_ends() {
    let (engine, _, project) = set_up(Setup {
        ui: Some(crampet_device_test_support::ui_driver(
            &std::sync::Arc::new(HangingDriver),
        )),
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, request("b.next")).await.unwrap();
    let mut mid_run = Vec::new();

    let mut events = engine.events(&handle.session, 1).await;
    while let Some(entry) = events.next().await {
        if let SessionEvent::RunStepStarted { .. } = entry.unwrap().event {
            mid_run = states(&engine, &project).await;
            engine.cancel(&handle.session).await;
        }
    }

    assert_eq!(mid_run, vec![SessionState::Executing]);
    assert_eq!(
        states(&engine, &project).await,
        vec![SessionState::Cancelled]
    );
    let lock = SessionFolder::new(&handle.folder.path).lock();
    assert_eq!(settled_probe(&lock).await, State::Free);
}

async fn states(engine: &Engine, project: &Project) -> Vec<SessionState> {
    engine
        .sessions(project, 20)
        .await
        .unwrap()
        .iter()
        .map(|s| s.state)
        .collect()
}

#[tokio::test]
async fn a_session_whose_writer_is_gone_is_listed_abandoned() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let orphan = Orphan::make(&engine, &project, Lock::Released).await;

    let sessions = engine.sessions(&project, 20).await.unwrap();

    let ids: Vec<SessionId> = sessions.iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![orphan.session]);
    assert_eq!(
        states(&engine, &project).await,
        vec![SessionState::Abandoned]
    );
    assert_eq!(sessions[0].run, Some(orphan.run));
    assert_eq!(sessions[0].ended_at, Some(orphan.last_write));
    // The log and the index are as the dead process left them.
    assert_eq!(
        Engine::recorded_events(orphan.folder.path(), 1)
            .unwrap()
            .len(),
        orphan.entries
    );
    let row = SqliteRunRepository::new(engine.index().unwrap())
        .run(&orphan.run)
        .await
        .unwrap();
    assert_eq!(row.map(|run| run.status), Some(RunStatus::Running));
}

#[tokio::test]
async fn a_session_whose_writer_holds_its_lock_is_still_executing() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let mut orphan = Orphan::make(&engine, &project, Lock::Held).await;

    let sessions = engine.sessions(&project, 20).await.unwrap();

    assert_eq!(
        sessions.iter().map(|s| s.state).collect::<Vec<_>>(),
        vec![SessionState::Executing]
    );
    assert_eq!(sessions[0].ended_at, None);
    if let Some(writer) = &mut orphan.writer {
        writer.release();
    }
}

#[tokio::test]
async fn a_session_without_a_lock_is_abandoned_once_its_log_is_an_hour_quiet() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let orphan = Orphan::make(&engine, &project, Lock::Never).await;
    let listed = async |written_ago: Duration| {
        File::options()
            .write(true)
            .open(orphan.folder.events())
            .unwrap()
            .set_modified(SystemTime::now() - written_ago)
            .unwrap();
        engine.sessions(&project, 20).await.unwrap().remove(0)
    };

    assert_eq!(
        listed(Duration::from_mins(1)).await.state,
        SessionState::Executing
    );
    let quiet = listed(Duration::from_hours(2)).await;
    assert_eq!(quiet.state, SessionState::Abandoned);
    let ended = quiet.ended_at.unwrap();
    let age = SystemTime::now().duration_since(ended).unwrap();
    assert!(age.abs_diff(Duration::from_hours(2)) < Duration::from_mins(1));
}

#[tokio::test(flavor = "multi_thread")]
async fn following_an_abandoned_session_ends_with_an_abandoned_entry_that_is_not_logged() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let orphan = Orphan::make(&engine, &project, Lock::Released).await;
    let logged = Engine::recorded_events(orphan.folder.path(), 1).unwrap();

    let followed = tokio::time::timeout(
        Duration::from_mins(1),
        collect(engine.events(&orphan.session, 1).await),
    )
    .await
    .unwrap();
    let last = followed.last().unwrap().clone();

    assert_eq!(followed[..followed.len() - 1].to_vec(), logged);
    assert_eq!(
        last.event,
        SessionEvent::state_changed(SessionState::Abandoned)
    );
    assert_eq!(last.seq, logged.len() as u64 + 1);
    assert_eq!(last.at, orphan.last_write);
    assert_eq!(
        Engine::recorded_events(orphan.folder.path(), 1).unwrap(),
        logged
    );
    // From the end of the log, all that is left is the end.
    let rest = collect(engine.events(&orphan.session, last.seq).await).await;
    assert_eq!(rest, vec![last]);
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
    let (engine, _, project) = set_up(Setup::default()).await;
    let orphan = Orphan::make(&engine, &project, Lock::Released).await;
    // It ended after the first read of the index, as far as a lister can tell.
    SqliteRunRepository::new(engine.index().unwrap())
        .finish(&orphan.run, RunStatus::Completed, orphan.last_write)
        .await
        .unwrap();

    assert_eq!(
        states(&engine, &project).await,
        vec![SessionState::Completed]
    );
}

#[tokio::test]
async fn a_log_is_being_written_while_its_lock_is_held() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let mut held = Orphan::make(&engine, &project, Lock::Held).await;
    let gone = Orphan::make(&engine, &project, Lock::Released).await;

    assert!(Engine::is_writing(held.folder.path()));
    assert!(!Engine::is_writing(gone.folder.path()));
    if let Some(writer) = &mut held.writer {
        writer.release();
    }
    assert_eq!(settled_probe(&held.folder.lock()).await, State::Free);
    assert!(!Engine::is_writing(held.folder.path()));
}

#[tokio::test]
async fn an_ended_session_is_not_abandoned_for_having_no_writer() {
    let (engine, platform, project) = set_up(Setup::default()).await;
    let handle = engine.start_run(&project, request("b.next")).await.unwrap();
    let all = collect(engine.events(&handle.session, 1).await).await;
    let relaunched = relaunched(&engine, &platform);

    let lock = SessionFolder::new(&handle.folder.path).lock();
    assert_eq!(settled_probe(&lock).await, State::Free);
    assert_eq!(
        states(&relaunched, &project).await,
        vec![SessionState::Completed]
    );
    assert_eq!(
        collect(relaunched.events(&handle.session, 1).await).await,
        all
    );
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

/// `SessionEventTests.setup`.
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

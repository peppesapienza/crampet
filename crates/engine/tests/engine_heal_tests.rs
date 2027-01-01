//! Heal sessions on a fake platform with scripted agents: every end a session has, cancelling
//! it, a repair over two flow files, and what it writes.

mod support;

#[path = "support/heal.rs"]
mod heal;

use std::fs;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};

use crampet_device::CrashReport;
use crampet_engine::session_event::HealState::{
    Healing, Proposed, Reproducing, Triaging, Verifying,
};
use crampet_engine::session_event::{HealClass, HealState, ReproductionOutcome, SessionEvent};
use crampet_engine::{Engine, KeepsDriver};
use crampet_healing::{Cause, FailureClass};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use heal::{Heal, Heals, tapping};
use support::runs::on_sim_1;

/// One flow, `a.open`, that taps `old`, in an app that has renamed it to `new`.
async fn renamed() -> Heals {
    Heals::new(&[("a.open", tapping("a.open", &["old"]))], &["new"]).await
}

fn count(healed: &heal::Healed, wanted: impl Fn(&SessionEvent) -> bool) -> usize {
    healed
        .entries
        .iter()
        .filter(|entry| wanted(&entry.event))
        .count()
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[tokio::test]
async fn a_repair_that_passes_every_verification_run_is_proposed() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    assert_eq!(
        request.cause,
        Cause {
            flow_id: "a.open".into(),
            step: "s1".into(),
            failed_flow: "a.open".into(),
            also_failing: Vec::new(),
        }
    );
    let before = heals.flow_file("a.open");
    heals.script.drift();
    heals.script.heal(Heal::Tap("new"));

    let healed = heals.healed(request).await;

    assert_eq!(
        healed.states(),
        [Reproducing, Triaging, Healing, Verifying, Proposed]
    );
    let proposal = heals.proposal(&healed.session).await.unwrap();
    assert_eq!(proposal.id, healed.session);
    assert_eq!(proposal.verification_runs, 3);
    assert!((proposal.cost_usd - 0.75).abs() < f64::EPSILON);
    let repaired: Vec<_> = proposal.repairs.iter().collect();
    assert_eq!(repaired.len(), 1);
    assert!(repaired[0].patch.patched.yaml().contains("id: \"new\""));
    assert_eq!(heals.flow_file("a.open"), before);
    let record = heals.summary(&healed.session).await;
    assert_eq!(record.state, Proposed);
    assert_eq!(record.class, Some(HealClass::Drift));

    // The reproduction and each verification run keep their evidence.
    for file in [
        "a.open/divergence.png",
        "a.open@2/001-s1.png",
        "a.open@3/001-s1.png",
        "a.open@4/001-s1.png",
    ] {
        assert!(healed.evidence.iter().any(|path| path == file), "{file}");
    }
    assert_eq!(
        count(&healed, |e| matches!(e, SessionEvent::HealFlowRun { .. })),
        4
    );
    assert_eq!(
        count(&healed, |e| matches!(
            e,
            SessionEvent::HealReproduced {
                outcome: ReproductionOutcome::SameFailure
            }
        )),
        1
    );
    assert_eq!(
        count(&healed, |e| matches!(e, SessionEvent::AgentSpent { .. })),
        2
    );
    assert_eq!(heals.script.made.load(Ordering::SeqCst), 1);
    assert_eq!(heals.script.stopped.load(Ordering::SeqCst), 1);
    let log = heals.platform.log();
    assert_eq!(
        log.iter().filter(|c| c.starts_with("stopDriver")).count(),
        2,
        "{log:?}"
    );
}

#[tokio::test]
async fn the_triager_gets_the_failing_screen_and_the_last_green_one() {
    let heals = Heals::new(&[("a.open", tapping("a.open", &["old"]))], &["old"]).await;
    assert_eq!(heals.run(&["a.open"], on_sim_1()).await.len(), 0);
    heals.app.show(&["new"]);
    let request = heals.failure(&["a.open"]).await;
    heals.script.drift();
    heals.script.heal(Heal::Tap("new"));

    heals.healed(request).await;

    let requests = lock(&heals.script.requests);
    let identifier = |screen: &Option<crampet_device::Snapshot>| {
        screen.as_ref().unwrap().root.children[0].identifier.clone()
    };
    assert_eq!(identifier(&requests[0].screen).as_deref(), Some("new"));
    assert_eq!(identifier(&requests[0].last_green).as_deref(), Some("old"));
    assert_eq!(requests[0].intent, "Tap old");
}

#[tokio::test]
async fn a_change_that_breaks_two_flow_files_gives_one_proposal_with_two_repairs() {
    let account = "crampet: 0
id: b.account
name: Account
intent: Open the account
steps:
  - id: s1
    intent: Sign in
    runFlow: { ref: a.sign-in }
  - id: s2
    intent: Open the account
    tapOn:
      selector: { id: \"account.old\" }
    timeoutMs: 200
";
    let heals = Heals::new(
        &[
            ("a.sign-in", tapping("a.sign-in", &["signin.old"])),
            ("b.account", account.to_owned()),
        ],
        &["signin.new", "account.new"],
    )
    .await;
    let request = heals.failure(&["b.account"]).await;
    assert_eq!(request.cause.flow_id, FlowId::new("a.sign-in"));
    let before = (heals.flow_file("a.sign-in"), heals.flow_file("b.account"));
    heals.script.drift();
    heals.script.heal(Heal::Tap("signin.new"));
    heals.script.drift();
    heals.script.heal(Heal::Tap("account.new"));

    let healed = heals.healed(request).await;

    assert_eq!(healed.state(), HealState::Proposed);
    let proposal = heals.proposal(&healed.session).await.unwrap();
    let flows: Vec<_> = proposal
        .repairs
        .iter()
        .map(|repair| repair.flow_id().0.clone())
        .collect();
    assert_eq!(flows, ["a.sign-in", "b.account"]);
    let tasks = lock(&heals.script.tasks);
    // After the called flow's last step comes the caller's next one.
    assert_eq!(tasks[0].next_step.as_ref().unwrap().id.as_str(), "s2");
    assert_eq!(tasks[1].next_step, None);
    assert_eq!(
        (heals.flow_file("a.sign-in"), heals.flow_file("b.account")),
        before
    );
}

#[tokio::test]
async fn a_repair_that_fails_its_checks_is_never_proposed() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.script.drift();
    heals.script.heal(Heal::Tap("wrong"));
    heals.script.heal(Heal::Tap("wrong.again"));

    let healed = heals.healed(request).await;

    assert_eq!(healed.state(), HealState::NeedsHuman);
    assert_eq!(heals.proposal(&healed.session).await, None);
    assert_eq!(lock(&heals.script.retries).len(), 1);
    assert_eq!(
        count(&healed, |e| matches!(
            e,
            SessionEvent::HealVerificationFailed { .. }
        )),
        2
    );
}

#[tokio::test]
async fn a_flow_that_failed_every_attempt_is_one_failure_with_its_last_attempts_evidence() {
    let heals = renamed().await;
    heals.retries_by_default(2);

    let requests = heals.run(&["a.open"], on_sim_1()).await;

    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].cause.also_failing, [] as [FlowId; 0]);
    let run = fs::read_dir(heals.sessions_folder())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let snapshot = |folder: &str| {
        run.join("artifacts")
            .join(folder)
            .join("divergence.snapshot.json")
    };
    // Only the last attempt's files are read.
    fs::write(snapshot("a.open"), "not a snapshot").unwrap();
    let again = heals
        .engine
        .heal_requests(&heals.project, &requests[0].run)
        .await;
    assert_eq!(again.unwrap().len(), 1);
    fs::write(snapshot("a.open@3"), "not a snapshot").unwrap();
    let again = heals
        .engine
        .heal_requests(&heals.project, &requests[0].run)
        .await;
    assert_eq!(again.unwrap_err().code, Code::StorageFailed);
}

#[tokio::test]
async fn a_heal_runs_the_flow_once_each_time_whatever_the_project_retries() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.retries_by_default(2);
    heals.script.drift();
    heals.script.heal(Heal::Tap("wrong"));
    heals.script.heal(Heal::Tap("wrong.again"));

    let healed = heals.healed(request).await;

    // The reproduction, then one failed verification run of each repair.
    assert_eq!(
        count(&healed, |e| matches!(e, SessionEvent::HealFlowRun { .. })),
        3
    );
}

#[tokio::test]
async fn a_flow_that_passes_again_is_flaky_or_resolved_by_the_build() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.app.show(&["old"]);

    let flaky = heals.healed(request.clone()).await;
    heals.platform.builds.change_app();
    let resolved = heals.healed(request).await;

    assert_eq!(flaky.state(), HealState::Flaky);
    assert_eq!(resolved.state(), HealState::Resolved);
    assert_eq!(heals.script.made.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_crash_of_the_app_is_a_regression_with_no_device_and_no_agent() {
    let heals = renamed().await;
    let report = support::folder().join("App.ips");
    fs::write(&report, "crashed").unwrap();
    heals.app.stopped.store(true, Ordering::SeqCst);
    heals.platform.device.crash(CrashReport {
        file: report,
        app_id: "com.example.app".to_owned(),
        date: SystemTime::now(),
        exception: None,
        reason: None,
        frames: Vec::new(),
    });
    let request = heals.failure(&["a.open"]).await;
    let boots = |log: Vec<String>| log.iter().filter(|c| c.starts_with("boot")).count();
    let before = boots(heals.platform.log());

    let healed = heals.healed(request).await;

    assert_eq!(healed.states(), [HealState::SuspectedRegression]);
    assert_eq!(
        count(&healed, |e| matches!(
            e,
            SessionEvent::HealClassified {
                class: HealClass::Regression
            }
        )),
        1
    );
    assert_eq!(boots(heals.platform.log()), before);
    assert_eq!(heals.script.made.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn triage_ends_what_it_doesnt_call_drift() {
    for (class, confidence, state) in [
        (
            FailureClass::Regression,
            0.9,
            HealState::SuspectedRegression,
        ),
        (FailureClass::Environment, 0.9, HealState::EnvironmentIssue),
        (FailureClass::Unknown, 0.9, HealState::NeedsHuman),
        (FailureClass::Drift, 0.5, HealState::NeedsHuman),
    ] {
        let heals = renamed().await;
        let request = heals.failure(&["a.open"]).await;
        heals.script.triage(class, confidence, "Because");

        let healed = heals.healed(request).await;

        assert_eq!(healed.state(), state, "{class:?} {confidence}");
        assert!(lock(&heals.script.tasks).is_empty());
    }
}

#[tokio::test]
async fn an_agent_that_gives_up_or_fails_ends_the_session_without_a_proposal() {
    let spent = CrampetError::new(Code::BudgetExceeded, "Spent");
    for (heal, state) in [
        (
            Heal::Unreachable("Looked everywhere"),
            HealState::SuspectedRegression,
        ),
        (Heal::Fail(spent), HealState::NeedsHuman),
    ] {
        let heals = renamed().await;
        let request = heals.failure(&["a.open"]).await;
        heals.script.drift();
        heals.script.heal(heal);

        let healed = heals.healed(request).await;

        assert_eq!(healed.state(), state);
        assert_eq!(heals.proposal(&healed.session).await, None);
    }
}

#[tokio::test]
async fn a_spent_budget_stops_the_session_before_the_next_agent() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.script.drift();
    *lock(&heals.script.triage_turns) = 40;

    let healed = heals.healed(request).await;

    assert_eq!(healed.state(), HealState::NeedsHuman);
    assert!(healed.needs_human().starts_with("BUDGET_EXCEEDED"));
    assert!(lock(&heals.script.tasks).is_empty());
}

#[tokio::test]
async fn an_agent_still_at_work_when_the_time_is_up_is_stopped() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.script.drift();
    heals.script.heal(Heal::Hang);
    let session = heals.start(request).await;
    heals.script.hanging.notified().await;

    tokio::time::pause();
    tokio::time::advance(Duration::from_mins(11)).await;
    let healed = heals.ended(session).await;

    assert_eq!(healed.state(), HealState::NeedsHuman);
}

#[tokio::test]
async fn a_device_that_fails_is_the_environments_and_the_repair_isnt_blamed() {
    // Before the reproduction.
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals
        .platform
        .device
        .fail_boot(CrampetError::new(Code::DeviceUnavailable, "In use"));
    let healed = heals.healed(request).await;
    assert_eq!(healed.state(), HealState::EnvironmentIssue);
    assert_eq!(healed.error(), Some(Code::DeviceUnavailable));

    // During a verification run.
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.script.drift();
    heals.script.heal(Heal::BreakThenTap("new"));
    let healed = heals.healed(request).await;
    assert_eq!(healed.state(), HealState::EnvironmentIssue);
    assert_eq!(heals.proposal(&healed.session).await, None);
    assert!(lock(&heals.script.retries).is_empty());
}

#[tokio::test]
async fn a_proposal_that_cant_be_stored_fails_the_session() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.script.drift();
    heals.script.heal(Heal::Tap("new"));
    *lock(&heals.script.blocks_proposal_in) = Some(heals.sessions_folder());

    let healed = heals.healed(request).await;

    assert_eq!(healed.state(), HealState::Failed);
    // The store writes a proposal once, so it refuses the one already there.
    assert_eq!(healed.error(), Some(Code::InvalidArguments));
    assert_eq!(
        heals.summary(&healed.session).await.state,
        HealState::Failed
    );
}

#[tokio::test]
async fn a_cancelled_session_stops_the_agents_and_the_driver_and_proposes_nothing() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.script.drift();
    heals.script.heal(Heal::Hang);
    let session = heals.start(request).await;
    heals.script.hanging.notified().await;

    heals.engine.cancel(&session).await;
    let healed = heals.ended(session).await;

    assert_eq!(healed.state(), HealState::Cancelled);
    assert_eq!(heals.script.stopped.load(Ordering::SeqCst), 1);
    assert_eq!(heals.proposal(&healed.session).await, None);
    support::assert_nothing_left_running(&heals.platform.log());
}

#[tokio::test]
async fn a_session_cancelled_while_preparing_stops_the_driver() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.platform.device.hold_install();
    let session = heals.start(request).await;
    // Until the second session's driver, after the run's, is starting.
    let started = || {
        heals
            .platform
            .log()
            .iter()
            .filter(|call| call.starts_with("startDriver"))
            .count()
    };
    while started() < 2 {
        tokio::task::yield_now().await;
    }

    heals.engine.cancel(&session).await;
    let healed = heals.ended(session).await;

    assert_eq!(healed.state(), HealState::Cancelled);
    support::assert_nothing_left_running(&heals.platform.log());
}

#[tokio::test]
async fn heals_run_one_after_another() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.script.drift();
    heals.script.heal(Heal::Hang);
    let first = heals.start(request.clone()).await;
    heals.script.hanging.notified().await;
    heals.app.show(&["old"]);
    let second = heals.start(request).await;
    let boots = || {
        heals
            .platform
            .log()
            .iter()
            .filter(|call| call.starts_with("boot"))
            .count()
    };
    let while_first_works = boots();

    heals.engine.cancel(&first).await;
    let second = heals.ended(second).await;

    assert_eq!(second.state(), HealState::Flaky);
    assert_eq!(boots(), while_first_works + 1);
}

#[tokio::test]
async fn a_kept_driver_serves_the_heal_after_the_run() {
    let heals = renamed().await;
    let mut keeping = on_sim_1();
    keeping.keeps_driver = KeepsDriver::InProcess;
    let mut request = heals.run(&["a.open"], keeping).await.remove(0);
    request.device = on_sim_1().device;
    request.keeps_driver = KeepsDriver::InProcess;
    heals.app.show(&["old"]);

    heals.healed(request).await;

    let log = heals.platform.log();
    assert_eq!(
        log.iter().filter(|c| c.starts_with("startDriver")).count(),
        1,
        "{log:?}"
    );
    assert!(log.iter().any(|c| c == "reuseDriver"), "{log:?}");
    heals.engine.shutdown().await;
}

#[tokio::test]
async fn a_heal_doesnt_start_for_a_flow_changed_since_the_run_or_an_unknown_cause() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    let mut other = request.clone();
    other.cause.step = "s9".into();

    let unknown = heals.engine.start_heal(&heals.project, other).await;
    fs::write(
        heals.project.root.join(".crampet/flows/a.open.flow.yaml"),
        tapping("a.open", &["older"]),
    )
    .unwrap();
    let changed = heals.engine.start_heal(&heals.project, request).await;

    assert_eq!(unknown.unwrap_err().code, Code::InvalidArguments);
    let changed = changed.unwrap_err();
    assert_eq!(changed.code, Code::InvalidArguments);
    assert!(changed.hint.unwrap().contains("Run the flow again"));
    assert_eq!(heals.recorded().await, 0);
}

/// Unix only: Windows has no mode bits that keep a folder's owner from writing in it.
#[cfg(unix)]
#[tokio::test]
async fn a_heal_whose_log_cant_be_opened_leaves_no_record() {
    use std::os::unix::fs::PermissionsExt;

    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    let sessions = heals.sessions_folder();
    let mode = |mode| fs::set_permissions(&sessions, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    // Root writes anywhere.
    let writable = fs::create_dir(sessions.join("probe")).is_ok();

    let started = heals.engine.start_heal(&heals.project, request).await;
    mode(0o755);

    if !writable {
        assert_eq!(started.unwrap_err().code, Code::StorageFailed);
        assert_eq!(heals.recorded().await, 0);
    }
}

#[tokio::test]
async fn an_unknown_run_has_nothing_to_heal() {
    let heals = renamed().await;

    let error = heals
        .engine
        .heal_requests(&heals.project, &crampet_primitives::RunId::new())
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
}

#[tokio::test]
async fn a_secret_is_in_neither_the_log_nor_what_the_agents_read() {
    let flow = tapping("a.open", &["old"]);
    let heals = Heals::configured(
        &[("a.open", flow)],
        &["hunter2"],
        Some("API_HOST=localhost\nSECRET_PIN=hunter2\n"),
    )
    .await;
    let mut in_staging = on_sim_1();
    in_staging.environment = Some("staging".to_owned());
    let mut request = heals.run(&["a.open"], in_staging).await.remove(0);
    request.device = on_sim_1().device;
    heals
        .script
        .triage(FailureClass::Drift, 0.9, "It shows hunter2");
    heals.script.heal(Heal::Unreachable("Typed hunter2"));

    let healed = heals.healed(request).await;

    let folder = heals.engine.evidence(&healed.session).await.unwrap();
    for file in folder
        .files
        .iter()
        .filter(|f| f.path.contains(".snapshot."))
    {
        assert!(!fs::read_to_string(&file.file).unwrap().contains("hunter2"));
    }
    for entry in &healed.entries {
        assert!(!format!("{:?}", entry.event).contains("hunter2"));
    }
    let requests = lock(&heals.script.requests);
    assert!(!format!("{:?}", requests[0]).contains("hunter2"));
    let variables = lock(&heals.script.variables);
    assert_eq!(variables["API_HOST"], "localhost");
    assert!(!variables.values().any(|value| value == "hunter2"));
}

#[tokio::test]
async fn a_repair_that_would_write_a_secret_into_a_flow_needs_a_person() {
    let heals = Heals::configured(
        &[("a.open", tapping("a.open", &["old"]))],
        &["new"],
        Some("SECRET_PIN=hunter2\n"),
    )
    .await;
    let mut in_staging = on_sim_1();
    in_staging.environment = Some("staging".to_owned());
    let mut request = heals.run(&["a.open"], in_staging).await.remove(0);
    request.device = on_sim_1().device;
    heals.script.drift();
    heals.script.heal(Heal::Tap("hunter2"));

    let healed = heals.healed(request).await;

    assert_eq!(healed.state(), HealState::NeedsHuman);
    assert_eq!(heals.proposal(&healed.session).await, None);
}

#[tokio::test]
async fn a_healed_log_reads_back_from_its_folder() {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    heals.script.triage(FailureClass::Regression, 0.9, "Gone");
    let handle = heals
        .engine
        .start_heal(&heals.project, request)
        .await
        .unwrap();
    let healed = heals.ended(handle.session).await;

    let read = Engine::recorded_events(handle.folder.path(), 1).unwrap();

    assert_eq!(read, healed.entries);
}

#[tokio::test]
async fn a_run_starts_heals_on_its_own_unless_the_projects_mode_is_off() {
    let heals = renamed().await;
    let run = heals.failure(&["a.open"]).await.run;
    let requests = heals.engine.automatic_heal_requests(&heals.project, &run);
    assert_eq!(requests.await.unwrap().len(), 1);

    let config = heals.project.root.join(".crampet/crampet.yaml");
    let yaml = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("{yaml}healing:\n  mode: \"off\"\n")).unwrap();
    let run = heals.failure(&["a.open"]).await.run;

    let requests = heals.engine.automatic_heal_requests(&heals.project, &run);
    assert_eq!(requests.await.unwrap().len(), 0);
}

//! Heal sessions on a fake platform with scripted agents: every end a session has, cancelling
//! it, a repair over two flow files, and what it writes.

use crate::support;

use crate::heal;

use std::fs;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crampet_engine::session_event::HealState::{
    Healing, Proposed, Reproducing, Triaging, Verifying,
};
use crampet_engine::session_event::{HealClass, HealState, ReproductionOutcome, SessionEvent};
use crampet_engine::{Engine, HealRequest, KeepsDriver};
use crampet_healing::{Cause, FailureClass};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, RunId};
use heal::{Heal, Healed, Heals, lock, tapping};
use support::runs::on_sim_1;

/// One flow, `a.open`, that taps `old`, in an app that has renamed it to `new`.
async fn renamed() -> Heals {
    Heals::new(&[("a.open", tapping("a.open", &["old"]))], &["new"]).await
}

/// `renamed`, and what its failed run has to heal.
async fn failed() -> (Heals, HealRequest) {
    let heals = renamed().await;
    let request = heals.failure(&["a.open"]).await;
    (heals, request)
}

/// What a run of `flow` against `staging`, whose env file is `env`, has to heal.
async fn failed_in_staging(buttons: &[&str], env: &str) -> (Heals, HealRequest) {
    let flows = [("a.open", tapping("a.open", &["old"]))];
    let heals = Heals::configured(&flows, buttons, Some(env)).await;
    let mut in_staging = on_sim_1();
    in_staging.environment = Some("staging".to_owned());
    let mut request = heals.run(&["a.open"], in_staging).await.remove(0);
    request.device = on_sim_1().device;
    (heals, request)
}

fn count(healed: &Healed, wanted: impl Fn(&SessionEvent) -> bool) -> usize {
    healed
        .entries
        .iter()
        .filter(|entry| wanted(&entry.event))
        .count()
}

#[tokio::test]
async fn a_repair_that_passes_every_verification_run_is_proposed() {
    // Given a flow that failed on a renamed button
    let (heals, request) = failed().await;
    let cause = Cause {
        flow_id: "a.open".into(),
        step: "s1".into(),
        failed_flow: "a.open".into(),
        also_failing: Vec::new(),
    };
    assert_eq!(request.cause, cause);
    let before = heals.flow_file("a.open");
    heals.script.repairs_with("new");

    // When it's healed
    let handle = heals.engine.start_heal(&heals.project, request).await;
    let handle = handle.unwrap();
    let healed = heals.ended(handle.session).await;

    // Then the repair is proposed and no flow file is written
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

    // Then the reproduction and each verification run keep their evidence
    for file in [
        "a.open/divergence.png",
        "a.open@2/001-s1.png",
        "a.open@3/001-s1.png",
        "a.open@4/001-s1.png",
    ] {
        assert!(healed.evidence.iter().any(|path| path == file), "{file}");
    }

    // Then the log tells the story, and reads back from its folder
    let runs = count(&healed, |e| matches!(e, SessionEvent::HealFlowRun { .. }));
    let spent = count(&healed, |e| matches!(e, SessionEvent::AgentSpent { .. }));
    let same_failure = count(&healed, |e| {
        let outcome = ReproductionOutcome::SameFailure;
        *e == SessionEvent::HealReproduced { outcome }
    });
    assert_eq!((runs, spent, same_failure), (4, 2, 1));
    let read = Engine::recorded_events(handle.folder.path(), 1).unwrap();
    assert_eq!(read, healed.entries);

    // Then the agents and both drivers, the run's and the heal's, are stopped
    assert_eq!(heals.script.made.load(Ordering::SeqCst), 1);
    assert_eq!(heals.script.stopped.load(Ordering::SeqCst), 1);
    assert_eq!(heals.calls("stopDriver"), 2, "{:?}", heals.platform.log());
}

#[tokio::test]
async fn the_triager_gets_the_failing_screen_and_the_last_green_one() {
    // Given a flow that passed once and then failed
    let heals = Heals::new(&[("a.open", tapping("a.open", &["old"]))], &["old"]).await;
    assert_eq!(heals.run(&["a.open"], on_sim_1()).await.len(), 0);
    heals.app.show(&["new"]);
    let request = heals.failure(&["a.open"]).await;
    heals.script.repairs_with("new");

    // When it's healed
    heals.healed(request).await;

    // Then Triage is shown both screens and the step's intent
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
    // Given a flow and the flow it calls, both broken
    let heals = Heals::two_files().await;
    let request = heals.failure(&["b.account"]).await;
    assert_eq!(request.cause.flow_id, FlowId::new("a.sign-in"));
    let before = (heals.flow_file("a.sign-in"), heals.flow_file("b.account"));
    heals.script.repairs_with("signin.new");
    heals.script.repairs_with("account.new");

    // When the cause is healed
    let healed = heals.healed(request).await;

    // Then one proposal repairs both files
    assert_eq!(healed.state(), HealState::Proposed);
    let proposal = heals.proposal(&healed.session).await.unwrap();
    let flows: Vec<_> = proposal
        .repairs
        .iter()
        .map(|repair| repair.flow_id().0.clone())
        .collect();
    assert_eq!(flows, ["a.sign-in", "b.account"]);
    assert_eq!(
        (heals.flow_file("a.sign-in"), heals.flow_file("b.account")),
        before
    );

    // Then after the called flow's last step comes the caller's next one
    let tasks = lock(&heals.script.tasks);
    assert_eq!(tasks[0].next_step.as_ref().unwrap().id.as_str(), "s2");
    assert_eq!(tasks[1].next_step, None);
}

#[tokio::test]
async fn a_repair_that_fails_twice_is_never_proposed_and_its_runs_are_not_retried() {
    // Given a project that now retries, and a Healer that is wrong twice
    let (heals, request) = failed().await;
    heals.retries_by_default(2);
    heals.script.drift();
    heals.script.heal(Heal::Tap("wrong"));
    heals.script.heal(Heal::Tap("wrong.again"));

    // When it's healed
    let healed = heals.healed(request).await;

    // Then a person is needed, after one more try
    assert_eq!(healed.state(), HealState::NeedsHuman);
    assert_eq!(heals.proposal(&healed.session).await, None);
    assert_eq!(lock(&heals.script.retries).len(), 1);
    let failed_checks = count(&healed, |e| {
        matches!(e, SessionEvent::HealVerificationFailed { .. })
    });
    assert_eq!(failed_checks, 2);

    // Then the reproduction and each repair's check ran the flow once (D85)
    let runs = count(&healed, |e| matches!(e, SessionEvent::HealFlowRun { .. }));
    assert_eq!(runs, 3);
}

#[tokio::test]
async fn a_flow_that_failed_every_attempt_is_one_failure_with_its_last_attempts_evidence() {
    // Given a project that retries twice
    let heals = renamed().await;
    heals.retries_by_default(2);

    // When the flow runs and fails every time
    let requests = heals.run(&["a.open"], on_sim_1()).await;

    // Then it's one failure
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].cause.also_failing, [] as [FlowId; 0]);

    // Then only the last attempt's files are read
    let run = fs::read_dir(heals.sessions_folder())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let spoil = |attempt: &str| {
        let folder = run.join("artifacts").join(attempt);
        fs::write(folder.join("divergence.snapshot.json"), "not a snapshot").unwrap();
    };
    let again = || heals.engine.heal_requests(&heals.project, &requests[0].run);
    spoil("a.open");
    assert_eq!(again().await.unwrap().len(), 1);
    spoil("a.open@3");
    assert_eq!(again().await.unwrap_err().code, Code::StorageFailed);
}

#[tokio::test]
async fn a_flow_that_passes_again_is_flaky_or_resolved_by_the_build() {
    // Given a failure that has gone away
    let (heals, request) = failed().await;
    heals.app.show(&["old"]);

    // When it's healed on the same build, then on a new one
    let flaky = heals.healed(request.clone()).await;
    heals.platform.builds.change_app();
    let resolved = heals.healed(request).await;

    // Then the first is flaky, the second resolved, and no agent is asked
    assert_eq!(flaky.state(), HealState::Flaky);
    assert_eq!(resolved.state(), HealState::Resolved);
    assert_eq!(heals.script.made.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_crash_of_the_app_is_a_regression_with_no_device_and_no_agent() {
    // Given a run that failed because the app crashed
    let heals = renamed().await;
    heals.crash_the_app();
    let request = heals.failure(&["a.open"]).await;
    let boots_before = heals.calls("boot");

    // When it's healed
    let healed = heals.healed(request).await;

    // Then the rules alone call it a regression
    assert_eq!(healed.states(), [HealState::SuspectedRegression]);
    let class = HealClass::Regression;
    let classified = count(&healed, |e| *e == SessionEvent::HealClassified { class });
    assert_eq!(classified, 1);
    assert_eq!(heals.calls("boot"), boots_before);
    assert_eq!(heals.script.made.load(Ordering::SeqCst), 0);
}

/// Where a heal ends when Triage says `class`, and whether the Healer was asked.
async fn triaged(class: FailureClass, confidence: f64) -> (FailureClass, HealState, bool) {
    let (heals, request) = failed().await;
    heals.script.triage(class, confidence, "Because");
    let healed = heals.healed(request).await;
    let asked = !lock(&heals.script.tasks).is_empty();
    (class, healed.state(), asked)
}

#[tokio::test]
async fn triage_ends_what_it_doesnt_call_drift() {
    use FailureClass::{Drift, Environment, Regression, Unknown};

    // When each verdict is healed, at once: each waits out its step's timeout twice
    let ends = <[_; 4]>::from(tokio::join!(
        triaged(Regression, 0.9),
        triaged(Environment, 0.9),
        triaged(Unknown, 0.9),
        triaged(Drift, 0.5),
    ));

    // Then each ends there, without the Healer
    assert_eq!(
        ends,
        [
            (Regression, HealState::SuspectedRegression, false),
            (Environment, HealState::EnvironmentIssue, false),
            (Unknown, HealState::NeedsHuman, false),
            (Drift, HealState::NeedsHuman, false),
        ]
    );
}

#[tokio::test]
async fn an_agent_that_gives_up_or_fails_ends_the_session_without_a_proposal() {
    let spent = CrampetError::new(Code::BudgetExceeded, "Spent");
    for (name, turn, state) in [
        (
            "gives up",
            Heal::Unreachable("Looked everywhere"),
            HealState::SuspectedRegression,
        ),
        ("fails", Heal::Fail(spent), HealState::NeedsHuman),
    ] {
        // Given a Healer that finds no repair
        let (heals, request) = failed().await;
        heals.script.drift();
        heals.script.heal(turn);

        // When it's healed
        let healed = heals.healed(request).await;

        // Then nothing is proposed
        assert_eq!(healed.state(), state, "{name}");
        assert_eq!(heals.proposal(&healed.session).await, None, "{name}");
    }
}

#[tokio::test]
async fn a_spent_budget_stops_the_session_before_the_next_agent() {
    // Given a Triage that spends every turn
    let (heals, request) = failed().await;
    heals.script.drift();
    *lock(&heals.script.triage_turns) = 40;

    // When it's healed
    let healed = heals.healed(request).await;

    // Then the Healer is never asked
    assert_eq!(healed.state(), HealState::NeedsHuman);
    assert!(healed.needs_human().starts_with("BUDGET_EXCEEDED"));
    assert!(lock(&heals.script.tasks).is_empty());
}

/// Starts a heal whose Healer never answers, and waits for its turn.
async fn hanging(heals: &Heals, request: HealRequest) -> crampet_primitives::SessionId {
    heals.script.drift();
    heals.script.heal(Heal::Hang);
    let session = heals.start(request).await;
    heals.script.hanging.notified().await;
    session
}

#[tokio::test]
async fn an_agent_still_at_work_when_the_time_is_up_is_stopped() {
    // Given a Healer at work
    let (heals, request) = failed().await;
    let session = hanging(&heals, request).await;

    // When the session's time is up
    tokio::time::pause();
    tokio::time::advance(Duration::from_mins(11)).await;
    let healed = heals.ended(session).await;

    // Then a person is needed
    assert_eq!(healed.state(), HealState::NeedsHuman);
}

#[tokio::test]
async fn a_cancelled_session_stops_the_agents_and_the_driver_and_proposes_nothing() {
    // Given a Healer at work
    let (heals, request) = failed().await;
    let session = hanging(&heals, request).await;

    // When the session is cancelled
    heals.engine.cancel(&session).await;
    let healed = heals.ended(session).await;

    // Then everything it started is stopped
    assert_eq!(healed.state(), HealState::Cancelled);
    assert_eq!(heals.script.stopped.load(Ordering::SeqCst), 1);
    assert_eq!(heals.proposal(&healed.session).await, None);
    support::assert_nothing_left_running(&heals.platform.log());
}

#[tokio::test]
async fn a_session_cancelled_while_preparing_stops_the_driver() {
    // Given a heal preparing the device, its driver, the second after the run's, starting
    let (heals, request) = failed().await;
    heals.platform.device.hold_install();
    let session = heals.start(request).await;
    while heals.calls("startDriver") < 2 {
        tokio::task::yield_now().await;
    }

    // When it's cancelled
    heals.engine.cancel(&session).await;
    let healed = heals.ended(session).await;

    // Then no driver is left
    assert_eq!(healed.state(), HealState::Cancelled);
    support::assert_nothing_left_running(&heals.platform.log());
}

#[tokio::test]
async fn heals_run_one_after_another() {
    // Given a heal at work and a second one asked for
    let (heals, request) = failed().await;
    let first = hanging(&heals, request.clone()).await;
    heals.app.show(&["old"]);
    let second = heals.start(request).await;
    let boots_while_first_works = heals.calls("boot");

    // When the first ends
    heals.engine.cancel(&first).await;
    let second = heals.ended(second).await;

    // Then only now does the second prepare the device
    assert_eq!(second.state(), HealState::Flaky);
    assert_eq!(heals.calls("boot"), boots_while_first_works + 1);
}

#[tokio::test]
async fn a_device_that_cant_boot_is_an_environment_issue() {
    // Given a simulator in use
    let (heals, request) = failed().await;
    let in_use = CrampetError::new(Code::DeviceUnavailable, "In use");
    heals.platform.device.fail_boot(in_use);

    // When it's healed
    let healed = heals.healed(request).await;

    // Then the device's error is the session's
    assert_eq!(healed.state(), HealState::EnvironmentIssue);
    assert_eq!(healed.error(), Some(Code::DeviceUnavailable));
}

#[tokio::test]
async fn a_driver_that_breaks_during_verification_isnt_blamed_on_the_repair() {
    // Given a driver that breaks as the Healer hands over its repair
    let (heals, request) = failed().await;
    heals.script.drift();
    heals.script.heal(Heal::BreakThenTap("new"));

    // When it's healed
    let healed = heals.healed(request).await;

    // Then it's the environment's, with no second try of the Healer
    assert_eq!(healed.state(), HealState::EnvironmentIssue);
    assert_eq!(heals.proposal(&healed.session).await, None);
    assert!(lock(&heals.script.retries).is_empty());
}

#[tokio::test]
async fn a_proposal_that_cant_be_stored_fails_the_session() {
    // Given a proposal file already there: the store writes one once
    let (heals, request) = failed().await;
    heals.script.repairs_with("new");
    *lock(&heals.script.blocks_proposal_in) = Some(heals.sessions_folder());

    // When it's healed
    let healed = heals.healed(request).await;

    // Then the session fails
    assert_eq!(healed.state(), HealState::Failed);
    assert_eq!(healed.error(), Some(Code::InvalidArguments));
    let summary = heals.summary(&healed.session).await;
    assert_eq!(summary.state, HealState::Failed);
}

#[tokio::test]
async fn a_kept_driver_serves_the_heal_after_the_run() {
    // Given a run that kept its driver
    let heals = renamed().await;
    let mut keeping = on_sim_1();
    keeping.keeps_driver = KeepsDriver::InProcess;
    let mut request = heals.run(&["a.open"], keeping).await.remove(0);
    request.device = on_sim_1().device;
    request.keeps_driver = KeepsDriver::InProcess;
    heals.app.show(&["old"]);

    // When it's healed
    heals.healed(request).await;

    // Then the same driver serves it
    let log = heals.platform.log();
    assert_eq!(heals.calls("startDriver"), 1, "{log:?}");
    assert!(log.iter().any(|c| c == "reuseDriver"), "{log:?}");
    heals.engine.shutdown().await;
}

#[tokio::test]
async fn a_heal_that_cant_start_is_refused_and_leaves_no_record() {
    // Given a failure, and a cause the run doesn't have
    let (heals, request) = failed().await;
    let mut other = request.clone();
    other.cause.step = "s9".into();

    // When an unknown run, an unknown cause and a since changed flow are asked for
    let run = heals
        .engine
        .heal_requests(&heals.project, &RunId::new())
        .await;
    let unknown = heals.engine.start_heal(&heals.project, other).await;
    let file = heals.project.root.join(".crampet/flows/a.open.flow.yaml");
    fs::write(file, tapping("a.open", &["older"])).unwrap();
    let changed = heals.engine.start_heal(&heals.project, request).await;

    // Then each is refused
    assert_eq!(run.unwrap_err().code, Code::InvalidArguments);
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

    // Given a sessions folder nothing can be written in
    let (heals, request) = failed().await;
    let sessions = heals.sessions_folder();
    let mode = |mode| fs::set_permissions(&sessions, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    // Root writes anywhere.
    let writable = fs::create_dir(sessions.join("probe")).is_ok();

    // When a heal starts
    let started = heals.engine.start_heal(&heals.project, request).await;
    mode(0o755);

    // Then it's refused and not recorded
    if !writable {
        assert_eq!(started.unwrap_err().code, Code::StorageFailed);
        assert_eq!(heals.recorded().await, 0);
    }
}

#[tokio::test]
async fn a_secret_is_in_neither_the_log_nor_what_the_agents_read() {
    // Given a screen that shows a secret, and agents that repeat it
    let env = "API_HOST=localhost\nSECRET_PIN=hunter2\n";
    let (heals, request) = failed_in_staging(&["hunter2"], env).await;
    let drift = FailureClass::Drift;
    heals.script.triage(drift, 0.9, "It shows hunter2");
    heals.script.heal(Heal::Unreachable("Typed hunter2"));

    // When it's healed
    let healed = heals.healed(request).await;

    // Then neither the evidence nor the log has it
    let folder = heals.engine.evidence(&healed.session).await.unwrap();
    let mut snapshots = 0;
    for file in &folder.files {
        if file.path.contains(".snapshot.") {
            snapshots += 1;
            assert!(!fs::read_to_string(&file.file).unwrap().contains("hunter2"));
        }
    }
    assert!(snapshots > 0);
    for entry in &healed.entries {
        assert!(!format!("{:?}", entry.event).contains("hunter2"));
    }

    // Then the agents are given the variables and not the secret
    let requests = lock(&heals.script.requests);
    assert!(!format!("{:?}", requests[0]).contains("hunter2"));
    let variables = lock(&heals.script.variables);
    assert_eq!(variables["API_HOST"], "localhost");
    assert!(!variables.values().any(|value| value == "hunter2"));
}

#[tokio::test]
async fn a_repair_that_would_write_a_secret_into_a_flow_needs_a_person() {
    // Given a Healer that selects by a secret's value
    let (heals, request) = failed_in_staging(&["new"], "SECRET_PIN=hunter2\n").await;
    heals.script.repairs_with("hunter2");

    // When it's healed
    let healed = heals.healed(request).await;

    // Then nothing is proposed
    assert_eq!(healed.state(), HealState::NeedsHuman);
    assert_eq!(heals.proposal(&healed.session).await, None);
}

#[tokio::test]
async fn a_run_starts_heals_on_its_own_unless_the_projects_mode_is_off() {
    // Given a failed run, and another after the project turned healing off
    let heals = renamed().await;
    let on = heals.failure(&["a.open"]).await.run;
    let config = heals.project.root.join(".crampet/crampet.yaml");
    let yaml = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("{yaml}healing:\n  mode: \"off\"\n")).unwrap();
    let off = heals.failure(&["a.open"]).await.run;

    // When / Then only the first asks for a heal
    for (run, expected) in [(on, 1), (off, 0)] {
        let requests = heals.engine.automatic_heal_requests(&heals.project, &run);
        assert_eq!(requests.await.unwrap().len(), expected);
    }
}

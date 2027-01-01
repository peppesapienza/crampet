//! A project's heals after their sessions: listing and reading them, and accepting or rejecting
//! a proposal. Recorded in the store, as on a live platform.

mod support;

#[path = "support/heal.rs"]
mod heal;

use std::fs;

use crampet_engine::session_event::{HealState, SessionEvent};
use crampet_engine::{Engine, ProposalStatus};
use crampet_healing::{HealRecord, HealRepository, session::State};
use crampet_persistence::{SessionLock, SessionStore, SqliteHealRepository};
use crampet_primitives::SessionId;
use crampet_primitives::error::Code;
use heal::{Heal, Heals, tapping};
use support::collect;

/// One flow, `a.open`, that taps `old`, in an app that has renamed it to `new`.
async fn renamed() -> Heals {
    let heals = Heals::new(&[("a.open", tapping("a.open", &["old"]))], &["new"]).await;
    heals.record_on_disk();
    heals
}

/// Heals the failure of `a.open` into a pending proposal.
async fn proposed(heals: &Heals) -> SessionId {
    let request = heals.failure(&["a.open"]).await;
    heals.script.drift();
    heals.script.heal(Heal::Tap("new"));
    let healed = heals.healed(request).await;
    assert_eq!(healed.state(), HealState::Proposed);
    healed.session
}

/// Two flow files to repair: `b.account` calls `a.sign-in`, and both tap a renamed button.
async fn two_files() -> (Heals, SessionId) {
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
    heals.record_on_disk();
    let request = heals.failure(&["b.account"]).await;
    heals.script.drift();
    heals.script.heal(Heal::Tap("signin.new"));
    heals.script.drift();
    heals.script.heal(Heal::Tap("account.new"));
    let session = heals.healed(request).await.session;
    (heals, session)
}

/// Another engine on the same store, as a second process or a restart has.
fn another_engine(heals: &Heals) -> Engine {
    Engine::with_adapters(
        heals.engine.configuration().clone(),
        heals.platform.adapters(),
    )
}

async fn status(heals: &Heals, id: &SessionId) -> Option<ProposalStatus> {
    let detail = heals.engine.heal(&heals.project, id).await.unwrap();
    detail.summary.proposal
}

#[tokio::test]
async fn a_proposal_is_listed_and_read_after_a_restart() {
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let engine = another_engine(&heals);

    let listed = engine.heals(&heals.project).await.unwrap();
    let detail = engine.heal(&heals.project, &id).await.unwrap();
    let entries = collect(engine.events(&id, 1).await).await;

    assert_eq!(listed, std::slice::from_ref(&detail.summary));
    assert_eq!(detail.summary.id, id);
    assert_eq!(detail.summary.state, HealState::Proposed);
    assert_eq!(detail.summary.proposal, Some(ProposalStatus::Pending));
    assert_eq!(detail.proposal.unwrap().verification_runs, 3);
    assert!(matches!(
        entries.last().map(|entry| &entry.event),
        Some(SessionEvent::HealStateChanged { .. })
    ));
}

#[tokio::test]
async fn accepting_writes_each_patched_flow_in_canonical_form_once() {
    let (heals, id) = two_files().await;

    heals.engine.accept_heal(&heals.project, &id).await.unwrap();

    let detail = heals.engine.heal(&heals.project, &id).await.unwrap();
    assert_eq!(detail.summary.proposal, Some(ProposalStatus::Accepted));
    for repair in detail.proposal.unwrap().repairs.iter() {
        assert_eq!(
            heals.flow_file(repair.flow_id().as_str()),
            repair.patch.patched.yaml()
        );
    }
    let again = heals.engine.accept_heal(&heals.project, &id).await;
    let rejected = heals.engine.reject_heal(&heals.project, &id).await;
    assert_eq!(again.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(rejected.unwrap_err().code, Code::InvalidArguments);
}

#[tokio::test]
async fn rejecting_leaves_the_files_and_the_proposal_cant_be_accepted() {
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let before = heals.flow_file("a.open");

    heals.engine.reject_heal(&heals.project, &id).await.unwrap();
    let accepted = heals.engine.accept_heal(&heals.project, &id).await;

    assert_eq!(accepted.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(heals.flow_file("a.open"), before);
    assert_eq!(status(&heals, &id).await, Some(ProposalStatus::Rejected));
}

#[tokio::test]
async fn a_proposal_of_a_changed_flow_is_superseded_and_cant_be_accepted() {
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let edited = tapping("a.open", &["older"]);
    fs::write(
        heals.project.root.join(".crampet/flows/a.open.flow.yaml"),
        &edited,
    )
    .unwrap();

    let accepted = heals.engine.accept_heal(&heals.project, &id).await;

    assert_eq!(accepted.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(heals.flow_file("a.open"), edited);
    assert_eq!(status(&heals, &id).await, Some(ProposalStatus::Superseded));
    let listed = heals.engine.heals(&heals.project).await.unwrap();
    assert_eq!(listed[0].proposal, Some(ProposalStatus::Superseded));
}

#[tokio::test]
async fn a_second_file_that_cant_be_written_puts_the_first_back() {
    let (heals, id) = two_files().await;
    let before = (heals.flow_file("a.sign-in"), heals.flow_file("b.account"));
    // A folder where the second file's temporary would be: it can't be written, on any OS.
    let blocker = heals.project.root.join(format!(
        ".crampet/flows/.b.account.flow.yaml.{}.tmp",
        std::process::id()
    ));
    fs::create_dir(&blocker).unwrap();

    let accepted = heals.engine.accept_heal(&heals.project, &id).await;

    assert!(accepted.unwrap_err().message.contains("b.account"));
    assert_eq!(
        (heals.flow_file("a.sign-in"), heals.flow_file("b.account")),
        before
    );
    assert_eq!(status(&heals, &id).await, Some(ProposalStatus::Pending));
    fs::remove_dir(blocker).unwrap();
    heals.engine.accept_heal(&heals.project, &id).await.unwrap();
}

#[tokio::test]
async fn of_two_processes_accepting_at_once_one_wins_and_the_other_is_told() {
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let other = another_engine(&heals);

    let (first, second) = tokio::join!(
        heals.engine.accept_heal(&heals.project, &id),
        other.accept_heal(&heals.project, &id)
    );

    assert_ne!(first.is_ok(), second.is_ok(), "{first:?} {second:?}");
    assert_eq!(status(&heals, &id).await, Some(ProposalStatus::Accepted));
    assert!(heals.flow_file("a.open").contains("id: \"new\""));
}

#[tokio::test]
async fn a_heal_whose_folder_is_gone_is_listed_and_reading_it_says_so() {
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let folder =
        SessionStore::new(&heals.engine.configuration().store).folder(&id, heals.project.id());
    fs::remove_dir_all(folder.path()).unwrap();

    let listed = heals.engine.heals(&heals.project).await.unwrap();
    let read = heals.engine.heal(&heals.project, &id).await;

    assert_eq!(listed[0].id, id);
    assert_eq!(listed[0].proposal, None);
    let error = read.unwrap_err();
    assert_eq!(error.code, Code::StorageFailed);
    assert!(error.message.contains("is gone"), "{}", error.message);
}

#[tokio::test]
async fn a_heal_whose_process_died_reads_as_abandoned() {
    let heals = renamed().await;
    let done = proposed(&heals).await;
    let store = &heals.engine.configuration().store;
    let repository =
        SqliteHealRepository::new(heals.engine.index().unwrap(), SessionStore::new(store));
    let record = HealRecord {
        id: SessionId::new(),
        state: State::Healing,
        ..repository.heal(&done).await.unwrap().unwrap()
    };
    repository.insert(&record).await.unwrap();
    let folder = SessionStore::new(store).folder(&record.id, &record.project_id);
    // Taken and let go, as the OS does for a process that died.
    drop(SessionLock::take(&folder.lock()).unwrap());

    let detail = heals.engine.heal(&heals.project, &record.id).await.unwrap();

    assert!(detail.summary.is_abandoned);
    assert_eq!(detail.summary.state, HealState::Healing);
    assert_eq!(detail.summary.proposal, None);
    let accepted = heals.engine.accept_heal(&heals.project, &record.id).await;
    assert_eq!(accepted.unwrap_err().code, Code::InvalidArguments);
}

#[tokio::test]
async fn a_secret_in_a_reason_is_not_in_the_proposal_file() {
    let heals = Heals::configured(
        &[("a.open", tapping("a.open", &["old"]))],
        &["new"],
        Some("SECRET_TEST_USER_PASSWORD=hunter2-secret\n"),
    )
    .await;
    heals.record_on_disk();
    let mut request = heals.failure(&["a.open"]).await;
    request.environment = Some("staging".to_owned());
    "It typed hunter2-secret".clone_into(
        &mut heals
            .script
            .reason
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    heals.script.triage(
        crampet_healing::FailureClass::Drift,
        0.9,
        "Saw hunter2-secret",
    );
    heals.script.heal(Heal::Tap("new"));

    let id = heals.healed(request).await.session;

    let folder =
        SessionStore::new(&heals.engine.configuration().store).folder(&id, heals.project.id());
    let proposal = fs::read_to_string(folder.proposal()).unwrap();
    assert!(!proposal.contains("hunter2-secret"), "{proposal}");
    assert!(
        proposal.contains("SECRET") || proposal.contains("secrets."),
        "{proposal}"
    );
}

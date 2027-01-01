//! A project's heals after their sessions: listing and reading them, and accepting or rejecting
//! a proposal. Recorded in the store, as on a live platform.

use crate::support;

use crate::heal;

use std::fs;

use crampet_engine::session_event::{HealState, SessionEvent};
use crampet_engine::{Engine, ProposalStatus};
use crampet_healing::{FailureClass, HealRecord, HealRepository, session::State};
use crampet_persistence::{SessionLock, SessionStore, SqliteHealRepository};
use crampet_primitives::SessionId;
use crampet_primitives::error::Code;
use heal::{Heal, Heals, lock, tapping};
use support::collect;

/// One flow, `a.open`, that taps `old`, in an app that has renamed it to `new`.
async fn renamed() -> Heals {
    Heals::new(&[("a.open", tapping("a.open", &["old"]))], &["new"]).await
}

/// Heals the failure of `a.open` into a pending proposal.
async fn proposed(heals: &Heals) -> SessionId {
    let request = heals.failure(&["a.open"]).await;
    heals.script.repairs_with("new");
    let healed = heals.healed(request).await;
    assert_eq!(healed.state(), HealState::Proposed);
    healed.session
}

/// A proposal that repairs two flow files.
async fn two_files() -> (Heals, SessionId) {
    let heals = Heals::two_files().await;
    let request = heals.failure(&["b.account"]).await;
    heals.script.repairs_with("signin.new");
    heals.script.repairs_with("account.new");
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
    // Given a proposal, and an engine started after it
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let engine = another_engine(&heals);

    // When it lists, reads and follows the heal
    let listed = engine.heals(&heals.project).await.unwrap();
    let detail = engine.heal(&heals.project, &id).await.unwrap();
    let entries = collect(engine.events(&id, 1).await).await;

    // Then the proposal is pending and the log ends with its state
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
    // Given a proposal over two files
    let (heals, id) = two_files().await;

    // When it's accepted
    heals.engine.accept_heal(&heals.project, &id).await.unwrap();

    // Then each file is the patched flow
    let detail = heals.engine.heal(&heals.project, &id).await.unwrap();
    assert_eq!(detail.summary.proposal, Some(ProposalStatus::Accepted));
    for repair in detail.proposal.unwrap().repairs.iter() {
        assert_eq!(
            heals.flow_file(repair.flow_id().as_str()),
            repair.patch.patched.yaml()
        );
    }
    // Then it can't be decided again
    let again = heals.engine.accept_heal(&heals.project, &id).await;
    let rejected = heals.engine.reject_heal(&heals.project, &id).await;
    assert_eq!(again.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(rejected.unwrap_err().code, Code::InvalidArguments);
}

#[tokio::test]
async fn rejecting_leaves_the_files_and_the_proposal_cant_be_accepted() {
    // Given a proposal
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let before = heals.flow_file("a.open");

    // When it's rejected, then accepted
    heals.engine.reject_heal(&heals.project, &id).await.unwrap();
    let accepted = heals.engine.accept_heal(&heals.project, &id).await;

    // Then it's refused and the file untouched
    assert_eq!(accepted.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(heals.flow_file("a.open"), before);
    assert_eq!(status(&heals, &id).await, Some(ProposalStatus::Rejected));
}

#[tokio::test]
async fn a_proposal_of_a_changed_flow_is_superseded_and_cant_be_accepted() {
    // Given a proposal of a flow edited since
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let edited = tapping("a.open", &["older"]);
    let file = heals.project.root.join(".crampet/flows/a.open.flow.yaml");
    fs::write(file, &edited).unwrap();

    // When it's accepted
    let accepted = heals.engine.accept_heal(&heals.project, &id).await;

    // Then it's refused as superseded, and the edit kept
    assert_eq!(accepted.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(heals.flow_file("a.open"), edited);
    assert_eq!(status(&heals, &id).await, Some(ProposalStatus::Superseded));
    let listed = heals.engine.heals(&heals.project).await.unwrap();
    assert_eq!(listed[0].proposal, Some(ProposalStatus::Superseded));
}

#[tokio::test]
async fn a_second_file_that_cant_be_written_puts_the_first_back() {
    // Given a second file that can't be written
    let (heals, id) = two_files().await;
    let before = (heals.flow_file("a.sign-in"), heals.flow_file("b.account"));
    // A folder where the second file's temporary would be: it can't be written, on any OS.
    let blocker = heals.project.root.join(format!(
        ".crampet/flows/.b.account.flow.yaml.{}.tmp",
        std::process::id()
    ));
    fs::create_dir(&blocker).unwrap();

    // When the proposal is accepted
    let accepted = heals.engine.accept_heal(&heals.project, &id).await;

    // Then neither file changed and it can be accepted once the way is clear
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
    // Given two engines on one proposal
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let other = another_engine(&heals);

    // When both accept at once
    let (first, second) = tokio::join!(
        heals.engine.accept_heal(&heals.project, &id),
        other.accept_heal(&heals.project, &id)
    );

    // Then one wins
    assert_ne!(first.is_ok(), second.is_ok(), "{first:?} {second:?}");
    assert_eq!(status(&heals, &id).await, Some(ProposalStatus::Accepted));
    assert!(heals.flow_file("a.open").contains("id: \"new\""));
}

#[tokio::test]
async fn a_heal_whose_folder_is_gone_is_listed_and_reading_it_says_so() {
    // Given a proposal whose folder was deleted
    let heals = renamed().await;
    let id = proposed(&heals).await;
    let folder =
        SessionStore::new(&heals.engine.configuration().store).folder(&id, heals.project.id());
    fs::remove_dir_all(folder.path()).unwrap();

    // When the heal is listed and read
    let listed = heals.engine.heals(&heals.project).await.unwrap();
    let read = heals.engine.heal(&heals.project, &id).await;

    // Then it's listed without a proposal, and reading says why
    assert_eq!(listed[0].id, id);
    assert_eq!(listed[0].proposal, None);
    let error = read.unwrap_err();
    assert_eq!(error.code, Code::StorageFailed);
    assert!(error.message.contains("is gone"), "{}", error.message);
}

#[tokio::test]
async fn a_heal_whose_process_died_reads_as_abandoned() {
    // Given a heal still healing whose lock nobody holds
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

    // When it's read
    let detail = heals.engine.heal(&heals.project, &record.id).await.unwrap();

    // Then it's abandoned, with nothing to accept
    assert!(detail.summary.is_abandoned);
    assert_eq!(detail.summary.state, HealState::Healing);
    assert_eq!(detail.summary.proposal, None);
    let accepted = heals.engine.accept_heal(&heals.project, &record.id).await;
    assert_eq!(accepted.unwrap_err().code, Code::InvalidArguments);
}

#[tokio::test]
async fn a_secret_in_a_reason_is_not_in_the_proposal_file() {
    // Given agents that repeat a secret in their reasons
    let heals = Heals::configured(
        &[("a.open", tapping("a.open", &["old"]))],
        &["new"],
        Some("SECRET_TEST_USER_PASSWORD=hunter2-secret\n"),
    )
    .await;
    let mut request = heals.failure(&["a.open"]).await;
    request.environment = Some("staging".to_owned());
    "It typed hunter2-secret".clone_into(&mut lock(&heals.script.reason));
    let drift = FailureClass::Drift;
    heals.script.triage(drift, 0.9, "Saw hunter2-secret");
    heals.script.heal(Heal::Tap("new"));

    // When it's healed
    let id = heals.healed(request).await.session;

    // Then the stored proposal names it without its value
    let folder =
        SessionStore::new(&heals.engine.configuration().store).folder(&id, heals.project.id());
    let proposal = fs::read_to_string(folder.proposal()).unwrap();
    assert!(!proposal.contains("hunter2-secret"), "{proposal}");
    assert!(
        proposal.contains("SECRET") || proposal.contains("secrets."),
        "{proposal}"
    );
}

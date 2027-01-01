//! Heals in the index and their files, as another process and a later build read them.

use crate::support;

use std::fs;
use std::path::PathBuf;

use crampet_device::{DeviceLocale, OsVersion};
use crampet_execution::{HealMode, Run, RunRepository, RunSetup, RunStatus, Trigger};
use crampet_flows::{Flow, FlowPatch};
use crampet_healing::session::State;
use crampet_healing::{
    Cause, Decision, FailureClass, HealPatch, HealProposal, HealRecord, HealRepository,
    HealSession, Origin, Repair,
};
use crampet_persistence::{
    IndexStore, SessionStore, SqliteHealRepository, SqliteProjectRepository, SqliteRunRepository,
};
use crampet_primitives::error::Code;
use crampet_primitives::{Platform, ProjectId, RunId, SessionId};
use crampet_projects::ProjectRepository;
use support::{TemporaryFolder, since_1970};

const FLOW: &str = "crampet: 0
id: a.open
name: Open
intent: Open it
steps:
  - id: s1
    intent: Tap it
    tapOn:
      selector: { id: \"old\" }
";

/// A store on disk with a project and one of its runs.
struct Fixture {
    folder: TemporaryFolder,
    run: RunId,
}

impl Fixture {
    async fn new() -> Self {
        Self::on(TemporaryFolder::new()).await
    }

    async fn on(folder: TemporaryFolder) -> Self {
        let index = IndexStore::open(&folder.join("crampet.sqlite")).unwrap();
        SqliteProjectRepository::new(index.clone())
            .record(&project(), &PathBuf::from("/work/app"), since_1970(0.0))
            .await
            .unwrap();
        let run = RunId::new();
        SqliteRunRepository::new(index)
            .insert(&Run {
                id: run,
                project_id: project(),
                session_id: SessionId::new(),
                setup: RunSetup {
                    platform: Platform::Ios,
                    device_name: "iPhone 17".to_owned(),
                    os_name: "iOS".to_owned(),
                    os_version: OsVersion::new(vec![27, 0]),
                    locale: DeviceLocale::standard(),
                    services_off: std::collections::BTreeSet::new(),
                    build: None,
                    revision: None,
                    trigger: Trigger::Cli,
                    environment: None,
                    heal_mode: HealMode::Off,
                },
                started_at: since_1970(100.0),
                status: RunStatus::Running,
                finished_at: None,
            })
            .await
            .unwrap();
        Self { folder, run }
    }

    /// A repository as a process that has just started has it.
    fn repository(&self) -> SqliteHealRepository {
        SqliteHealRepository::new(
            IndexStore::open(&self.folder.join("crampet.sqlite")).unwrap(),
            SessionStore::new(self.folder.path()),
        )
    }

    fn record(&self, started: f64) -> HealRecord {
        HealRecord {
            id: SessionId::new(),
            project_id: project(),
            run_id: self.run,
            flow_id: "a.open".into(),
            started_at: since_1970(started),
            state: State::Reproducing,
            class: None,
            cost_usd: 0.0,
            decision: None,
        }
    }

    /// A heal recorded as ended with a proposal.
    async fn proposed(&self) -> (HealRecord, HealProposal) {
        let repository = self.repository();
        let record = self.record(200.0);
        repository.insert(&record).await.unwrap();
        // The session's, which its log and lock have made by now.
        let folder = SessionStore::new(self.folder.path()).folder(&record.id, &record.project_id);
        fs::create_dir_all(folder.path()).unwrap();
        let proposal = proposal(&record);
        let record = HealRecord {
            state: State::Proposed,
            class: Some(FailureClass::Drift),
            cost_usd: 0.75,
            ..record
        };
        repository.finish(&record, Some(&proposal)).await.unwrap();
        (record, proposal)
    }
}

fn project() -> ProjectId {
    ProjectId::new("p1")
}

fn proposal(record: &HealRecord) -> HealProposal {
    let flow = Flow::parse(FLOW, None).unwrap();
    let patch: FlowPatch = serde_json::from_value(serde_json::json!([{
        "op": "replace",
        "path": "/steps/{id=s1}/tapOn/selector",
        "value": { "id": "new" },
    }]))
    .unwrap();
    let repair = Repair {
        patch: HealPatch::new(patch, &flow, HealPatch::DEFAULT_MAX_OPERATIONS).unwrap(),
        reason: "Renamed".to_owned(),
    };
    let origin = Origin {
        id: record.id,
        project_id: record.project_id.clone(),
        run_id: record.run_id,
        app_id: "com.example.app".to_owned(),
    };
    let cause = Cause {
        flow_id: "a.open".into(),
        step: "s1".into(),
        failed_flow: "a.open".into(),
        also_failing: Vec::new(),
    };
    HealSession::promotion(origin, cause, repair)
        .0
        .proposal(0.75, since_1970(300.0))
        .unwrap()
}

#[tokio::test]
async fn a_finished_heal_and_its_proposal_are_read_by_another_process() {
    // Given a heal finished with a proposal
    let fixture = Fixture::new().await;
    let (record, proposal) = fixture.proposed().await;

    // When another process opens the store
    let reader = fixture.repository();

    // Then it reads both
    assert_eq!(reader.heal(&record.id).await.unwrap(), Some(record.clone()));
    assert_eq!(reader.proposal(&record.id).await.unwrap(), Some(proposal));
}

#[tokio::test]
async fn a_projects_heals_are_listed_newest_first() {
    // Given two heals of a project
    let fixture = Fixture::new().await;
    let repository = fixture.repository();
    let (older, newer) = (fixture.record(200.0), fixture.record(300.0));
    repository.insert(&older).await.unwrap();
    repository.insert(&newer).await.unwrap();

    // When each project's are listed
    let heals = repository.heals(&project()).await.unwrap();
    let others = repository.heals(&ProjectId::new("p2")).await.unwrap();

    // Then they're its own, newest first
    assert_eq!(heals, [newer, older]);
    assert_eq!(others, [] as [HealRecord; 0]);
}

#[tokio::test]
async fn a_proposal_is_written_once() {
    // Given a heal finished with a proposal
    let fixture = Fixture::new().await;
    let (record, proposal) = fixture.proposed().await;

    // When it's finished again
    let again = fixture.repository().finish(&record, Some(&proposal)).await;

    // Then it's refused
    assert_eq!(again.unwrap_err().code, Code::InvalidArguments);
}

#[tokio::test]
async fn a_decision_is_recorded_once_beside_the_proposal() {
    // Given a rejected proposal
    let fixture = Fixture::new().await;
    let (record, _) = fixture.proposed().await;
    let repository = fixture.repository();
    repository
        .decide(&record.id, Decision::Rejected)
        .await
        .unwrap();

    // When it's accepted too
    let again = fixture
        .repository()
        .decide(&record.id, Decision::Accepted)
        .await;

    // Then it's refused, and the first decision stays in the index and on disk
    assert_eq!(again.unwrap_err().code, Code::InvalidArguments);
    let decided = repository.heal(&record.id).await.unwrap().unwrap();
    assert_eq!(decided.decision, Some(Decision::Rejected));
    let folder = SessionStore::new(fixture.folder.path()).folder(&record.id, &record.project_id);
    let file: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.decision()).unwrap()).unwrap();
    assert_eq!(file, serde_json::json!({ "decision": "rejected" }));
}

#[tokio::test]
async fn a_heal_without_a_proposal_cant_be_decided() {
    // Given a heal with no proposal
    let fixture = Fixture::new().await;
    let repository = fixture.repository();
    let record = fixture.record(200.0);
    repository.insert(&record).await.unwrap();

    // When it's accepted
    let decided = repository.decide(&record.id, Decision::Accepted).await;

    // Then it's refused
    assert_eq!(decided.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(repository.proposal(&record.id).await.unwrap(), None);
}

#[tokio::test]
async fn a_proposal_whose_folder_is_gone_is_an_error_and_cant_be_decided() {
    // Given a proposal whose folder was removed
    let fixture = Fixture::new().await;
    let (record, _) = fixture.proposed().await;
    let folder = SessionStore::new(fixture.folder.path()).folder(&record.id, &record.project_id);
    fs::remove_dir_all(folder.path()).unwrap();
    let repository = fixture.repository();

    // When it's read and accepted
    let read = repository.proposal(&record.id).await;
    let decided = repository.decide(&record.id, Decision::Accepted).await;

    // Then both fail, and it stays undecided
    assert_eq!(read.unwrap_err().code, Code::StorageFailed);
    assert_eq!(decided.unwrap_err().code, Code::StorageFailed);
    let kept = repository.heal(&record.id).await.unwrap().unwrap();
    assert_eq!(kept.decision, None);
}

#[tokio::test]
async fn an_index_from_before_heals_opens_gets_the_table_and_keeps_its_runs() {
    // Given the golden index, made before heals
    let folder = TemporaryFolder::new();
    let golden =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/swift-index/crampet.sqlite");
    fs::copy(golden, folder.join("crampet.sqlite")).unwrap();
    let count = |table: &str| {
        rusqlite::Connection::open(folder.join("crampet.sqlite"))
            .unwrap()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get::<_, i64>(0)
            })
    };
    let before = count("runs").unwrap();
    assert!(count("heals").is_err());

    // When this build opens it
    IndexStore::open(&folder.join("crampet.sqlite")).unwrap();

    // Then it has the heals table and the same runs
    assert!(before > 0);
    assert_eq!(count("runs").unwrap(), before);
    assert_eq!(count("heals").unwrap(), 0);
}

//! The Heal Inbox's model: its list, a heal's page, the decisions and the heals a run starts.

mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use async_trait::async_trait;
use crampet_device::{DeviceId, Snapshot};
use crampet_engine::session_event::{HealState, SessionEntry, SessionEvent};
use crampet_engine::{
    Cause, Engine, EvidenceFile, HealDetail, HealRequest, HealSummary, KeepsDriver,
    LastGreenEvidence, ProposalStatus, SessionEvidence,
};
use crampet_execution::StepPath;
use crampet_flows::StepId;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, RunId, SessionId};
use crampet_projects::Project;
use crampet_workspace::evidence::EvidenceReading;
use crampet_workspace::heals::{
    HealGroup, HealViewState, Healing, HealsModel, Pictures, RepairView,
};
use crampet_workspace::sessions::{SessionEntries, SessionEvents, SessionReplay};

const FLOW: &str = "auth.sign-in-open-settings";

fn summary(state: HealState, proposal: Option<ProposalStatus>) -> HealSummary {
    HealSummary {
        id: SessionId::new(),
        run: RunId::new(),
        flow: FlowId::new(FLOW),
        started_at: SystemTime::UNIX_EPOCH,
        state,
        is_abandoned: false,
        class: None,
        cost_usd: 0.0,
        proposal,
    }
}

#[derive(Debug, Default)]
struct Fake {
    heals: Mutex<Vec<HealSummary>>,
    decided: Mutex<Vec<(SessionId, bool)>>,
    refusal: Option<CrampetError>,
    /// The causes a run has to heal.
    causes: usize,
    /// Fails the first cause only.
    start_failure: Option<CrampetError>,
    promoted: Mutex<Vec<RunId>>,
    attempts: Mutex<usize>,
    started: Mutex<Vec<HealRequest>>,
    /// The run's log, for the heals after it.
    run_log: Vec<SessionEntry>,
}

#[async_trait]
impl Healing for Fake {
    async fn heals(&self, _: &Project) -> Result<Vec<HealSummary>, CrampetError> {
        Ok(self.heals.lock().unwrap().clone())
    }

    async fn heal(&self, _: &Project, id: &SessionId) -> Result<HealDetail, CrampetError> {
        let heals = self.heals.lock().unwrap();
        let summary = heals.iter().find(|h| h.id == *id).unwrap().clone();
        Ok(HealDetail {
            summary,
            proposal: None,
        })
    }

    async fn accept_heal(&self, _: &Project, id: &SessionId) -> Result<(), CrampetError> {
        self.decided.lock().unwrap().push((*id, true));
        self.refusal.clone().map_or(Ok(()), Err)
    }

    async fn reject_heal(&self, _: &Project, id: &SessionId) -> Result<(), CrampetError> {
        self.decided.lock().unwrap().push((*id, false));
        self.refusal.clone().map_or(Ok(()), Err)
    }

    async fn promote_fallbacks(&self, _: &Project, run: &RunId) {
        self.promoted.lock().unwrap().push(*run);
    }

    async fn heal_requests(
        &self,
        _: &Project,
        run: &RunId,
    ) -> Result<Vec<HealRequest>, CrampetError> {
        let request = HealRequest {
            run: *run,
            cause: Cause {
                flow_id: FlowId::new(FLOW),
                step: StepId::from("s4"),
                failed_flow: FlowId::new(FLOW),
                also_failing: Vec::new(),
            },
            environment: None,
            variables: std::collections::BTreeMap::new(),
            locale: None,
            device: None,
            keeps_driver: KeepsDriver::No,
        };
        Ok(vec![request; self.causes])
    }

    async fn start_heal(
        &self,
        _: &Project,
        request: HealRequest,
    ) -> Result<SessionId, CrampetError> {
        let mut attempts = self.attempts.lock().unwrap();
        *attempts += 1;
        if let Some(error) = &self.start_failure
            && *attempts == 1
        {
            return Err(error.clone());
        }
        self.started.lock().unwrap().push(request);
        Ok(SessionId::new())
    }
}

#[async_trait]
impl SessionEvents for Fake {
    async fn events(&self, _: &SessionId, _: u64) -> SessionEntries {
        SessionEntries::of(self.run_log.clone())
    }
}

#[async_trait]
impl EvidenceReading for Fake {
    async fn evidence(&self, _: &SessionId) -> Result<SessionEvidence, CrampetError> {
        Ok(SessionEvidence { files: Vec::new() })
    }

    async fn snapshot(&self, _: &Path) -> Result<Snapshot, CrampetError> {
        unreachable!("the inbox reads no snapshot")
    }

    async fn last_green_evidence(
        &self,
        _: &FlowId,
        _: &StepPath,
        _: &SessionId,
    ) -> Result<Option<LastGreenEvidence>, CrampetError> {
        unreachable!("the inbox compares nothing")
    }
}

async fn opened(fake: Fake) -> (HealsModel, Arc<Fake>) {
    let fake = Arc::new(fake);
    let mut model = HealsModel::new(fake.clone(), fake.clone(), fake.clone());
    let project = support::project_at(PathBuf::from("/project"), &[], None);
    model.begin_open(project).run(&mut model).await;
    (model, fake)
}

fn run_log() -> Vec<SessionEntry> {
    let folder = SessionReplay::fixture_folder("failed-step");
    Engine::recorded_events(&folder, 1).unwrap()
}

#[tokio::test]
async fn the_sidebar_counts_the_proposals_that_can_be_accepted() {
    let heals = vec![
        summary(HealState::Proposed, Some(ProposalStatus::Pending)),
        summary(HealState::Proposed, Some(ProposalStatus::Superseded)),
        summary(HealState::Proposed, Some(ProposalStatus::Accepted)),
        summary(HealState::Verifying, None),
        summary(HealState::NeedsHuman, None),
    ];
    let groups: Vec<HealGroup> = heals.iter().map(HealGroup::of).collect();
    assert_eq!(
        groups,
        [
            HealGroup::ToReview,
            HealGroup::Past,
            HealGroup::Past,
            HealGroup::Working,
            HealGroup::Past,
        ]
    );
    let (model, _) = opened(Fake {
        heals: Mutex::new(heals),
        ..Fake::default()
    })
    .await;
    assert_eq!(model.pending_count(), 1);
    assert!(model.is_working());
}

#[tokio::test]
async fn a_refused_accept_says_why_and_reads_the_list_again() {
    let heal = summary(HealState::Proposed, Some(ProposalStatus::Pending));
    let id = heal.id;
    let (mut model, fake) = opened(Fake {
        heals: Mutex::new(vec![heal]),
        refusal: Some(CrampetError::new(
            Code::InvalidArguments,
            "already accepted",
        )),
        ..Fake::default()
    })
    .await;
    fake.heals.lock().unwrap()[0].proposal = Some(ProposalStatus::Accepted);

    model.begin_accept(id).run(&mut model).await;

    assert_eq!(fake.decided.lock().unwrap().as_slice(), [(id, true)]);
    assert_eq!(model.decision_failure.unwrap().message, "already accepted");
    assert_eq!(model.heals[0].proposal, Some(ProposalStatus::Accepted));
}

#[tokio::test]
async fn a_rejected_proposal_leaves_the_list_as_engine_has_it() {
    let heal = summary(HealState::Proposed, Some(ProposalStatus::Pending));
    let id = heal.id;
    let (mut model, fake) = opened(Fake {
        heals: Mutex::new(vec![heal]),
        ..Fake::default()
    })
    .await;

    model.begin_reject(id).run(&mut model).await;

    assert_eq!(fake.decided.lock().unwrap().as_slice(), [(id, false)]);
    assert!(model.decision_failure.is_none());
    assert!(!model.is_deciding());
}

#[tokio::test]
async fn the_page_is_read_when_it_is_shown_and_dropped_when_left() {
    let heal = summary(HealState::NeedsHuman, None);
    let id = heal.id;
    let (mut model, _) = opened(Fake {
        heals: Mutex::new(vec![heal]),
        ..Fake::default()
    })
    .await;

    model.show(Some(id));
    model.begin_load_page().run(&mut model).await;

    let detail = model.page().unwrap().detail.as_ref().unwrap();
    assert_eq!(detail.as_ref().unwrap().summary.id, id);
    model.show(None);
    assert!(model.page().is_none());
}

#[tokio::test]
async fn a_failed_run_starts_a_heal_per_cause_on_its_device() {
    let (mut model, fake) = opened(Fake {
        causes: 2,
        run_log: run_log(),
        ..Fake::default()
    })
    .await;
    let device = Some(DeviceId::from("sim-1"));

    model
        .begin_after_run(SessionId::new(), device.clone())
        .run(&mut model)
        .await;

    let started = fake.started.lock().unwrap();
    assert_eq!(started.len(), 2);
    assert!(started.iter().all(|request| request.device == device));
    assert!(model.skipped.is_none());
}

#[tokio::test]
async fn a_heal_that_cannot_start_says_why_and_the_rest_are_tried() {
    let (mut model, fake) = opened(Fake {
        causes: 2,
        run_log: run_log(),
        start_failure: Some(CrampetError::new(
            Code::AgentBackendUnavailable,
            "`claude` isn't installed",
        )),
        ..Fake::default()
    })
    .await;

    model
        .begin_after_run(SessionId::new(), None)
        .run(&mut model)
        .await;

    assert_eq!(model.skipped.unwrap().code, Code::AgentBackendUnavailable);
    assert_eq!(fake.started.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_run_with_nothing_to_heal_still_proposes_its_fallbacks() {
    let (mut model, fake) = opened(Fake {
        run_log: run_log(),
        ..Fake::default()
    })
    .await;

    model
        .begin_after_run(SessionId::new(), None)
        .run(&mut model)
        .await;

    assert_eq!(fake.promoted.lock().unwrap().len(), 1);
    assert_eq!(fake.started.lock().unwrap().len(), 0);
}

fn folded(name: &str) -> HealViewState {
    let mut state = HealViewState::default();
    for entry in Engine::recorded_events(&SessionReplay::fixture_folder(name), 1).unwrap() {
        state.apply(&entry);
    }
    state
}

#[test]
fn the_log_says_what_was_verified_and_why_a_heal_needs_a_person() {
    let healed = folded("healed-step");
    assert_eq!(healed.state, HealState::Proposed);
    assert_eq!(healed.verified_runs, Some(3));
    assert_eq!(healed.runs.len(), 4);
    assert_eq!(healed.cause.unwrap().step, "s4");

    let stuck = folded("heal-needs-human");
    assert!(stuck.is_over());
    assert!(stuck.why.unwrap().contains("(0.45)"));
    assert!((stuck.triage.unwrap().confidence - 0.45).abs() < f64::EPSILON);
}

#[test]
fn a_log_without_an_end_is_abandoned() {
    let mut state = folded("healed-step");
    state.apply(&SessionEvent::abandoned(99, SystemTime::UNIX_EPOCH));
    assert!(state.is_abandoned);
    assert!(matches!(state.state, HealState::Proposed));
}

#[test]
fn a_repair_shows_its_diff_and_what_it_changes() {
    let proposal =
        Engine::recorded_proposal(&SessionReplay::fixture_folder("healed-step")).unwrap();

    let repairs = RepairView::of(&proposal);

    assert_eq!(repairs.len(), 1);
    assert_eq!(repairs[0].changes, ["selector"]);
    assert_eq!(repairs[0].operations, 1);
    assert!(!repairs[0].diff.is_empty());
}

#[test]
fn the_pictures_are_where_it_stopped_and_the_last_runs_steps_and_say_what_is_gone() {
    let state = folded("healed-step");
    let file = |path: String| EvidenceFile {
        file: PathBuf::from(&path),
        path,
        bytes: 0,
    };
    let files = [
        file(format!("{FLOW}/divergence.png")),
        file(format!("{FLOW}@4/001-s1.png")),
    ];

    let pictures = Pictures::of(&state, &files);

    assert!(pictures.before.unwrap().file.is_some());
    assert_eq!(pictures.steps.len(), 6);
    assert!(pictures.steps[0].file.is_some());
    let after = pictures.after.unwrap();
    assert_eq!((after.step.as_str(), after.file), ("s4", None));
}

//! `crampet heal`, and the healing `crampet run` does after a run with failures: Engine says what
//! to heal, heals it and decides what `auto` applies; here it's started, printed and turned into
//! an exit code.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crampet_device::DeviceId;
use crampet_engine::session_event::HealState;
use crampet_engine::{Engine, HealHandle, HealRequest, KeepsDriver};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Listed, RunId, SessionId};
use crampet_projects::Project;

use super::{VariableAssignment, engine, project_folder, variable_values};
use crate::heal_report::HealReport;
use crate::help::UsageError;
use crate::interrupt::Interrupt;
use crate::output::report_error;
use crate::parse::Parsed;
use crate::spec::Spec;

/// The exit code of a checkout with applied repairs to commit, every failed flow seen passing with
/// one (docs/07-healing.md, Heal policy).
const APPLIED: u8 = 3;

/// The heals of one run's failures, as far as they got.
#[derive(Debug, Default)]
pub struct Healed {
    /// How each session that started ended.
    pub ended: Vec<Ended>,
    /// Why no agent could be used, which stops the rest.
    pub no_agent: Option<CrampetError>,
    /// A session couldn't start.
    pub unstarted: bool,
    pub interrupted: bool,
}

/// A heal session that has ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub id: SessionId,
    pub state: HealState,
    /// Its cause failed other flows too, which the repair wasn't verified with (ADR-0021).
    pub has_unverified_flows: bool,
}

/// Heals each request in turn, printing each one's progress and outcome.
pub(super) async fn heal_each(
    engine: &Engine,
    project: &Project,
    requests: Vec<HealRequest>,
    interrupt: &mut Interrupt,
) -> Healed {
    let mut healed = Healed::default();
    for request in requests {
        if interrupt.is_pressed() {
            break;
        }
        let handle = match engine.start_heal(project, request).await {
            Ok(handle) => handle,
            Err(error) if error.code == Code::AgentBackendUnavailable => {
                healed.no_agent = Some(error);
                break;
            }
            Err(error) => {
                report_error(&error);
                healed.unstarted = true;
                continue;
            }
        };
        let report = follow(engine, &handle, interrupt).await;
        if let Some(error) = report
            .error()
            .filter(|error| error.code == Code::AgentBackendUnavailable)
        {
            healed.no_agent = Some(error.clone());
        }
        let cost = match engine.heal(project, &handle.session).await {
            Ok(detail) => detail.summary.cost_usd,
            Err(error) => {
                report_error(&error);
                0.0
            }
        };
        for line in report.outcome(&handle.session, cost, handle.folder.path()) {
            println!("{line}");
        }
        let state = report.state().unwrap_or(HealState::Failed);
        healed.ended.push(Ended {
            id: handle.session,
            state,
            has_unverified_flows: !report.also_failing().is_empty(),
        });
        if healed.no_agent.is_some() {
            break;
        }
    }
    healed.interrupted = interrupt.is_pressed();
    healed
}

/// Prints the session's events to its end; a Ctrl-C cancels it.
async fn follow(engine: &Engine, handle: &HealHandle, interrupt: &mut Interrupt) -> HealReport {
    let mut stream = engine.events(&handle.session, 1).await;
    let mut report = HealReport::default();
    let mut cancelling = false;
    loop {
        tokio::select! {
            entry = stream.next() => match entry {
                Some(Ok(entry)) => {
                    for line in report.record(&entry) {
                        println!("{line}");
                    }
                }
                Some(Err(error)) => {
                    report_error(&error);
                    return report;
                }
                None => return report,
            },
            () = interrupt.pressed(), if !cancelling => {
                cancelling = true;
                let engine = engine.clone();
                let session = handle.session;
                // Beside the events, which are still read to the session's end.
                tokio::spawn(async move { engine.cancel(&session).await });
            }
        }
    }
}

/// Applies those of `proposals` that `Engine` lets `auto` apply, and returns those it did.
pub(super) async fn auto_apply(
    engine: &Engine,
    project: &Project,
    proposals: impl IntoIterator<Item = SessionId>,
) -> Vec<SessionId> {
    let mut applied = Vec::new();
    for id in proposals {
        match apply(engine, project, &id).await {
            Ok(Some(flows)) => {
                applied.push(id);
                println!("\nApplied {id}: wrote {flows}. Review and commit the change.");
            }
            Ok(None) => {}
            Err(error) => report_error(&error),
        }
    }
    applied
}

/// The flows `auto` wrote for the proposal `id`, if it did.
async fn apply(
    engine: &Engine,
    project: &Project,
    id: &SessionId,
) -> Result<Option<String>, CrampetError> {
    if !engine.auto_apply_heal(project, id).await? {
        return Ok(None);
    }
    Ok(Some(repaired_flows(engine, project, id).await?))
}

/// `a` or `a and b`: the flows the proposal of heal `id` repairs.
pub(super) async fn repaired_flows(
    engine: &Engine,
    project: &Project,
    id: &SessionId,
) -> Result<String, CrampetError> {
    let proposal = engine.heal(project, id).await?.proposal;
    let flows: Vec<&str> = proposal
        .iter()
        .flat_map(|proposal| proposal.repairs.iter())
        .map(|repair| repair.flow_id().as_str())
        .collect();
    Ok(flows.listed())
}

impl Healed {
    pub fn proposed(&self) -> impl Iterator<Item = SessionId> {
        self.ended
            .iter()
            .filter(|ended| ended.state == HealState::Proposed)
            .map(|ended| ended.id)
    }

    /// How many causes had the repair in `applied` and every flow they failed seen passing with
    /// it.
    pub fn seen_passing(&self, applied: &[SessionId]) -> usize {
        self.ended
            .iter()
            .filter(|ended| !ended.has_unverified_flows && applied.contains(&ended.id))
            .count()
    }
}

/// `crampet heal`'s exit code for `causes` failures, `repaired` of which were applied and seen
/// passing (`Healed::seen_passing`).
pub fn heal_exit_code(healed: &Healed, causes: usize, repaired: usize) -> u8 {
    let is_dealt_with = |ended: &Ended| {
        matches!(
            ended.state,
            HealState::Proposed | HealState::Flaky | HealState::Resolved
        )
    };
    if healed.interrupted {
        130
    } else if healed.unstarted || healed.no_agent.is_some() {
        2
    } else if repaired == causes {
        APPLIED
    } else {
        u8::from(!healed.ended.iter().all(is_dealt_with))
    }
}

/// `crampet run`'s exit code once healing is over, from the run's own: 3 when every cause of its
/// failures is `repaired` (`Healed::seen_passing`), or a promoted fallback was applied to a run
/// that passed. Anything else keeps a failed run at 1.
pub fn run_exit_code(run: u8, causes: usize, repaired: usize, promoted: usize) -> u8 {
    match run {
        0 if promoted > 0 => APPLIED,
        1 if causes > 0 && repaired == causes => APPLIED,
        code => code,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealCommand {
    pub run: RunId,
    pub variables: Vec<VariableAssignment>,
    pub device: Option<DeviceId>,
    pub project: PathBuf,
}

impl HealCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        parsed.required(spec, "run-id")?;
        let run = parsed.transformed(spec, "run-id", |word| {
            RunId::parse(word).ok_or_else(|| format!("`{word}` isn't a run id"))
        })?;
        Ok(Self {
            run: run.unwrap_or_default(),
            variables: parsed.transformed_many(spec, "var", VariableAssignment::new)?,
            device: parsed.one("device-id").map(DeviceId::new),
            project: project_folder(parsed),
        })
    }

    pub async fn execute(self, mut interrupt: Interrupt) -> Result<u8, CrampetError> {
        let engine = engine()?;
        let project = engine.open_project(&self.project).await?;
        let mut requests = engine.heal_requests(&project, &self.run).await?;
        if requests.is_empty() {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("Run {} has no failed flow to heal", self.run),
            ));
        }
        prepare(
            &mut requests,
            &variable_values(&self.variables),
            self.device.as_ref(),
            KeepsDriver::InBackground,
        );
        let causes = requests.len();
        let healed = heal_each(&engine, &project, requests, &mut interrupt).await;
        let applied = if healed.interrupted {
            Vec::new()
        } else {
            auto_apply(&engine, &project, healed.proposed()).await
        };
        if let Some(error) = &healed.no_agent {
            report_error(error);
        }
        super::background::say_if_started(&engine).await;
        let repaired = healed.seen_passing(&applied);
        Ok(heal_exit_code(&healed, causes, repaired))
    }
}

/// Fills in what a request can't take from the run: what the command was given.
pub(super) fn prepare(
    requests: &mut [HealRequest],
    variables: &BTreeMap<String, String>,
    device: Option<&DeviceId>,
    keeps_driver: KeepsDriver,
) {
    for request in requests {
        request.variables.clone_from(variables);
        request.device = device.cloned();
        request.keeps_driver = keeps_driver;
    }
}

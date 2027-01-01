//! A project's heals, and the decision about a proposal (docs/07-healing.md, Pipeline). Reading
//! and deciding need no agents. Accepting is what writes a repair to the flow files (boundary 5).

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use crampet_execution::{HealMode, RunRepository};
use crampet_flows::{Flow, FlowLibrary};
use crampet_healing::heal_patch::Change;
use crampet_healing::{
    Decision, HealPolicy, HealProposal, HealRecord, HealRepository, ProposalStatus,
};
use crampet_persistence::{
    ProjectFolder, SessionFolder, SessionLock, SessionStore, SqliteHealRepository,
    SqliteRunRepository,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Keyword, RunId, SessionId};
use crampet_projects::Project;
use crampet_projects::config::AutoApply;

use crate::Engine;
use crate::session_event::{HealClass, HealState};
use crate::sessions::Liveness;

/// A heal as a list shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct HealSummary {
    /// Its session's id, and its proposal's.
    pub id: SessionId,
    pub run: RunId,
    /// The flow that failed.
    pub flow: FlowId,
    pub started_at: SystemTime,
    /// Where the session is, or ended; `Proposed` means it made a proposal.
    pub state: HealState,
    /// Its process died before the session ended (ADR-0016).
    pub is_abandoned: bool,
    pub class: Option<HealClass>,
    pub cost_usd: f64,
    /// `None` without a proposal, or when it's undecided and its file can't be read.
    pub proposal: Option<ProposalStatus>,
}

/// One heal, with its proposal. Its evidence is `Engine::evidence`, its log `Engine::events`.
#[derive(Debug, Clone, PartialEq)]
pub struct HealDetail {
    pub summary: HealSummary,
    pub proposal: Option<HealProposal>,
}

impl Engine {
    /// The project's heals, newest first: those of every checkout of it. Whether a proposal is
    /// superseded is by this checkout's flow files. `FLOW_INVALID` when a pending one can't be
    /// checked because the flows don't read; `STORAGE_FAILED` when the index can't be read.
    pub async fn heals(&self, project: &Project) -> Result<Vec<HealSummary>, CrampetError> {
        let repository = self.heal_repository()?;
        let mut current = None;
        let mut heals = Vec::new();
        for mut record in repository.heals(project.id()).await? {
            let is_abandoned = self.is_abandoned(&repository, &mut record).await?;
            let status = match record.decision {
                Some(decision) => Some(decision.into()),
                // One that can't be read is still listed; `heal` says why.
                None => match repository.proposal(&record.id).await.ok().flatten() {
                    Some(proposal) => {
                        if current.is_none() {
                            current = Some(self.flow_texts(project).await?);
                        }
                        current.as_ref().map(|texts| proposal.status(None, texts))
                    }
                    None => None,
                },
            };
            heals.push(summary(record, is_abandoned, status));
        }
        Ok(heals)
    }

    /// The heal `id` of the project. `INVALID_ARGS` when the project has none; `STORAGE_FAILED`
    /// when its folder is gone or its proposal can't be read.
    pub async fn heal(
        &self,
        project: &Project,
        id: &SessionId,
    ) -> Result<HealDetail, CrampetError> {
        let repository = self.heal_repository()?;
        let mut record = self.heal_record(&repository, project, id).await?;
        let is_abandoned = self.is_abandoned(&repository, &mut record).await?;
        let proposal = repository.proposal(id).await?;
        let status = match (record.decision, &proposal) {
            // A decision stands whatever the files say, even ones that no longer read.
            (Some(decision), _) => Some(decision.into()),
            (None, Some(proposal)) => Some(proposal.status(None, &self.flow_texts(project).await?)),
            (None, None) => None,
        };
        Ok(HealDetail {
            summary: summary(record, is_abandoned, status),
            proposal,
        })
    }

    /// The proposal in a heal's session folder Engine needn't know, as `recorded_events` reads
    /// its log. `STORAGE_FAILED` when it can't be read.
    pub fn recorded_proposal(folder: &Path) -> Result<HealProposal, CrampetError> {
        let path = SessionFolder::new(folder).proposal();
        let unreadable = |error: &dyn std::fmt::Display| {
            CrampetError::new(
                Code::StorageFailed,
                format!("Couldn't read the proposal {}: {error}", path.display()),
            )
        };
        let data = fs::read(&path).map_err(|error| unreadable(&error))?;
        serde_json::from_slice(&data).map_err(|error| unreadable(&error))
    }

    /// Writes every flow file the heal's proposal repairs, in canonical form, and records it as
    /// accepted; or writes none and leaves it pending. `INVALID_ARGS` when there's no proposal,
    /// it's already decided or superseded (D23); `STORAGE_FAILED` or `INTERNAL` when something
    /// can't be written, another process deciding at the same time included.
    pub async fn accept_heal(&self, project: &Project, id: &SessionId) -> Result<(), CrampetError> {
        let project = &Self::reload(project)?;
        self.apply_heal(project, id, Decision::Accepted, |_| true)
            .await
            .map(drop)
    }

    /// Accepts the proposal without a person, as `accept_heal` does, when the run it healed had
    /// mode `auto`, `healing.autoApply` allows it (`HealPolicy`) and it isn't superseded; `false`
    /// leaves it as it was.
    pub async fn auto_apply_heal(
        &self,
        project: &Project,
        id: &SessionId,
    ) -> Result<bool, CrampetError> {
        let project = &Self::reload(project)?;
        let record = self
            .heal_record(&self.heal_repository()?, project, id)
            .await?;
        let run = SqliteRunRepository::new(self.index()?)
            .run(&record.run_id)
            .await?;
        if run.is_none_or(|run| run.setup.heal_mode != HealMode::Auto) {
            return Ok(false);
        }
        let policy = policy(&project.config.healing.auto_apply);
        self.apply_heal(project, id, Decision::AutoApplied, |proposal| {
            policy.allows(proposal)
        })
        .await
    }

    /// Writes the proposal's flows and records `decision`, when `allows` does.
    async fn apply_heal(
        &self,
        project: &Project,
        id: &SessionId,
        decision: Decision,
        allows: impl FnOnce(&HealProposal) -> bool + Send,
    ) -> Result<bool, CrampetError> {
        // Held over the check, the writes and the decision.
        let _lock = self.decision_lock()?;
        let repository = self.heal_repository()?;
        let proposal = self.undecided(&repository, project, id).await?;
        let current = self.flow_texts(project).await?;
        if proposal.status(None, &current) == ProposalStatus::Superseded {
            // No one asked for it, so it's no error: another repair of the file came first.
            if decision == Decision::AutoApplied {
                return Ok(false);
            }
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("Heal {id} is superseded: a flow it repairs has changed since"),
            )
            .with_hint("Run the flow again, then heal that run"));
        }
        if !allows(&proposal) {
            return Ok(false);
        }
        let patched: Vec<Flow> = proposal
            .repairs
            .iter()
            .map(|repair| repair.patch.patched.clone())
            .collect();
        let replaced = ProjectFolder::new(&project.root)
            .flows()
            .replace(&patched)
            .await?;
        if let Err(error) = repository.decide(id, decision).await {
            replaced.undo()?;
            return Err(error);
        }
        tracing::info!(session = %id, flows = patched.len(), decision = ?decision, "heal accepted");
        Ok(true)
    }

    /// Records the heal's proposal as rejected; no flow file changes. Fails as `accept_heal`
    /// does, except that a superseded proposal can be rejected.
    pub async fn reject_heal(&self, project: &Project, id: &SessionId) -> Result<(), CrampetError> {
        let _lock = self.decision_lock()?;
        let repository = self.heal_repository()?;
        self.undecided(&repository, project, id).await?;
        repository.decide(id, Decision::Rejected).await?;
        tracing::info!(session = %id, "heal rejected");
        Ok(())
    }

    /// The record of heals, whatever `Adapters::healing` is: reading and deciding need no agents.
    pub(crate) fn heal_repository(&self) -> Result<SqliteHealRepository, CrampetError> {
        Ok(SqliteHealRepository::new(
            self.index()?,
            SessionStore::new(&self.configuration().store),
        ))
    }

    /// One lock for the machine's decisions: two checkouts accepting one proposal would both
    /// write their files, and two proposals of one file would overwrite each other.
    pub(super) fn decision_lock(&self) -> Result<SessionLock, CrampetError> {
        SessionLock::take(&self.configuration().store.join("heals.lock")).map_err(|error| {
            CrampetError::new(
                Code::StorageFailed,
                "Couldn't lock the heals: another Crampet may be accepting or rejecting one",
            )
            .with_hint("Try again")
            .with_source(error)
        })
    }

    /// The record of the project's heal `id`, whose folder is there.
    async fn heal_record(
        &self,
        repository: &SqliteHealRepository,
        project: &Project,
        id: &SessionId,
    ) -> Result<HealRecord, CrampetError> {
        let record = repository
            .heal(id)
            .await?
            .filter(|heal| heal.project_id == *project.id())
            .ok_or_else(|| {
                CrampetError::new(
                    Code::InvalidArguments,
                    format!("The project has no heal {id}"),
                )
            })?;
        let folder = self.heal_folder(&record);
        if !folder.path().is_dir() {
            return Err(CrampetError::new(
                Code::StorageFailed,
                format!(
                    "The folder of heal {id} is gone: {}",
                    folder.path().display()
                ),
            ));
        }
        Ok(record)
    }

    /// The proposal of the heal `id`, which nobody has decided about.
    async fn undecided(
        &self,
        repository: &SqliteHealRepository,
        project: &Project,
        id: &SessionId,
    ) -> Result<HealProposal, CrampetError> {
        let record = self.heal_record(repository, project, id).await?;
        if let Some(decision) = record.decision {
            let decided = match decision {
                Decision::Accepted => "accepted",
                Decision::Rejected => "rejected",
                Decision::AutoApplied => "applied",
            };
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("Heal {id} was already {decided}"),
            ));
        }
        repository.proposal(id).await?.ok_or_else(|| {
            CrampetError::new(Code::InvalidArguments, format!("Heal {id} has no proposal"))
        })
    }

    fn heal_folder(&self, record: &HealRecord) -> SessionFolder {
        SessionStore::new(&self.configuration().store).folder(&record.id, &record.project_id)
    }

    /// Whether the session's process died before it ended; `record` is read again if it ended
    /// meanwhile.
    async fn is_abandoned(
        &self,
        repository: &SqliteHealRepository,
        record: &mut HealRecord,
    ) -> Result<bool, CrampetError> {
        if record.state.is_terminal()
            || Liveness::of(&self.heal_folder(record), SystemTime::now()) == Liveness::Live
        {
            return Ok(false);
        }
        // A session lets go of its lock after it stores its end.
        if let Some(now) = repository.heal(&record.id).await? {
            *record = now;
        }
        Ok(!record.state.is_terminal())
    }

    /// The canonical text of each of the project's flows, as it is now.
    async fn flow_texts(&self, project: &Project) -> Result<HashMap<FlowId, String>, CrampetError> {
        let library: FlowLibrary = self.library(project).await?;
        Ok(library
            .flows
            .iter()
            .map(|flow| (flow.id.clone(), flow.yaml()))
            .collect())
    }
}

fn policy(auto_apply: &AutoApply) -> HealPolicy {
    HealPolicy {
        // `maxOps` is at least 1.
        max_operations: usize::try_from(auto_apply.max_ops).unwrap_or(0),
        // Both name a kind of change as `allowedOps` spells it.
        allowed_changes: Change::ALL
            .into_iter()
            .filter(|change| {
                auto_apply
                    .allowed_ops
                    .iter()
                    .any(|allowed| allowed.as_str() == change.as_str())
            })
            .collect(),
        min_confidence: auto_apply.min_confidence,
    }
}

fn summary(
    record: HealRecord,
    is_abandoned: bool,
    proposal: Option<ProposalStatus>,
) -> HealSummary {
    HealSummary {
        id: record.id,
        run: record.run_id,
        flow: record.flow_id,
        started_at: record.started_at,
        state: record.state.into(),
        is_abandoned,
        class: record.class.map(Into::into),
        cost_usd: record.cost_usd,
        proposal,
    }
}

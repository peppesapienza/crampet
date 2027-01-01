//! `crampet proposals`: the repairs healing proposed, and the decision about each. Accepting is
//! Engine's (`accept_heal`): it writes the flow files, which the user commits.

use std::path::{Path, PathBuf};

use crampet_engine::session_event::{HealClass, HealState};
use crampet_engine::{Engine, HealDetail, HealProposal, ProposalStatus};
use crampet_flows::FlowDiff;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::Project;

use super::heal::repaired_flows;
use super::{engine, project_folder, shown_folder};
use crate::heal_report::{HealReport, class_words, unverified};
use crate::help::UsageError;
use crate::parse::Parsed;
use crate::spec::Spec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalsCommand {
    pub action: ProposalsAction,
    pub project: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposalsAction {
    List,
    Show(SessionId),
    Accept(SessionId),
    Reject(SessionId),
}

impl ProposalsCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        let id = || -> Result<SessionId, UsageError> {
            parsed.required(spec, "id")?;
            let id = parsed.transformed(spec, "id", |word| {
                SessionId::parse(word).ok_or_else(|| format!("`{word}` isn't a proposal id"))
            })?;
            Ok(id.unwrap_or_default())
        };
        let action = match spec.name {
            "show" => ProposalsAction::Show(id()?),
            "accept" => ProposalsAction::Accept(id()?),
            "reject" => ProposalsAction::Reject(id()?),
            _ => ProposalsAction::List,
        };
        Ok(Self {
            action,
            project: project_folder(parsed),
        })
    }

    pub async fn execute(self) -> Result<u8, CrampetError> {
        let engine = engine()?;
        let project = engine.open_project(&self.project).await?;
        match self.action {
            ProposalsAction::List => list(&engine, &project).await?,
            ProposalsAction::Show(id) => show(&engine, &project, &id).await?,
            ProposalsAction::Accept(id) => {
                engine.accept_heal(&project, &id).await?;
                let flows = repaired_flows(&engine, &project, &id).await?;
                println!("Accepted {id}: wrote {flows}. Review and commit the change.");
            }
            ProposalsAction::Reject(id) => {
                engine.reject_heal(&project, &id).await?;
                println!("Rejected {id}: no flow file changed.");
            }
        }
        Ok(0)
    }
}

async fn list(engine: &Engine, project: &Project) -> Result<(), CrampetError> {
    let mut listed = false;
    for heal in engine.heals(project).await? {
        // A heal that ended proposed without a status has a proposal that can't be read.
        if heal.proposal.is_none() && heal.state != HealState::Proposed {
            continue;
        }
        listed = true;
        let status = heal.proposal.map_or("unreadable", status_words);
        println!("{status:<10}  {}  {}  run {}", heal.id, heal.flow, heal.run);
    }
    if !listed {
        println!("No proposals.");
    }
    Ok(())
}

async fn show(engine: &Engine, project: &Project, id: &SessionId) -> Result<(), CrampetError> {
    let detail = engine.heal(project, id).await?;
    let Some(proposal) = &detail.proposal else {
        return Err(CrampetError::new(
            Code::InvalidArguments,
            format!("Heal {id} has no proposal"),
        ));
    };
    let mut cause = HealReport::default();
    let mut events = engine.events(id, 1).await;
    while let Some(entry) = events.next().await {
        cause.record(&entry?);
    }
    let pictures = engine
        .evidence(id)
        .await?
        .files
        .into_iter()
        .find(|file| {
            Path::new(&file.path)
                .extension()
                .is_some_and(|e| e == "png")
        })
        .and_then(|file| file.file.parent().map(shown_folder));
    for line in shown(&detail, proposal, &cause, pictures.as_deref()) {
        println!("{line}");
    }
    Ok(())
}

/// What `proposals show` prints: the failure, the triage, the checks and the diff of each flow.
pub fn shown(
    detail: &HealDetail,
    proposal: &HealProposal,
    cause: &HealReport,
    pictures: Option<&str>,
) -> Vec<String> {
    let id = detail.summary.id;
    let status = detail.summary.proposal;
    let mut lines = vec![
        format!(
            "Proposal {id}: {}",
            status.map_or("unreadable", status_words)
        ),
        format!("{}, run {}", cause.place(), proposal.run_id),
    ];
    // A promotion's others passed in the run, through the fallback.
    if proposal.triage.is_some() && !proposal.also_failing.is_empty() {
        lines.push(unverified(&proposal.also_failing));
    }
    lines.push(String::new());
    if let Some(triage) = &proposal.triage {
        lines.push(format!(
            "Triage: {} (confidence {:.2}): {}",
            class_words(HealClass::from(triage.class())),
            triage.confidence(),
            triage.rationale()
        ));
        lines.push(format!(
            "Checks: no assertion or locked step changed; {} runs in a row passed",
            proposal.verification_runs
        ));
    } else {
        lines.push("Triage: none, a fallback that passed in the run is promoted".to_owned());
        lines.push(
            "Checks: no assertion or locked step changed; no runs, as the flow just passed"
                .to_owned(),
        );
    }
    for repair in proposal.repairs.iter() {
        let changes: Vec<&str> = repair.patch.changes.iter().map(|c| c.as_str()).collect();
        let operations = repair.patch.patch.operations.len();
        lines.push(String::new());
        lines.push(format!(
            "{}: {operations} operation{} ({})",
            repair.flow_id(),
            if operations == 1 { "" } else { "s" },
            changes.join(", ")
        ));
        lines.extend(repair.reason.lines().map(|line| format!("  {line}")));
        let diff = FlowDiff::of_texts(
            &repair.patch.base.yaml(),
            &repair.patch.patched.yaml(),
            FlowDiff::DEFAULT_CONTEXT,
        );
        let unified = diff.unified(&format!("{}.flow.yaml", repair.flow_id()));
        lines.extend(unified.lines().map(str::to_owned));
    }
    lines.push(String::new());
    if let Some(pictures) = pictures {
        lines.push(format!("Pictures: {pictures}"));
    }
    lines.push(format!("Cost: ${:.2}", proposal.cost_usd));
    if status == Some(ProposalStatus::Pending) {
        lines.push(String::new());
        lines.push(format!("crampet proposals accept {id}"));
        lines.push(format!("crampet proposals reject {id}"));
    }
    lines
}

fn status_words(status: ProposalStatus) -> &'static str {
    match status {
        ProposalStatus::Pending => "pending",
        ProposalStatus::Accepted => "accepted",
        ProposalStatus::Rejected => "rejected",
        ProposalStatus::Superseded => "superseded",
        ProposalStatus::AutoApplied => "applied",
    }
}

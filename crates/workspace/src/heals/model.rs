use std::collections::HashSet;
use std::sync::Arc;

use crampet_device::DeviceId;
use crampet_engine::session_event::SessionEvent;
use crampet_engine::{EvidenceFile, HealDetail, HealSummary, ProposalStatus};
use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::Project;

use super::{HealViewState, Healing, Pictures};
use crate::evidence::EvidenceReading;
use crate::sessions::{SessionEvents, following};
use crate::step::Step;

/// Where a heal goes in the inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealGroup {
    /// A proposal waiting to be accepted or rejected.
    ToReview,
    Working,
    /// Decided, superseded, or ended without a proposal.
    Past,
}

impl HealGroup {
    pub fn of(heal: &HealSummary) -> Self {
        match heal.proposal {
            Some(ProposalStatus::Pending) => Self::ToReview,
            None if !heal.state.is_terminal() && !heal.is_abandoned => Self::Working,
            _ => Self::Past,
        }
    }
}

/// The heal the inbox shows in full.
#[derive(Debug)]
pub struct HealPage {
    pub id: SessionId,
    pub state: HealViewState,
    pub follow_failure: Option<CrampetError>,
    /// `None` until read.
    pub detail: Option<Result<HealDetail, CrampetError>>,
    files: Vec<EvidenceFile>,
    /// The latest `follow`: an earlier one's entries, still arriving, are dropped.
    following: u64,
}

impl HealPage {
    pub fn pictures(&self) -> Pictures {
        Pictures::of(&self.state, &self.files)
    }
}

/// The Heal Inbox's state, kept while the window lives: the project's heals, the one open, and
/// the decisions about proposals.
#[derive(Debug)]
pub struct HealsModel {
    /// Newest first.
    pub heals: Vec<HealSummary>,
    /// Why the last read of the list failed; it keeps what it had.
    pub failure: Option<CrampetError>,
    /// Why the failures of the last run weren't healed.
    pub skipped: Option<CrampetError>,
    /// Why the last Accept or Reject failed; the view shows it and clears it.
    pub decision_failure: Option<CrampetError>,
    is_deciding: bool,
    page: Option<HealPage>,
    /// The sessions this window started: the only ones this process can stop.
    started: HashSet<SessionId>,
    /// The latest list read asked for.
    generation: u64,
    project: Option<Project>,
    healing: Arc<dyn Healing>,
    events: Arc<dyn SessionEvents>,
    evidence: Arc<dyn EvidenceReading>,
}

impl HealsModel {
    pub fn new(
        healing: Arc<dyn Healing>,
        events: Arc<dyn SessionEvents>,
        evidence: Arc<dyn EvidenceReading>,
    ) -> Self {
        Self {
            heals: Vec::new(),
            failure: None,
            skipped: None,
            decision_failure: None,
            is_deciding: false,
            page: None,
            started: HashSet::new(),
            generation: 0,
            project: None,
            healing,
            events,
            evidence,
        }
    }

    pub fn page(&self) -> Option<&HealPage> {
        self.page.as_ref()
    }

    pub fn is_deciding(&self) -> bool {
        self.is_deciding
    }

    /// The proposals waiting for a decision, as the sidebar counts them.
    pub fn pending_count(&self) -> usize {
        self.heals
            .iter()
            .filter(|h| h.proposal == Some(ProposalStatus::Pending))
            .count()
    }

    /// Whether a heal is at work, here or in another process.
    pub fn is_working(&self) -> bool {
        self.heals
            .iter()
            .any(|h| HealGroup::of(h) == HealGroup::Working)
    }

    pub fn started_here(&self, id: &SessionId) -> bool {
        self.started.contains(id)
    }

    pub fn begin_open(&mut self, project: Project) -> Step<Self> {
        self.project = Some(project);
        self.begin_refresh()
    }

    /// Reads the list again: heals also start, end and are decided from the CLI.
    pub fn begin_refresh(&mut self) -> Step<Self> {
        let Some(project) = self.project.clone() else {
            return Step::Done;
        };
        self.generation += 1;
        let generation = self.generation;
        let healing = Arc::clone(&self.healing);
        Step::then(
            async move { healing.heals(&project).await },
            move |model: &mut Self, listed| {
                if model.generation != generation {
                    return;
                }
                match listed {
                    Ok(heals) => {
                        model.failure = None;
                        model.heals = heals;
                    }
                    Err(error) => model.failure = Some(error),
                }
            },
        )
    }

    /// Opens the page of `id`, or goes back to the list.
    pub fn show(&mut self, id: Option<SessionId>) {
        if self.page.as_ref().map(|p| p.id) == id {
            return;
        }
        self.page = id.map(|id| HealPage {
            id,
            state: HealViewState::default(),
            follow_failure: None,
            detail: None,
            files: Vec::new(),
            following: 0,
        });
    }

    /// Follows the open heal's log until it ends.
    pub fn begin_follow(&mut self) -> Step<Self> {
        let Some(page) = &mut self.page else {
            return Step::Done;
        };
        page.following += 1;
        let (id, generation) = (page.id, page.following);
        following(
            Arc::clone(&self.events),
            id,
            page.state.last_seq + 1,
            move |model: &mut Self, entries| {
                if let Some(page) = model.page_of(id, generation) {
                    for entry in &entries {
                        page.state.apply(entry);
                    }
                }
            },
            move |model: &mut Self, error| {
                if let Some(page) = model.page_of(id, generation) {
                    page.follow_failure = Some(error);
                }
            },
        )
    }

    fn page_of(&mut self, id: SessionId, generation: u64) -> Option<&mut HealPage> {
        self.page
            .as_mut()
            .filter(|p| p.id == id && p.following == generation)
    }

    /// Reads the open heal, its proposal's status and its files.
    pub fn begin_load_page(&mut self) -> Step<Self> {
        let (Some(project), Some(page)) = (self.project.clone(), &self.page) else {
            return Step::Done;
        };
        let id = page.id;
        let (healing, evidence) = (Arc::clone(&self.healing), Arc::clone(&self.evidence));
        Step::then(
            async move {
                let detail = healing.heal(&project, &id).await;
                (detail, evidence.evidence(&id).await)
            },
            move |model: &mut Self, (detail, evidence)| {
                let Some(page) = model.page.as_mut().filter(|p| p.id == id) else {
                    return;
                };
                page.detail = Some(detail);
                // A folder that's gone leaves every picture gone, which the page says.
                page.files = evidence.map_or_default(|e| e.files);
            },
        )
    }

    /// Writes the proposal's flow files.
    pub fn begin_accept(&mut self, id: SessionId) -> Step<Self> {
        self.begin_decide(id, true)
    }

    pub fn begin_reject(&mut self, id: SessionId) -> Step<Self> {
        self.begin_decide(id, false)
    }

    /// The list is read again either way: a refusal often means it was stale.
    fn begin_decide(&mut self, id: SessionId, accepts: bool) -> Step<Self> {
        let Some(project) = self.project.clone() else {
            return Step::Done;
        };
        if self.is_deciding {
            return Step::Done;
        }
        self.is_deciding = true;
        let healing = Arc::clone(&self.healing);
        Step::wait(
            async move {
                if accepts {
                    healing.accept_heal(&project, &id).await
                } else {
                    healing.reject_heal(&project, &id).await
                }
            },
            |model: &mut Self, decided| {
                model.is_deciding = false;
                model.decision_failure = decided.err();
                model.begin_refresh()
            },
        )
    }

    /// Waits for the run of `session` to end. Then proposes the fallbacks it passed through, and
    /// starts the heals the project's mode asks for on `device`. Every cause is tried, as one may
    /// need no agent; `skipped` keeps the first error.
    pub fn begin_after_run(&mut self, session: SessionId, device: Option<DeviceId>) -> Step<Self> {
        let Some(project) = self.project.clone() else {
            return Step::Done;
        };
        let (healing, events) = (Arc::clone(&self.healing), Arc::clone(&self.events));
        Step::wait(
            async move {
                let mut entries = events.events(&session, 1).await;
                let mut run = None;
                while let Some(Ok(entry)) = entries.next().await {
                    if let SessionEvent::RunStarted { run_id, .. } = entry.event {
                        run = Some(run_id);
                    }
                }
                let mut started = Vec::new();
                let Some(run) = run else {
                    return (started, None);
                };
                healing.promote_fallbacks(&project, &run).await;
                let requests = match healing.heal_requests(&project, &run).await {
                    Ok(requests) => requests,
                    Err(error) => return (started, Some(error)),
                };
                let mut failure = None;
                for mut request in requests {
                    request.device.clone_from(&device);
                    match healing.start_heal(&project, request).await {
                        Ok(id) => started.push(id),
                        Err(error) => {
                            failure.get_or_insert(error);
                        }
                    }
                }
                (started, failure)
            },
            |model: &mut Self, (started, failure): (Vec<SessionId>, Option<CrampetError>)| {
                // A run with nothing to heal says nothing about the last one's.
                if !started.is_empty() || failure.is_some() {
                    model.skipped = failure;
                }
                model.started.extend(started);
                model.begin_refresh()
            },
        )
    }
}

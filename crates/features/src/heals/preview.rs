//! The Heal Inbox's gallery data: heals in each standing, their logs (hand-written, in
//! `fixtures/recordings/sessions`, while no real heal is recorded) and pictures borrowed from
//! the recorded runs.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crampet_engine::session_event::{HealClass, HealState};
use crampet_engine::{
    Engine, EvidenceFile, HealDetail, HealProposal, HealSummary, ProposalStatus, SessionEvidence,
};
use crampet_primitives::{FlowId, RunId, SessionId};
use crampet_workspace::sessions::SessionReplay;

/// One of the heals the gallery opens.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PreviewHeal {
    Proposed,
    Superseded,
    NeedsHuman,
    Promoted,
}

#[derive(Debug)]
pub(crate) struct HealPreviews {
    pub(crate) heals: Vec<HealSummary>,
    proposed: SessionId,
    superseded: SessionId,
    needs_human: SessionId,
    promoted: SessionId,
    proposal: Option<HealProposal>,
    promotion: Option<HealProposal>,
}

impl HealPreviews {
    pub(crate) fn new() -> Self {
        let [proposed, superseded, needs_human, promoted] = [(); 4].map(|()| SessionId::new());
        let run = RunId::new();
        let heal = |id, flow: &str, minutes: u64, state, class, cost_usd, proposal| HealSummary {
            id,
            run,
            flow: FlowId::new(flow),
            started_at: SystemTime::now() - Duration::from_secs(minutes * 60),
            state,
            is_abandoned: false,
            class,
            cost_usd,
            proposal,
        };
        let drift = Some(HealClass::Drift);
        let flow = "auth.sign-in-open-settings";
        let heals = vec![
            heal(
                SessionId::new(),
                "pay.delete-card",
                1,
                HealState::Verifying,
                drift,
                0.18,
                None,
            ),
            heal(
                proposed,
                flow,
                6,
                HealState::Proposed,
                drift,
                0.42,
                Some(ProposalStatus::Pending),
            ),
            heal(
                promoted,
                flow,
                9,
                HealState::Proposed,
                None,
                0.0,
                Some(ProposalStatus::Pending),
            ),
            heal(
                needs_human,
                flow,
                12,
                HealState::NeedsHuman,
                Some(HealClass::Unknown),
                0.06,
                None,
            ),
            heal(
                superseded,
                flow,
                70,
                HealState::Proposed,
                drift,
                0.42,
                Some(ProposalStatus::Superseded),
            ),
            heal(
                SessionId::new(),
                "home.details-sheet",
                1500,
                HealState::Proposed,
                drift,
                0.31,
                Some(ProposalStatus::Accepted),
            ),
        ];
        let recorded = |name| Engine::recorded_proposal(&SessionReplay::fixture_folder(name)).ok();
        Self {
            heals,
            proposed,
            superseded,
            needs_human,
            promoted,
            proposal: recorded("healed-step"),
            promotion: recorded("promoted-fallback"),
        }
    }

    pub(crate) fn id(&self, heal: PreviewHeal) -> SessionId {
        match heal {
            PreviewHeal::Proposed => self.proposed,
            PreviewHeal::Superseded => self.superseded,
            PreviewHeal::NeedsHuman => self.needs_human,
            PreviewHeal::Promoted => self.promoted,
        }
    }

    /// The log folder of each heal that has a page.
    pub(crate) fn folders(&self) -> HashMap<SessionId, PathBuf> {
        let healed = SessionReplay::fixture_folder("healed-step");
        HashMap::from([
            (self.proposed, healed.clone()),
            (self.superseded, healed),
            (
                self.needs_human,
                SessionReplay::fixture_folder("heal-needs-human"),
            ),
            (
                self.promoted,
                SessionReplay::fixture_folder("promoted-fallback"),
            ),
        ])
    }

    pub(crate) fn detail(&self, id: &SessionId) -> Option<HealDetail> {
        let summary = self.heals.iter().find(|heal| heal.id == *id)?.clone();
        let proposal = if *id == self.promoted {
            &self.promotion
        } else {
            &self.proposal
        };
        let proposal = summary.proposal.and_then(|_| proposal.clone());
        Some(HealDetail { summary, proposal })
    }

    /// `None` for a session that isn't a heal. The superseded one has lost its after picture; a
    /// promotion ran nothing, so its log announces none.
    pub(crate) fn evidence(&self, id: &SessionId) -> Option<SessionEvidence> {
        if !self.folders().contains_key(id) {
            return None;
        }
        let flow = "auth.sign-in-open-settings";
        let track = SessionReplay::fixture_folder("frame-track").join("artifacts/run~frames");
        let picture = |path: String, file: PathBuf| EvidenceFile {
            path,
            bytes: 0,
            file,
        };
        let steps = ["12", "17", "19", "22", "25", "25"]
            .iter()
            .zip(1..)
            .filter(|(_, step)| *id != self.superseded || *step != 4)
            .map(|(frame, step)| {
                picture(
                    format!("{flow}@4/00{step}-s{step}.png"),
                    track.join(format!("{frame}.jpg")),
                )
            });
        // The sign-in form as filled, where the reproduction stopped.
        let failed = picture(format!("{flow}/divergence.png"), track.join("17.jpg"));
        let files = std::iter::once(failed).chain(steps).collect();
        Some(SessionEvidence { files })
    }
}

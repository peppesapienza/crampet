//! `AuthoringRequest.swift`: what `crampet author` and the app's Author screen ask for, what
//! starting returns, and the human's replies.

use std::collections::BTreeMap;

use crampet_device::{DeviceId, DeviceLocale};
use crampet_primitives::{FlowId, SessionId};
use crampet_projects::config::AgentRole;

use crate::request::SessionFiles;
use crate::session_event::authoring::PlanRecord;

/// The journey, the environment its values come from, the device, how the app launches and where
/// the flow is saved.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuthoringRequest {
    /// The user journey, in words.
    pub intent: String,
    /// An environment `crampet.yaml` declares: the plan's variables and secrets come from it.
    pub environment: Option<String>,
    /// A simulator to use, by id, instead of the model `crampet.yaml` pins.
    pub device: Option<DeviceId>,
    /// `None` for `crampet.yaml`'s (D29).
    pub locale: Option<DeviceLocale>,
    /// Passed to the app on every launch, the draft's `launchApp` included.
    pub launch_arguments: Vec<String>,
    /// The saved flow's id; one made from the intent (`authored.<words>`) when `None`.
    pub flow_id: Option<FlowId>,
    /// A model per role for this session (`--model`), over `agents.<role>.model`: an alias or an
    /// id.
    pub models: BTreeMap<AgentRole, String>,
}

impl AuthoringRequest {
    pub fn new(intent: impl Into<String>) -> Self {
        Self {
            intent: intent.into(),
            ..Self::default()
        }
    }
}

/// An authoring session that has started. Its progress, and what it waits for, are the session's
/// events (`Engine::events`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthoringHandle {
    pub session: SessionId,
    /// The session's folder: `events.ndjson`, `trace.json` and the evidence in `artifacts/`.
    pub folder: SessionFiles,
    /// The id the flow is saved under.
    pub flow_id: FlowId,
}

/// The human's answer to what an authoring session waits for (`Engine::reply`), in the state that
/// takes it: the plan's review, the Operator's question, the recording's review, the save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthoringReply {
    /// The whole plan, edited, answers to its questions included (D52).
    EditPlan(PlanRecord),
    RevisePlan {
        feedback: String,
    },
    ApprovePlan,
    /// The answer to the Operator's question; `confirming` allows, once each, the dangerous
    /// labels its question named (`QuestionAsked`'s `confirms`).
    Answer {
        answer: String,
        confirming: bool,
    },
    RejectRecording {
        feedback: String,
    },
    ApproveRecording,
    /// Writes the verified draft to the project's flows.
    Save,
}

impl AuthoringReply {
    /// An answer that confirms nothing.
    pub fn answer(answer: impl Into<String>) -> Self {
        Self::Answer {
            answer: answer.into(),
            confirming: false,
        }
    }

    /// Allows the dangerous labels the Operator's question named, once each. The app and the CLI
    /// both send these words, so the Operator hears the same answer from either.
    pub fn allow_once() -> Self {
        Self::Answer {
            answer: "Yes, go ahead.".to_owned(),
            confirming: true,
        }
    }

    /// Refuses the dangerous action; a reason, when given, lets the Operator find another way.
    pub fn decline(reason: Option<&str>) -> Self {
        let reason = reason.map_or("", str::trim);
        Self::answer(if reason.is_empty() {
            "No, don't do that.".to_owned()
        } else {
            format!("No. {reason}")
        })
    }
}

//! What a failure is: the classes of docs/07-healing.md, and the Triager's answer.

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FailureClass {
    /// The app changed on purpose: the flow can be repaired.
    Drift,
    /// The app is broken.
    Regression,
    /// The flow passes when it runs again.
    Flaky,
    /// The device, the driver, the build or a system component failed.
    Environment,
    Unknown,
}

/// The Triager's answer: a class, how sure it is (from 0 to 1) and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Wire")]
pub struct Triage {
    class: FailureClass,
    confidence: f64,
    rationale: String,
}

impl Triage {
    /// Below it, nothing is done without a person (D87).
    pub const MIN_CONFIDENCE: f64 = 0.7;

    /// `AGENT_OUTPUT_INVALID` when `confidence` isn't between 0 and 1.
    pub fn new(
        class: FailureClass,
        confidence: f64,
        rationale: impl Into<String>,
    ) -> Result<Self, CrampetError> {
        if !(0.0..=1.0).contains(&confidence) {
            return Err(CrampetError::new(
                Code::AgentOutputInvalid,
                format!("A triage's confidence is from 0 to 1, not {confidence}"),
            ));
        }
        Ok(Self {
            class,
            confidence,
            rationale: rationale.into(),
        })
    }

    pub fn class(&self) -> FailureClass {
        self.class
    }

    pub fn confidence(&self) -> f64 {
        self.confidence
    }

    pub fn rationale(&self) -> &str {
        &self.rationale
    }

    pub fn is_confident(&self) -> bool {
        self.confidence >= Self::MIN_CONFIDENCE
    }
}

#[derive(Deserialize)]
struct Wire {
    class: FailureClass,
    confidence: f64,
    rationale: String,
}

impl TryFrom<Wire> for Triage {
    type Error = CrampetError;

    fn try_from(wire: Wire) -> Result<Self, CrampetError> {
        Self::new(wire.class, wire.confidence, wire.rationale)
    }
}

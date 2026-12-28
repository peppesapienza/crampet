//! A repair of one flow file, and a session's repairs.

use std::fmt;

use crampet_flows::{Flow, FlowPatch};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use serde::{Deserialize, Serialize};

use crate::heal_patch::{HealPatch, Violation};

/// A checked patch of one flow file, and why. The patch holds the flow it was made from, whose
/// canonical text (`patch.base.yaml()`) tells a stale repair (D23).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Wire", into = "Wire")]
pub struct Repair {
    pub patch: HealPatch,
    pub reason: String,
}

impl Repair {
    pub fn flow_id(&self) -> &FlowId {
        &self.patch.base.id
    }
}

/// Repairs, at most one per flow file (ADR-0021).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(try_from = "Vec<Repair>", into = "Vec<Repair>")]
pub struct Repairs(Vec<Repair>);

impl Repairs {
    pub fn iter(&self) -> impl Iterator<Item = &Repair> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, flow: &FlowId) -> Option<&Repair> {
        self.0.iter().find(|repair| repair.flow_id() == flow)
    }

    /// These with `repair`. A second repair of a flow patches the first one's result, and the two
    /// become one patch of the original flow, which must pass the invariants as a whole.
    pub fn with(&self, repair: Repair) -> Result<Repairs, Violation> {
        let mut repairs = self.0.clone();
        let Some(earlier) = repairs
            .iter_mut()
            .find(|earlier| earlier.flow_id() == repair.flow_id())
        else {
            repairs.push(repair);
            return Ok(Self(repairs));
        };
        if repair.patch.base != earlier.patch.patched {
            return Err(Violation::DoesNotApply(CrampetError::new(
                Code::FlowInvalid,
                "The patch wasn't made from the flow as already repaired",
            )));
        }
        let mut operations = earlier.patch.patch.operations.clone();
        operations.extend(repair.patch.patch.operations);
        earlier.patch = HealPatch::new(
            FlowPatch::new(operations),
            &earlier.patch.base,
            HealPatch::DEFAULT_MAX_OPERATIONS,
        )?;
        earlier.reason = format!("{}\n{}", earlier.reason, repair.reason);
        Ok(Self(repairs))
    }
}

impl From<Repair> for Repairs {
    fn from(repair: Repair) -> Self {
        Self(vec![repair])
    }
}

impl TryFrom<Vec<Repair>> for Repairs {
    type Error = RepeatedFlow;

    fn try_from(repairs: Vec<Repair>) -> Result<Self, RepeatedFlow> {
        for (index, repair) in repairs.iter().enumerate() {
            if repairs[..index]
                .iter()
                .any(|earlier| earlier.flow_id() == repair.flow_id())
            {
                return Err(RepeatedFlow(repair.flow_id().clone()));
            }
        }
        Ok(Self(repairs))
    }
}

impl From<Repairs> for Vec<Repair> {
    fn from(repairs: Repairs) -> Self {
        repairs.0
    }
}

#[derive(Debug)]
pub struct RepeatedFlow(FlowId);

impl fmt::Display for RepeatedFlow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Two repairs of the flow `{}`", self.0)
    }
}

#[derive(Serialize, Deserialize)]
struct Wire {
    /// The canonical text of the flow the patch was made from.
    base: String,
    patch: FlowPatch,
    reason: String,
}

impl From<Repair> for Wire {
    fn from(repair: Repair) -> Self {
        Self {
            base: repair.patch.base.yaml(),
            patch: repair.patch.patch,
            reason: repair.reason,
        }
    }
}

impl TryFrom<Wire> for Repair {
    type Error = CrampetError;

    /// Checks the patch again: a stored file may have been edited.
    fn try_from(wire: Wire) -> Result<Self, CrampetError> {
        let base = Flow::parse(&wire.base, None)?;
        let patch = HealPatch::new(wire.patch, &base, HealPatch::DEFAULT_MAX_OPERATIONS)
            .map_err(|violation| CrampetError::wrapping(violation, Code::FlowInvalid))?;
        Ok(Self {
            patch,
            reason: wire.reason,
        })
    }
}

//! A flow's `env` restricts the environments it runs in (D41): empty means any, and a run without
//! an environment runs only the flows that name none. The restriction is transitive: a flow can't
//! run where a flow it calls can't.

use std::collections::HashSet;
use std::fmt;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Listed};

use crate::flow::Flow;
use crate::library::FlowLibrary;

impl Flow {
    /// Whether its own `env` lets it run in `environment` (`None`: the run has none). The flows it
    /// calls may still not (`FlowLibrary::restriction`).
    pub fn runs_in(&self, environment: Option<&str>) -> bool {
        self.environments.is_empty()
            || environment
                .is_some_and(|environment| self.environments.iter().any(|name| name == environment))
    }
}

/// Why a flow can't run in an environment: its own `env`, or that of a flow it calls.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Restriction {
    pub flow: FlowId,
    /// The flow whose `env` leaves the environment out: `flow` itself, or one it calls (directly
    /// or not).
    pub restricted_by: FlowId,
    /// `restricted_by`'s `env`.
    pub environments: Vec<String>,
}

/// `it runs only in staging`, `it calls auth.login, which runs only in staging`.
impl fmt::Display for Restriction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<String> = self
            .environments
            .iter()
            .map(|name| format!("`{name}`"))
            .collect();
        let only = format!("runs only in {}", names.listed());
        if self.restricted_by == self.flow {
            write!(f, "it {only}")
        } else {
            write!(f, "it calls `{}`, which {only}", self.restricted_by)
        }
    }
}

/// The flows a run picks and those it leaves out for their environment (D41).
#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    pub flows: Vec<Flow>,
    /// The flows picked by tag, or as every flow, that can't run in the run's environment, in id
    /// order: reported as skipped, not failed.
    pub skipped: Vec<Restriction>,
}

impl FlowLibrary {
    /// The flows `crampet run --flow … --tag … --env …` runs: those whose id is one of `ids` or
    /// that have one of `tags` (every flow when both are empty), minus those that can't run in
    /// `environment`, which are skipped (`restriction`). `INVALID_ARGS` for an id or a tag no
    /// flow has (a typo would run fewer flows than meant), or a flow named by id that can't run
    /// in `environment`: it was asked for.
    pub fn selecting(
        &self,
        ids: &[FlowId],
        tags: &[String],
        environment: Option<&str>,
    ) -> Result<Selection, CrampetError> {
        let picked = self.picking(ids, tags)?;
        let mut flows = Vec::new();
        let mut skipped = Vec::new();
        for flow in picked {
            let Some(restriction) = self.restriction(flow, environment) else {
                flows.push(flow.clone());
                continue;
            };
            if ids.contains(&flow.id) {
                let place = environment.map_or_else(
                    || "without an environment".to_owned(),
                    |environment| format!("in `{environment}`"),
                );
                let error = CrampetError::new(
                    Code::InvalidArguments,
                    format!("`{}` can't run {place}: {restriction}", flow.id),
                );
                return Err(if environment.is_none() {
                    error.with_hint("Pass --env with one of the environments it runs in")
                } else {
                    error
                });
            }
            skipped.push(restriction);
        }
        Ok(Selection { flows, skipped })
    }

    /// Why `flow` can't run in `environment` (`None` for a run without one): the first flow,
    /// `flow` itself or one it calls (step order, depth first), whose `env` leaves it out; `None`
    /// when it can.
    pub fn restriction(&self, flow: &Flow, environment: Option<&str>) -> Option<Restriction> {
        fn restricting<'a>(
            library: &'a FlowLibrary,
            flow: &'a Flow,
            environment: Option<&str>,
            visited: &mut HashSet<FlowId>,
        ) -> Option<&'a Flow> {
            if !visited.insert(flow.id.clone()) {
                return None;
            }
            if !flow.runs_in(environment) {
                return Some(flow);
            }
            for call in flow.calls() {
                let Ok(called) = library.flow(&call.reference) else {
                    continue;
                };
                if let Some(found) = restricting(library, called, environment, visited) {
                    return Some(found);
                }
            }
            None
        }
        restricting(self, flow, environment, &mut HashSet::new()).map(|restricting| Restriction {
            flow: flow.id.clone(),
            restricted_by: restricting.id.clone(),
            environments: restricting.environments.clone(),
        })
    }
}

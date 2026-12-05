//! A project's flows, checked as a set.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};

use crate::coverage::CoverageWarning;
use crate::flow::{Flow, flow_invalid};
use crate::summary::FlowSummary;

/// A project's flows, checked as a set: every flow file reads (D17), no two flows share an id, and
/// every `runFlow` calls a flow that's here. A run resolves `runFlow` through it, so the flows a
/// run calls are the ones it started with.
///
/// A flow's identity is its `id`, not its file: a file can be anywhere under `.crampet/flows/`,
/// and a new flow is saved at the path its id implies. Paths are relative to `.crampet/flows/`
/// and use `/`, whatever the OS.
#[derive(Debug, Clone)]
pub struct FlowLibrary {
    /// Every flow, in id order.
    pub flows: Vec<Flow>,
    /// Each flow, by its file's path.
    files: BTreeMap<String, Flow>,
    /// Each flow's path, by id.
    paths: HashMap<FlowId, String>,
}

impl FlowLibrary {
    /// Reads and checks a project's flow files, `texts` by their path under `.crampet/flows/`.
    /// `FLOW_INVALID` naming every problem: a file that doesn't read, two flows with the same
    /// id, a `runFlow` calling an id no flow has (with its file, line and step id).
    pub fn from_files(texts: &BTreeMap<String, String>) -> Result<Self, CrampetError> {
        let mut problems = Vec::new();
        let mut read = BTreeMap::new();
        for (path, yaml) in texts {
            match Flow::read(yaml, Some(path)) {
                Ok(file) => {
                    read.insert(path.clone(), file);
                }
                Err(error) => problems.push(error),
            }
        }
        let mut holders: BTreeMap<&FlowId, Vec<&str>> = BTreeMap::new();
        for (path, (flow, _)) in &read {
            holders.entry(&flow.id).or_default().push(path);
        }
        for (id, mut paths) in holders {
            if paths.len() > 1 {
                paths.sort_unstable();
                problems.push(
                    flow_invalid(format!("{} all have the id `{id}`", paths.join(", ")))
                        .with_hint("A flow's id is its identity: give each flow its own"),
                );
            }
        }
        // A call to a flow that didn't read would be reported twice.
        if problems.is_empty() {
            let ids: HashSet<&FlowId> = read.values().map(|(flow, _)| &flow.id).collect();
            for (flow, document) in read.values() {
                problems.extend(flow.unresolved_calls(document, |id| ids.contains(id)));
            }
        }
        if let Some(error) = combined(problems) {
            return Err(error);
        }
        Ok(Self::new(
            read.into_iter()
                .map(|(path, (flow, _))| (path, flow))
                .collect(),
        ))
    }

    /// `files`: flows that hold as a set, by path.
    fn new(files: BTreeMap<String, Flow>) -> Self {
        let mut flows: Vec<Flow> = files.values().cloned().collect();
        flows.sort_by(|a, b| a.id.cmp(&b.id));
        let paths = files
            .iter()
            .map(|(path, flow)| (flow.id.clone(), path.clone()))
            .collect();
        Self {
            flows,
            files,
            paths,
        }
    }

    /// The flow with this id, for `runFlow`: `FLOW_INVALID` when there's none.
    pub fn flow(&self, id: &FlowId) -> Result<&Flow, CrampetError> {
        self.paths
            .get(id)
            .and_then(|path| self.files.get(path))
            .ok_or_else(|| flow_invalid(format!("No flow has the id `{id}`")))
    }

    /// `flows` and every flow they call, at any depth, each once, in id order: the flows a run of
    /// `flows` can reach.
    pub fn reachable(&self, flows: &[Flow]) -> Vec<Flow> {
        let mut reached: BTreeMap<FlowId, Flow> = BTreeMap::new();
        let mut pending: Vec<Flow> = flows.to_vec();
        while let Some(flow) = pending.pop() {
            if reached.contains_key(&flow.id) {
                continue;
            }
            pending.extend(
                flow.calls()
                    .filter_map(|call| self.flow(&call.reference).ok())
                    .cloned(),
            );
            reached.insert(flow.id.clone(), flow);
        }
        reached.into_values().collect()
    }

    /// Every flow's warnings, in id order.
    pub fn warnings(&self) -> Vec<Warning> {
        self.flows
            .iter()
            .flat_map(|flow| {
                let path = self
                    .paths
                    .get(&flow.id)
                    .cloned()
                    .unwrap_or_else(|| flow.id.file_path());
                flow.coverage_warnings()
                    .into_iter()
                    .map(move |coverage| Warning {
                        flow_id: flow.id.clone(),
                        path: path.clone(),
                        coverage,
                    })
            })
            .collect()
    }

    /// The path of the flow's file under `.crampet/flows/`.
    pub fn path(&self, id: &FlowId) -> Option<&str> {
        self.paths.get(id).map(String::as_str)
    }

    pub fn summaries(&self) -> Vec<FlowSummary> {
        let mut summaries: Vec<FlowSummary> = self
            .files
            .iter()
            .map(|(path, flow)| FlowSummary {
                id: flow.id.clone(),
                name: flow.name.clone(),
                intent: flow.intent.clone(),
                tags: flow.tags.clone(),
                environments: flow.environments.clone(),
                path: path.clone(),
            })
            .collect();
        summaries.sort_by(|a, b| a.id.cmp(&b.id));
        summaries
    }

    /// The flows `--flow … --tag …` pick, in id order: those whose id is one of `ids` or that have
    /// one of `tags`; every flow when both are empty. `INVALID_ARGS` for an id or a tag no flow
    /// has.
    pub(crate) fn picking(
        &self,
        ids: &[FlowId],
        tags: &[String],
    ) -> Result<Vec<&Flow>, CrampetError> {
        if ids.is_empty() && tags.is_empty() {
            return Ok(self.flows.iter().collect());
        }
        if let Some(missing) = ids.iter().find(|id| !self.paths.contains_key(*id)) {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("No flow has the id `{missing}`"),
            ));
        }
        let known: HashSet<&String> = self.flows.iter().flat_map(|flow| &flow.tags).collect();
        if let Some(missing) = tags.iter().find(|tag| !known.contains(tag)) {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("No flow has the tag `{missing}`"),
            ));
        }
        Ok(self
            .flows
            .iter()
            .filter(|flow| ids.contains(&flow.id) || flow.tags.iter().any(|tag| tags.contains(tag)))
            .collect())
    }

    /// The library with `flow` saved, and its file's path: that of the flow it replaces, or for a
    /// new flow the path its id implies (`FlowFilePath::file_path`). `FLOW_INVALID` when the set
    /// wouldn't hold: `flow` calls a flow that isn't here, or the path its id implies already
    /// holds another flow.
    pub fn saving(&self, flow: Flow) -> Result<(FlowLibrary, String), CrampetError> {
        let path = self
            .paths
            .get(&flow.id)
            .cloned()
            .unwrap_or_else(|| flow.id.file_path());
        if let Some(other) = self.files.get(&path).filter(|other| other.id != flow.id) {
            return Err(flow_invalid(format!(
                "Can't save `{}` at {path}: the flow `{}` is there",
                flow.id, other.id
            ))
            .with_hint("Move or rename one of the flows"));
        }
        // The other flows hold, and keep their ids: only `flow`'s calls can be unresolved.
        let (_, document) = Flow::read(&flow.yaml(), Some(&path))?;
        let unresolved = flow.unresolved_calls(&document, |id| {
            *id == flow.id || self.paths.contains_key(id)
        });
        if let Some(error) = combined(unresolved) {
            return Err(error);
        }
        let mut files = self.files.clone();
        files.insert(path.clone(), flow);
        Ok((FlowLibrary::new(files), path))
    }
}

/// What the set's checks warn about without refusing it: each flow's assertion coverage (O9).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Warning {
    pub flow_id: FlowId,
    /// The flow's file under `.crampet/flows/`.
    pub path: String,
    pub coverage: CoverageWarning,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.coverage)
    }
}

/// Where a new flow is saved.
pub trait FlowFilePath {
    /// Where a new flow with this id is saved under `.crampet/flows/`: its segments as folders,
    /// the last one as the file name (`auth.login` → `auth/login.flow.yaml`).
    fn file_path(&self) -> String;
}

impl FlowFilePath for FlowId {
    fn file_path(&self) -> String {
        let segments: Vec<&str> = self.as_str().split('.').filter(|s| !s.is_empty()).collect();
        segments.join("/") + Flow::FILE_EXTENSION
    }
}

/// One error for all of them, in order of their messages (which start with the file).
fn combined(mut problems: Vec<CrampetError>) -> Option<CrampetError> {
    if problems.len() <= 1 {
        return problems.pop();
    }
    problems.sort_by(|a, b| a.message.cmp(&b.message));
    let lines: Vec<String> = problems
        .iter()
        .map(|error| {
            let hint = error
                .hint
                .as_ref()
                .map_or(String::new(), |hint| format!(" (hint: {hint})"));
            format!("- {}{hint}", error.message)
        })
        .collect();
    Some(flow_invalid(format!(
        "{} problems with the flows:\n{}",
        problems.len(),
        lines.join("\n")
    )))
}

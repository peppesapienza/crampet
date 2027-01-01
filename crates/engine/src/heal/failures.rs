//! What a finished run's folder says of each flow that didn't pass, as the `RunResult` Healing
//! reads. The index keeps no results whole: the log and the evidence are the record (D37).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crampet_device::CrashReport;
use crampet_execution::{Divergence, EvidenceFormat, EvidenceKind, EvidenceName, RunResult};
use crampet_persistence::SessionFolder;
use crampet_primitives::{CrampetError, FlowId};

use crate::Engine;
use crate::progress::{ProgressFlow, RunProgress};
use crate::session_event::SessionEvent;

pub(super) struct RunRecord {
    /// The flows that stopped, in the order they ran, without their steps. A retried flow is
    /// there once, as the run's verdict has it (D85): a flaky one not at all.
    pub(super) results: Vec<RunResult>,
    /// The canonical text of every flow the run could reach, as it ran.
    pub(super) texts: HashMap<FlowId, String>,
}

impl RunRecord {
    /// The record in `folder`, a run's of the app `app_id`. `STORAGE_FAILED` when the log or a
    /// snapshot can't be read.
    pub(super) fn read(folder: &SessionFolder, app_id: &str) -> Result<Self, CrampetError> {
        let RunLog { progress, texts } = RunLog::read(folder)?;
        // The log doesn't say when a crash was: the run's end is close enough for a report.
        let date = progress
            .ended_at
            .or(progress.started_at)
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let mut results = Vec::new();
        for flow in &progress.flows {
            results.extend(stopped(folder, flow.decisive(), app_id, date)?);
        }
        Ok(Self { results, texts })
    }
}

/// A finished run's log, folded.
pub(super) struct RunLog {
    pub(super) progress: RunProgress,
    /// The canonical text of every flow the run could reach, as it ran.
    pub(super) texts: HashMap<FlowId, String>,
}

impl RunLog {
    /// The log in `folder`. `STORAGE_FAILED` when it can't be read.
    pub(super) fn read(folder: &SessionFolder) -> Result<Self, CrampetError> {
        let mut progress = RunProgress::new();
        let mut texts = HashMap::new();
        for entry in Engine::recorded_events(folder.path(), 1)? {
            progress.apply(&entry);
            if let SessionEvent::RunStarted { flows, .. } = entry.event {
                texts = flows.into_iter().map(|f| (f.id, f.text)).collect();
            }
        }
        Ok(Self { progress, texts })
    }
}

/// The result of an attempt that stopped; `None` for one that didn't.
fn stopped(
    folder: &SessionFolder,
    flow: &ProgressFlow,
    app_id: &str,
    date: SystemTime,
) -> Result<Option<RunResult>, CrampetError> {
    let Some(result) = &flow.result else {
        return Ok(None);
    };
    let (Some(path), Some(error)) = (&result.stopped_at, &result.error) else {
        return Ok(None);
    };
    // A flow that stopped before a step stopped in its own preconditions.
    let (owner, intent) = flow
        .steps
        .iter()
        .rev()
        .find(|step| step.path == *path)
        .map_or_else(
            || (flow.id.clone(), String::new()),
            |step| (step.flow_id.clone(), step.intent.clone()),
        );
    let snapshot = stopped_file(folder, flow, EvidenceFormat::Snapshot);
    let crash = stopped_file(folder, flow, EvidenceFormat::CrashReport);
    Ok(Some(RunResult {
        flow_id: flow.id.clone(),
        status: result.status,
        duration: Duration::from_millis(u64::try_from(result.duration_ms).unwrap_or(0)),
        steps: Vec::new(),
        divergence: Some(Divergence {
            path: path.clone(),
            flow_id: owner,
            intent,
            error: error.clone(),
            snapshot: snapshot.map(|file| Engine::snapshot(&file)).transpose()?,
            screenshot: None,
            app_state: result.app_state,
            // The report was looked up by the app's id.
            crash: crash.map(|file| CrashReport {
                file,
                app_id: app_id.to_owned(),
                date,
                exception: None,
                reason: None,
                frames: Vec::new(),
            }),
        }),
    }))
}

/// The file this attempt left where it stopped, if it did.
fn stopped_file(
    folder: &SessionFolder,
    flow: &ProgressFlow,
    format: EvidenceFormat,
) -> Option<PathBuf> {
    let path = flow.artifacts.iter().find(|path| {
        EvidenceName::new(path)
            .is_some_and(|name| name.kind != EvidenceKind::Step && name.format == format)
    })?;
    Some(folder.artifacts().join(path))
}

//! A run's evidence files, named by the convention for a session's `artifacts/` folder (D30).

use std::path::PathBuf;

use crampet_device::Snapshot;
use crampet_flows::StepId;
use crampet_primitives::FlowId;

use crate::result::{RunResult, StepPath, StepResult};

/// One file of a run's evidence, named by the convention for a session's `artifacts/` folder
/// (D30): a folder per flow run, named after the flow, holding
/// - per step, its position in the run (three digits, so files sort in run order) and its step
///   path with nested calls joined by `~`, then `.snapshot.json` or `.png`: `004-s1~s3.png`;
/// - where the run stopped: `divergence.snapshot.json`, `divergence.png` and `crash.ips`.
///
/// A retry's folder is `<flow-id>@<attempt>`.
#[derive(Debug, Clone, PartialEq)]
pub struct EvidenceFile {
    /// Relative to the session's `artifacts/` folder: `auth.login/004-s1~s3.png`.
    pub path: String,
    pub contents: EvidenceContents,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EvidenceContents {
    /// To be written as JSON.
    Snapshot(Box<Snapshot>),
    Png(Vec<u8>),
    /// A file to copy, such as a crash report.
    Copy(PathBuf),
}

/// What a file shows, for a reader of the session's folder that has only its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EvidenceKind {
    /// The screen after a step.
    Step,
    /// The screen where the run stopped: `divergence.png`, `divergence.snapshot.json`.
    Divergence,
    /// The app's crash report: `crash.ips`.
    Crash,
}

const DIVERGENCE: &str = "divergence";
const CRASH: &str = "crash.ips";
const SNAPSHOT_SUFFIX: &str = ".snapshot.json";
const SCREENSHOT_SUFFIX: &str = ".png";
/// Joins a step path's ids in a file name.
const STEP_SEPARATOR: &str = "~";

impl EvidenceKind {
    /// The kind of the file at `path`, under `artifacts/`.
    pub fn new(path: &str) -> Self {
        let name = path.rsplit('/').find(|part| !part.is_empty()).unwrap_or("");
        if name.starts_with(&format!("{DIVERGENCE}.")) {
            EvidenceKind::Divergence
        } else if name == CRASH {
            EvidenceKind::Crash
        } else {
            EvidenceKind::Step
        }
    }
}

/// The folder of an attempt's evidence under a session's `artifacts/` (D30), counting from 1.
pub fn evidence_folder(flow: &FlowId, attempt: u32) -> String {
    if attempt > 1 {
        format!("{flow}@{attempt}")
    } else {
        flow.to_string()
    }
}

impl RunResult {
    /// The evidence of the flow's `attempt`, named by convention (D30), in run order.
    pub fn evidence_files(&self, attempt: u32) -> Vec<EvidenceFile> {
        let folder = evidence_folder(&self.flow_id, attempt);
        let mut files = Vec::new();
        for (index, step) in self.steps.iter().enumerate() {
            let name = format!("{folder}/{}", step.evidence_name(index + 1));
            if let Some(snapshot) = &step.snapshot {
                files.push(EvidenceFile {
                    path: name.clone() + SNAPSHOT_SUFFIX,
                    contents: EvidenceContents::Snapshot(Box::new(snapshot.clone())),
                });
            }
            if let Some(screenshot) = &step.screenshot {
                files.push(EvidenceFile {
                    path: name + SCREENSHOT_SUFFIX,
                    contents: EvidenceContents::Png(screenshot.clone()),
                });
            }
        }
        if let Some(divergence) = &self.divergence {
            let name = format!("{folder}/{DIVERGENCE}");
            if let Some(snapshot) = &divergence.snapshot {
                files.push(EvidenceFile {
                    path: name.clone() + SNAPSHOT_SUFFIX,
                    contents: EvidenceContents::Snapshot(Box::new(snapshot.clone())),
                });
            }
            if let Some(screenshot) = &divergence.screenshot {
                files.push(EvidenceFile {
                    path: name + SCREENSHOT_SUFFIX,
                    contents: EvidenceContents::Png(screenshot.clone()),
                });
            }
            if let Some(crash) = &divergence.crash {
                files.push(EvidenceFile {
                    path: format!("{folder}/{CRASH}"),
                    contents: EvidenceContents::Copy(crash.file.clone()),
                });
            }
        }
        files
    }
}

impl StepResult {
    /// `004-s1~s3`: the step's position in the run, then its path (D30).
    fn evidence_name(&self, position: usize) -> String {
        format!("{position:03}-{}", self.path.joined(STEP_SEPARATOR))
    }
}

/// What a run's evidence path says by its D30 name alone: whose it is and what it shows. Readers
/// of a session's folder (the app, last-green lookups) use it, so the convention is read in one
/// place, as `evidence_files` writes it in one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EvidenceName {
    pub flow_id: FlowId,
    /// 1 for the flow's first run; `<flow-id>@<attempt>` names a retry's folder.
    pub attempt: u32,
    /// Its step's position in the flow's run, from 1; `None` where the run stopped.
    pub position: Option<u32>,
    /// `None` where the run stopped: the result's `stopped_at` says which step that was.
    pub step: Option<StepPath>,
    pub kind: EvidenceKind,
    pub format: EvidenceFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EvidenceFormat {
    Snapshot,
    Screenshot,
    CrashReport,
}

impl EvidenceName {
    /// `None` for a path D30 doesn't name, such as `driver.log`.
    pub fn new(path: &str) -> Option<Self> {
        let parts: Vec<&str> = path.split('/').collect();
        let [folder, name] = parts[..] else {
            return None;
        };
        if folder.is_empty() {
            return None;
        }
        let (flow, attempt) = match split_once(folder, '@')[..] {
            [flow, attempt] => (flow, swift_int(attempt).filter(|a| *a >= 1)?),
            [flow] => (flow, 1),
            // Swift crashes on a folder of only `@`s (it indexes the empty split): see #278's report.
            _ => return None,
        };
        let kind = EvidenceKind::new(path);
        let (format, stem) = if name == CRASH {
            (EvidenceFormat::CrashReport, "")
        } else if let Some(stem) = name.strip_suffix(SNAPSHOT_SUFFIX) {
            (EvidenceFormat::Snapshot, stem)
        } else {
            (
                EvidenceFormat::Screenshot,
                name.strip_suffix(SCREENSHOT_SUFFIX)?,
            )
        };
        let (position, step_path) = match kind {
            EvidenceKind::Divergence | EvidenceKind::Crash => (None, None),
            EvidenceKind::Step => {
                let [number, ids] = split_once(stem, '-')[..] else {
                    return None;
                };
                // Swift counts characters; the digits that `swift_int` accepts are one byte each.
                let position = swift_int(number).filter(|p| *p >= 1 && number.len() >= 3)?;
                let ids = ids
                    .split(STEP_SEPARATOR)
                    .filter(|id| !id.is_empty())
                    .map(StepId::from)
                    .collect();
                (Some(position), Some(StepPath::new(ids)))
            }
        };
        Some(Self {
            flow_id: FlowId(flow.to_owned()),
            attempt,
            position,
            step: step_path,
            kind,
            format,
        })
    }
}

/// Swift's `split(separator:maxSplits: 1)`, which drops empty pieces: separators before the first
/// piece don't count (`@@2` is `["2"]`), and an empty rest is dropped (`a@` is `["a"]`).
fn split_once(text: &str, separator: char) -> Vec<&str> {
    let text = text.trim_start_matches(separator);
    match text.split_once(separator) {
        Some((first, "")) => vec![first],
        Some((first, rest)) => vec![first, rest],
        None if text.is_empty() => Vec::new(),
        None => vec![text],
    }
}

/// Swift's `Int(_: Substring)`: an optional sign, then ASCII digits only.
fn swift_int(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('+').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

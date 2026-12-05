//! Crash reports: simulator apps run as host processes, so their reports land in the host's
//! `DiagnosticReports` folder, tagged with the simulator they ran on.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crampet_device::{CrashReport, DeviceId};
use serde::Deserialize;

use super::{SimctlLifecycle, parse_simctl_timestamp};

/// How long after a crash its report may take to appear: 4–6 s measured (spike S2), with room.
const CRASH_REPORT_DELAY: Duration = Duration::from_secs(8);

impl SimctlLifecycle {
    pub(super) async fn wait_for_crash_report(
        &self,
        app_id: &str,
        id: &DeviceId,
        since: SystemTime,
    ) -> Option<CrashReport> {
        let deadline = tokio::time::Instant::now() + CRASH_REPORT_DELAY;
        loop {
            if let Some(report) = self.find_crash_reports(app_id, id, since).pop() {
                return Some(report);
            }
            if tokio::time::Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    pub(super) fn find_crash_reports(
        &self,
        app_id: &str,
        id: &DeviceId,
        since: SystemTime,
    ) -> Vec<CrashReport> {
        let Ok(entries) = std::fs::read_dir(&self.crash_reports_directory) else {
            return Vec::new();
        };
        let mut reports: Vec<CrashReport> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|file| {
                file.extension().is_some_and(|e| e == "ips")
                    && std::fs::metadata(file)
                        .and_then(|m| m.modified())
                        .is_ok_and(|modified| modified >= since)
            })
            .filter_map(|file| {
                let data = std::fs::read(&file).ok()?;
                IpsReport::parse(&data, &file)
            })
            .filter(|ips| {
                ips.device.as_ref() == Some(id)
                    && ips.report.app_id == app_id
                    && ips.report.date >= since
            })
            .map(|ips| ips.report)
            .collect();
        reports.sort_by_key(|report| report.date);
        reports
    }
}

/// An `.ips` crash report: a JSON header line, then the JSON body.
#[derive(Debug)]
pub(crate) struct IpsReport {
    pub(crate) report: CrashReport,
    /// The simulator it ran on; `None` for a crash outside a simulator.
    pub(crate) device: Option<DeviceId>,
}

impl IpsReport {
    /// `None` when it isn't an app crash report (other `.ips` files share the folder).
    pub(crate) fn parse(data: &[u8], file: &Path) -> Option<IpsReport> {
        let newline = data.iter().position(|&b| b == b'\n')?;
        let header: Header = serde_json::from_slice(&data[..newline]).ok()?;
        let body: Body = serde_json::from_slice(&data[newline + 1..]).ok()?;
        let captured =
            parse_simctl_timestamp(body.capture_time.as_deref().unwrap_or(&header.timestamp))?;

        let simulator_prefix = "com.apple.CoreSimulator.SimDevice.";
        let device = body
            .coalition_name
            .as_deref()
            .and_then(|name| name.strip_prefix(simulator_prefix))
            .map(DeviceId::new);
        let exception = body.exception.as_ref().map(|exception| {
            exception.signal.as_ref().map_or_else(
                || exception.kind.clone(),
                |signal| format!("{} ({signal})", exception.kind),
            )
        });
        // The runtime's own message (Swift's "Fatal error: …") says more than the signal.
        let reason = body
            .asi
            .as_ref()
            .and_then(|asi| asi.values().flatten().next().cloned())
            .or_else(|| body.termination.as_ref().and_then(|t| t.indicator.clone()));
        let frames = body.faulting_frames();
        Some(IpsReport {
            report: CrashReport {
                file: PathBuf::from(file),
                app_id: header.bundle_id,
                date: captured,
                exception,
                reason,
                frames,
            },
            device,
        })
    }
}

#[derive(Deserialize)]
struct Header {
    #[serde(rename = "bundleID")]
    bundle_id: String,
    timestamp: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Body {
    capture_time: Option<String>,
    coalition_name: Option<String>,
    exception: Option<Exception>,
    termination: Option<Termination>,
    /// Application-specific information: messages by library, e.g. Swift's fatal error. Swift
    /// reads the first of a dictionary's values in its (unspecified) order; a report has one
    /// library in practice, and here the first is the first by name.
    asi: Option<BTreeMap<String, Vec<String>>>,
    faulting_thread: Option<usize>,
    threads: Option<Vec<Thread>>,
    used_images: Option<Vec<Image>>,
}

#[derive(Deserialize)]
struct Exception {
    #[serde(rename = "type")]
    kind: String,
    signal: Option<String>,
}

#[derive(Deserialize)]
struct Termination {
    indicator: Option<String>,
}

#[derive(Deserialize)]
struct Thread {
    frames: Vec<Frame>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Frame {
    symbol: Option<String>,
    image_index: Option<usize>,
}

#[derive(Deserialize)]
struct Image {
    name: Option<String>,
}

impl Body {
    /// The crashed thread's top frames as `symbol (image)`; unsymbolicated ones as `? (image)`.
    fn faulting_frames(&self) -> Vec<String> {
        let (Some(threads), Some(index)) = (&self.threads, self.faulting_thread) else {
            return Vec::new();
        };
        let Some(thread) = threads.get(index) else {
            return Vec::new();
        };
        thread
            .frames
            .iter()
            .take(8)
            .map(|frame| {
                let image = frame
                    .image_index
                    .and_then(|i| self.used_images.as_ref()?.get(i)?.name.as_deref())
                    .unwrap_or("?");
                format!("{} ({image})", frame.symbol.as_deref().unwrap_or("?"))
            })
            .collect()
    }
}

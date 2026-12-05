//! App logs: the unified log inside the simulator, through `simctl spawn … log show`.

use std::time::{SystemTime, UNIX_EPOCH};

use crampet_device::{DeviceId, LogLevel, LogLine};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::Deserialize;

use super::{SimctlLifecycle, parse_simctl_timestamp};

impl SimctlLifecycle {
    /// Lines at info level and above (debug isn't persisted unless the app enables it).
    pub(super) async fn read_app_logs(
        &self,
        app_id: &str,
        id: &DeviceId,
        since: SystemTime,
    ) -> Result<Vec<LogLine>, CrampetError> {
        let executable = self.executable(app_id, id).await?;
        // `@<epoch>` sidesteps time zones; log show rejects ISO 8601 dates.
        let epoch = since
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let start = format!("@{epoch}");
        let predicate = format!("process == \"{executable}\"");
        let output = self
            .simctl(&[
                "spawn",
                id.as_str(),
                "log",
                "show",
                "--style",
                "ndjson",
                "--info",
                "--start",
                &start,
                "--predicate",
                &predicate,
            ])
            .await?;
        Ok(log_lines_from_log_show(&output.stdout)?
            .into_iter()
            .filter(|line| line.date >= since)
            .collect())
    }

    /// The app's executable name (`CFBundleExecutable`), which is what the log knows it by.
    pub(super) async fn executable(
        &self,
        app_id: &str,
        id: &DeviceId,
    ) -> Result<String, CrampetError> {
        let output = self.simctl(&["appinfo", id.as_str(), app_id]).await?;
        bundle_executable(&output.stdout_text()).ok_or_else(|| {
            CrampetError::new(
                Code::ProcessFailed,
                format!("{app_id} isn't installed on {id}"),
            )
            .with_hint("Install the app before reading its logs")
        })
    }
}

/// `CFBundleExecutable` in the old-style (`OpenStep`) property list `simctl appinfo` prints:
/// `CFBundleExecutable = SampleApp;`, its value quoted when it isn't a bare word.
fn bundle_executable(appinfo: &str) -> Option<String> {
    appinfo.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "CFBundleExecutable").then_some(())?;
        let value = value.trim().strip_suffix(';')?.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value);
        (!value.is_empty()).then(|| value.to_owned())
    })
}

/// Decodes `log show --style ndjson`: one JSON event per line, ending with a summary line.
pub(crate) fn log_lines_from_log_show(ndjson: &[u8]) -> Result<Vec<LogLine>, CrampetError> {
    let mut lines = Vec::new();
    for line in ndjson.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
        let Ok(event) = serde_json::from_slice::<SimLogEvent>(line) else {
            continue;
        };
        if event.event_type.as_deref() != Some("logEvent") {
            continue;
        }
        let Some(date) = parse_simctl_timestamp(&event.timestamp) else {
            return Err(CrampetError::new(
                Code::Internal,
                format!("Unreadable log timestamp '{}'", event.timestamp),
            ));
        };
        let subsystem = event.subsystem.filter(|s| !s.is_empty());
        lines.push(LogLine {
            date,
            level: level(&event.message_type),
            is_system: subsystem
                .as_deref()
                .is_some_and(|s| s.starts_with("com.apple.")),
            subsystem,
            category: event.category.filter(|c| !c.is_empty()),
            message: event.event_message,
        });
    }
    Ok(lines)
}

/// The fields of a `log show --style ndjson` event that a `LogLine` needs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SimLogEvent {
    event_type: Option<String>,
    timestamp: String,
    message_type: String,
    subsystem: Option<String>,
    category: Option<String>,
    event_message: String,
}

/// From the log's `messageType`: `Debug`, `Info`, `Default`, `Error`, `Fault`.
fn level(message_type: &str) -> LogLevel {
    match message_type {
        "Debug" => LogLevel::Debug,
        "Info" => LogLevel::Info,
        "Error" => LogLevel::Error,
        "Fault" => LogLevel::Fault,
        _ => LogLevel::Notice,
    }
}

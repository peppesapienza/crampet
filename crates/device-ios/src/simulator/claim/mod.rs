//! One Crampet session per simulator, machine-wide (#371). `XCUITest` can't share one: a second
//! driver fails to start and ends the first, and so does one whose Crampet was killed.

use std::collections::BTreeSet;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::time::Duration;

use crampet_device::{DeviceClaim, DeviceId, DeviceInfo};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_processes::ProcessCommand;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use super::SimctlLifecycle;
use crate::driver::SERVE_TEST;
use crate::files::{open_lock_file, try_lock};

/// How long to wait for a session that is ending: a driver's shutdown request and its 15 s, then
/// the interrupt's 10 s and SIGTERM's 5 s.
const ENDING_WAIT: Duration = Duration::from_secs(35);

/// The lock on a simulator's file, which the kernel drops if this process dies. The file says who
/// holds it, for the message another Crampet shows.
#[derive(Debug)]
pub(super) struct SimulatorClaim {
    file: File,
}

#[derive(Debug, Serialize, Deserialize)]
struct Holder {
    pid: u32,
    program: String,
    ending: bool,
}

impl Holder {
    fn this_process(ending: bool) -> Self {
        let program = std::env::current_exe().ok().and_then(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(name)
        });
        Self {
            pid: std::process::id(),
            program: program.unwrap_or_else(|| "crampet".to_owned()),
            ending,
        }
    }

    /// Who holds the lock on the file at `path`; `None` when it doesn't say (yet).
    fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }
}

impl SimulatorClaim {
    /// Without it the claim still holds: others only can't say whose it is, or don't wait.
    fn write(&self, holder: &Holder) {
        let written = serde_json::to_vec(holder)
            .map_err(std::io::Error::other)
            .and_then(|bytes| {
                self.file.set_len(0)?;
                self.file.write_all_at(&bytes, 0)
            });
        if let Err(error) = written {
            tracing::warn!(%error, "couldn't write who holds the simulator");
        }
    }
}

impl DeviceClaim for SimulatorClaim {
    fn ending(&self) {
        self.write(&Holder::this_process(true));
    }

    fn continuing(&self) {
        self.write(&Holder::this_process(false));
    }
}

impl Drop for SimulatorClaim {
    fn drop(&mut self) {
        let _ = self.file.set_len(0);
        // Not left to the close: a child being spawned right now has a copy of the descriptor
        // until it execs.
        let _ = self.file.unlock();
    }
}

impl SimctlLifecycle {
    /// Claims `device` and stops the drivers a killed Crampet left on it. `DEVICE_UNAVAILABLE`
    /// at once when another session has it, unless that one is ending.
    pub(super) async fn claim(&self, device: &DeviceInfo) -> Result<SimulatorClaim, CrampetError> {
        let path = self.claims_directory.join(format!("{}.lock", device.id));
        let file = open_lock_file(&path)?;
        let deadline = Instant::now() + ENDING_WAIT;
        while !try_lock(&file, &path)? {
            let holder = Holder::read(&path);
            let is_ending = holder.as_ref().is_some_and(|holder| holder.ending);
            if !is_ending || Instant::now() >= deadline {
                return Err(in_use(device, holder.as_ref()));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let claim = SimulatorClaim { file };
        claim.write(&Holder::this_process(false));
        self.stop_leftover_drivers(&device.id).await;
        Ok(claim)
    }

    /// With the simulator claimed, a driver on it belongs to no one. Failing to look or to stop
    /// one is only logged: the driver's start says what's wrong if it matters.
    async fn stop_leftover_drivers(&self, id: &DeviceId) {
        // No SIGINT first, as a running driver's stop has: with its Crampet gone, `xcodebuild` sat
        // it out for the whole 10 s (10 of 10, 2026-12-16).
        for (signal, grace) in [
            ("-TERM", Duration::from_secs(5)),
            ("-KILL", Duration::from_secs(1)),
        ] {
            let groups = self.leftover_drivers(id).await;
            if groups.is_empty() {
                return;
            }
            tracing::warn!(udid = %id, ?groups, signal, "stopping a driver left behind");
            for group in &groups {
                let kill = ProcessCommand::new("/bin/kill", [signal, &format!("-{group}")]);
                // Fails when it has just exited.
                let _ = self.runner.run(&kill, Some(self.timeout), false).await;
            }
            let deadline = Instant::now() + grace;
            while Instant::now() < deadline {
                if self.leftover_drivers(id).await.is_empty() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        tracing::warn!(udid = %id, "a driver left behind is still running");
    }

    /// The process groups of the `xcodebuild`s serving `CrampetDriver` on the simulator.
    async fn leftover_drivers(&self, id: &DeviceId) -> BTreeSet<u32> {
        let ps = ProcessCommand::new("/bin/ps", ["-A", "-ww", "-o", "pgid=", "-o", "command="]);
        match self.runner.run(&ps, Some(self.timeout), true).await {
            Ok(output) => driver_groups(&output.stdout_text(), id),
            Err(error) => {
                tracing::warn!(udid = %id, "couldn't look for drivers left behind: {error:#}");
                BTreeSet::new()
            }
        }
    }
}

/// Reads `ps -o pgid=,command=`. Xcode's path can hold spaces, so the command isn't split there.
fn driver_groups(processes: &str, id: &DeviceId) -> BTreeSet<u32> {
    let destination = format!("id={id}");
    processes
        .lines()
        .filter_map(|line| {
            let (group, command) = line.trim_start().split_once(' ')?;
            let (program, arguments) = command.split_once(" test-without-building ")?;
            let has = |wanted: &str| arguments.split_whitespace().any(|word| word == wanted);
            let serves_it = program.ends_with("xcodebuild") && has(&destination) && has(SERVE_TEST);
            serves_it.then(|| group.parse().ok())?
        })
        .filter(|group| *group > 1)
        .collect()
}

fn in_use(device: &DeviceInfo, holder: Option<&Holder>) -> CrampetError {
    let user = match holder {
        Some(holder) if holder.pid == std::process::id() => {
            "another session of this Crampet".to_owned()
        }
        Some(holder) => format!("{} (process {})", holder.program, holder.pid),
        None => "another Crampet".to_owned(),
    };
    CrampetError::new(
        Code::DeviceUnavailable,
        format!("{} ({}) is in use by {user}", device.name, device.id),
    )
    .with_hint("Wait for it to finish or stop it, or use another simulator")
}

#[cfg(test)]
mod tests;

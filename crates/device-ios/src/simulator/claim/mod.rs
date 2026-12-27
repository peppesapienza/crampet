//! One Crampet session per simulator, machine-wide (#371). `XCUITest` can't share one: a second
//! driver fails to start and ends the first, and so does one whose Crampet was killed.

use std::collections::BTreeSet;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crampet_device::{DeviceClaim, DeviceId};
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

/// How long to wait for a Crampet that only keeps a driver there to notice the request. It looks
/// twice a second: one that takes longer is stuck.
const IDLE_WAIT: Duration = Duration::from_secs(10);

/// How long a file that doesn't say who holds the lock may be one that's being written.
const UNREADABLE_WAIT: Duration = Duration::from_millis(200);

/// The lock on a simulator's file, which the kernel drops if this process dies. The file says who
/// holds it, for the message another Crampet shows.
#[derive(Debug)]
pub(super) struct SimulatorClaim {
    file: File,
    request: PathBuf,
}

/// What the holder is doing with the simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Stage {
    Running,
    /// Only a kept driver is there: the holder lets go when asked (ADR-0019).
    Idle,
    Ending,
}

#[derive(Debug, Serialize, Deserialize)]
struct Holder {
    pid: u32,
    program: String,
    stage: Stage,
}

impl Holder {
    fn this_process(stage: Stage) -> Self {
        let program = std::env::current_exe().ok().and_then(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(name)
        });
        Self {
            pid: std::process::id(),
            program: program.unwrap_or_else(|| "crampet".to_owned()),
            stage,
        }
    }

    /// Who holds the lock on the file at `path`; `None` when it doesn't say (yet).
    fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }
}

/// Asks the holder of an idle simulator for it, with a file beside the lock, for as long as this
/// lives.
struct Request(PathBuf);

impl Request {
    fn path(lock: &Path) -> PathBuf {
        lock.with_extension("wanted")
    }

    /// Again at each look: another Crampet that was waiting too may have removed it.
    fn make(&self) {
        if let Err(error) = File::create(&self.0) {
            tracing::warn!(%error, "couldn't ask for the simulator");
        }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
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
        self.write(&Holder::this_process(Stage::Ending));
    }

    fn continuing(&self) {
        // Whoever asked is refused from now on. One that was killed can't take its request back,
        // and the next kept driver would stop for it.
        drop(Request(self.request.clone()));
        self.write(&Holder::this_process(Stage::Running));
    }

    fn idle(&self) {
        self.write(&Holder::this_process(Stage::Idle));
    }

    fn is_wanted(&self) -> bool {
        self.request.exists()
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
    /// Claims the simulator `id`, called `name` in errors, and stops the drivers a killed Crampet
    /// left on it. `DEVICE_UNAVAILABLE` at once when another session has it, unless that one is
    /// ending or only keeps a driver there, which it's asked to stop.
    pub(super) async fn claim_named(
        &self,
        id: &DeviceId,
        name: &str,
    ) -> Result<SimulatorClaim, CrampetError> {
        let path = self.claims_directory.join(format!("{id}.lock"));
        let file = open_lock_file(&path)?;
        // Since when the holder has been at this stage: each has a wait of its own.
        let mut at_stage = (None, Instant::now());
        let mut request = None;
        while !try_lock(&file, &path)? {
            let holder = Holder::read(&path);
            let stage = holder.as_ref().map(|holder| holder.stage);
            if at_stage.0 != stage {
                at_stage = (stage, Instant::now());
            }
            let patience = match stage {
                Some(Stage::Running) => Duration::ZERO,
                Some(Stage::Idle) => {
                    request
                        .get_or_insert_with(|| Request(Request::path(&path)))
                        .make();
                    IDLE_WAIT
                }
                Some(Stage::Ending) => ENDING_WAIT,
                None => UNREADABLE_WAIT,
            };
            if at_stage.1.elapsed() >= patience {
                return Err(in_use(id, name, holder.as_ref()));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // Removes the file either way: one left by a Crampet that was killed would end the first
        // driver kept here.
        drop(request.unwrap_or_else(|| Request(Request::path(&path))));
        let claim = SimulatorClaim {
            file,
            request: Request::path(&path),
        };
        claim.write(&Holder::this_process(Stage::Running));
        self.stop_leftover_drivers(id).await;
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

fn in_use(id: &DeviceId, name: &str, holder: Option<&Holder>) -> CrampetError {
    let user = match holder {
        Some(holder) if holder.pid == std::process::id() => {
            "another session of this Crampet".to_owned()
        }
        Some(holder) => format!("{} (process {})", holder.program, holder.pid),
        None => "another Crampet".to_owned(),
    };
    CrampetError::new(
        Code::DeviceUnavailable,
        format!("{name} ({id}) is in use by {user}"),
    )
    .with_hint("Wait for it to finish or stop it, or use another simulator")
}

#[cfg(test)]
mod tests;

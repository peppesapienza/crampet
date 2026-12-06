use std::future::Future;
use std::time::{Duration, Instant, SystemTime};

use crampet_device::trace::{Kind, Outcome};
use crampet_device::{ActionReport, DeviceFrame, ElementRef, Snapshot, WaitReport};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

use super::device::DeviceTools;

/// What a device call reports that the trace needs: the screen it started from, the one it left
/// and how it ended.
pub(crate) trait TracedReport {
    fn screen_before(&self) -> Option<&Snapshot>;
    fn screen_after(&self) -> Option<&Snapshot>;
    fn trace_outcome(&self) -> Outcome;
}

impl TracedReport for ActionReport {
    fn screen_before(&self) -> Option<&Snapshot> {
        Some(&self.before)
    }

    fn screen_after(&self) -> Option<&Snapshot> {
        Some(&self.snapshot)
    }

    fn trace_outcome(&self) -> Outcome {
        if self.changed {
            Outcome::Changed
        } else {
            Outcome::Unchanged
        }
    }
}

impl TracedReport for WaitReport {
    fn screen_before(&self) -> Option<&Snapshot> {
        self.before.as_ref()
    }

    fn screen_after(&self) -> Option<&Snapshot> {
        Some(&self.snapshot)
    }

    fn trace_outcome(&self) -> Outcome {
        if !self.held {
            Outcome::TimedOut
        } else if self
            .before
            .as_ref()
            .is_some_and(|before| self.snapshot.same_content(before, false))
        {
            Outcome::Unchanged
        } else {
            Outcome::Changed
        }
    }
}

/// A relaunch: the app started over, so the screen changed whatever it shows; no snapshot is
/// taken of it until the next call.
pub(crate) struct Relaunched;

impl TracedReport for Relaunched {
    fn screen_before(&self) -> Option<&Snapshot> {
        None
    }

    fn screen_after(&self) -> Option<&Snapshot> {
        None
    }

    fn trace_outcome(&self) -> Outcome {
        Outcome::Changed
    }
}

impl DeviceTools {
    /// Runs `call` and records it in the trace, with `target` resolved on the screen it started
    /// from. A call that fails is recorded as `failed`, its element resolved on the latest screen
    /// before it, so a refusal (a dangerous label, `TARGET_NOT_FOUND`) shows; a stale ref names
    /// no element and isn't. Invalid arguments fail before this and a spent budget before the
    /// tool runs, so neither is: nothing was tried on the device. A call that's dropped
    /// (cancelled) isn't recorded either.
    ///
    /// `kind` gets how long the call took, for `wait_for`.
    pub(crate) async fn traced<R: TracedReport>(
        &self,
        kind: impl FnOnce(Duration) -> Kind,
        target: impl FnOnce(&Snapshot) -> Option<ElementRef>,
        call: impl Future<Output = Result<R, CrampetError>>,
    ) -> Result<R, CrampetError> {
        let Some(recorder) = self.recorder() else {
            return call.await;
        };
        let (at, start) = (SystemTime::now(), Instant::now());
        let earlier = self.session().latest();
        let resolved = |screen: Option<&Snapshot>| {
            screen.and_then(|screen| target(screen).map(|r#ref| (r#ref, screen.clone())))
        };
        match call.await {
            Ok(report) => {
                recorder.record_action(
                    at,
                    kind(start.elapsed()),
                    resolved(report.screen_before()),
                    report.trace_outcome(),
                    report.screen_after().cloned(),
                );
                Ok(report)
            }
            Err(error) => {
                // A call that fails leaves the screen it found.
                recorder.record_action(
                    at,
                    kind(start.elapsed()),
                    resolved(earlier.as_ref()),
                    Outcome::Failed {
                        message: error.to_string(),
                    },
                    earlier.clone(),
                );
                Err(error)
            }
        }
    }

    /// `traced` with a kind and a ref known up front.
    pub(crate) async fn traced_on<R: TracedReport>(
        &self,
        kind: Kind,
        r#ref: Option<ElementRef>,
        call: impl Future<Output = Result<R, CrampetError>>,
    ) -> Result<R, CrampetError> {
        self.traced(|_| kind, |_| r#ref, call).await
    }

    /// A picture of the screen the trace's action at `entry` left, for the human's review of the
    /// walk: `None` when that isn't the latest action, the device has moved on since, or the
    /// screen shows a secret (boundary 7). The secret check reads the action's own snapshot.
    pub async fn screenshot_after_entry(&self, scale: f64, entry: usize) -> Option<DeviceFrame> {
        let left = self.recorder()?.screen_left()?;
        if left.entry != entry {
            return None;
        }
        let scope = self.scope().clone();
        let check = move |snapshot: &Snapshot| {
            if snapshot.secrets_shown(scope.resolved()).is_empty() {
                Ok(())
            } else {
                Err(CrampetError::new(
                    Code::Unsupported,
                    "A secret is on the screen",
                ))
            }
        };
        self.session()
            .screenshot_if_still(scale, &left.screen, &check)
            .await
            .ok()
            .flatten()
    }
}

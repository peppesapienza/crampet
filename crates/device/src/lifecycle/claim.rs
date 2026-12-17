use std::collections::BTreeSet;
use std::fmt::Debug;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_primitives::SystemService;

use super::{DeviceId, DeviceInfo};

/// One session's hold on a device, from before its boot until its driver has stopped: two drivers
/// on one device end each other (#371). Dropping the last reference lets go of it.
pub trait DeviceClaim: Send + Sync + Debug {
    /// The session is over and only its driver's stop is left: whoever wants the device next
    /// waits for that instead of being refused.
    fn ending(&self) {}

    /// A session is using the device (again).
    fn continuing(&self) {}

    /// No session is using the device: only a kept driver holds it (ADR-0019), so whoever wants
    /// it next asks for it and waits, instead of being refused.
    fn idle(&self) {}

    /// Whether another process has asked for the idle device. It looks each time it's called.
    fn is_wanted(&self) -> bool {
        false
    }
}

/// No claim, for tests and devices nothing else can reach.
impl DeviceClaim for () {}

/// The devices this process holds without using them, for a next session (ADR-0019).
#[async_trait]
pub trait HeldDevices: Send + Sync {
    /// Hands the claim on `device` to the session booting it; `None` when it isn't held, or has
    /// just been let go of.
    async fn take(&self, device: &DeviceId) -> Option<Arc<dyn DeviceClaim>>;
}

/// None held.
#[async_trait]
impl HeldDevices for () {
    async fn take(&self, _: &DeviceId) -> Option<Arc<dyn DeviceClaim>> {
        None
    }
}

/// A device that has finished booting, held for whoever booted it.
#[derive(Debug, Clone)]
pub struct BootedDevice {
    pub info: DeviceInfo,
    pub claim: Arc<dyn DeviceClaim>,
    /// The services it's really without: the spec's, unless the platform left some on.
    pub services_off: BTreeSet<SystemService>,
}

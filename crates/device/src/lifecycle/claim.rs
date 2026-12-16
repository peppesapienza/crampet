use std::fmt::Debug;
use std::sync::Arc;

use super::DeviceInfo;

/// One session's hold on a device, from before its boot until its driver has stopped: two drivers
/// on one device end each other (#371). Dropping the last reference lets go of it.
pub trait DeviceClaim: Send + Sync + Debug {
    /// The session is over and only its driver's stop is left: whoever wants the device next
    /// waits for that instead of being refused.
    fn ending(&self) {}
}

/// No claim, for tests and devices nothing else can reach.
impl DeviceClaim for () {}

/// A device that has finished booting, held for whoever booted it.
#[derive(Debug, Clone)]
pub struct BootedDevice {
    pub info: DeviceInfo,
    pub claim: Arc<dyn DeviceClaim>,
}

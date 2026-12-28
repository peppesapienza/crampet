use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_primitives::text::double;
use tokio::sync::Notify;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep_until};

use crate::{DeviceFrame, UiDriver};

type DeviceFuture =
    Pin<Box<dyn Future<Output = Result<Option<Arc<dyn UiDriver>>, CrampetError>> + Send>>;
type DeviceSource = Arc<dyn Fn() -> DeviceFuture + Send + Sync>;
type Tap = Arc<dyn Fn(&DeviceFrame) + Send + Sync>;

/// A device's screen as frames for a live mirror (D62): at most `rate` a second, each `scale` of
/// the screen's pixels, the newest only when the consumer is slow. `start` starts the polling and
/// dropping the `Frames` it returns stops it. See docs/device-layer/interfaces.md §1.3.
#[derive(Clone)]
pub struct ScreenFrames {
    rate: f64,
    scale: f64,
    device: DeviceSource,
    tap: Option<Tap>,
    replaced_within: Duration,
}

impl fmt::Debug for ScreenFrames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScreenFrames")
            .field("rate", &self.rate)
            .field("scale", &self.scale)
            .finish_non_exhaustive()
    }
}

/// Two requests in flight give ~9.5 fps against ~7.5 with one (spike #134): a capture takes
/// ~100 ms whatever the size, and the second hides the round trip.
const REQUESTS_IN_FLIGHT: u32 = 2;
/// Requests in a row that can't reach the driver before it counts as gone: a refused connection
/// under load may pass, a stopped driver doesn't.
const UNREACHABLE_LIMIT: u32 = 5;
/// How often to ask whether a gone driver has been replaced.
const REPLACEMENT_LOOK: Duration = Duration::from_millis(200);

impl ScreenFrames {
    pub const DEFAULT_RATE: f64 = 8.0;
    pub const DEFAULT_SCALE: f64 = 0.5;

    /// - `rate`: the most frames a second; a capture takes ~100 ms, so ~10 is the ceiling.
    /// - `scale`: of the screen's pixels, in (0, 1].
    /// - `device`: the driver to poll, awaited when polling starts; `None` ends the stream.
    ///   Asked again when the driver turns out to be gone: `None` then means it went away on
    ///   purpose, and the stream ends without an error; another driver is polled in its place.
    ///
    /// Fails with `INVALID_ARGS` for a `rate` or `scale` out of range.
    pub fn new<F>(
        rate: f64,
        scale: f64,
        device: impl Fn() -> F + Send + Sync + 'static,
    ) -> Result<Self, CrampetError>
    where
        F: Future<Output = Result<Option<Arc<dyn UiDriver>>, CrampetError>> + Send + 'static,
    {
        if !(rate > 0.0 && rate.is_finite() && scale > 0.0 && scale <= 1.0) {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!(
                    "Frames need a rate above 0 and a scale in (0, 1], not {} and {}",
                    double(rate),
                    double(scale)
                ),
            ));
        }
        Ok(Self {
            rate,
            scale,
            device: Arc::new(move || Box::pin(device())),
            tap: None,
            replaced_within: Duration::ZERO,
        })
    }

    pub fn of(driver: Arc<dyn UiDriver>, rate: f64, scale: f64) -> Result<Self, CrampetError> {
        Self::new(rate, scale, move || {
            let driver = driver.clone();
            async move { Ok(Some(driver)) }
        })
    }

    /// Also shows `tap` each frame polling captures, so a recorder can use a mirror's captures
    /// instead of adding its own.
    #[must_use]
    pub fn tapped(mut self, tap: impl Fn(&DeviceFrame) + Send + Sync + 'static) -> Self {
        self.tap = Some(Arc::new(tap));
        self
    }

    /// For a `device` whose driver can be started again: how long it may keep giving the one
    /// that's gone, while that's being noticed, before the stream ends with its error.
    #[must_use]
    pub fn awaiting_replacement(mut self, limit: Duration) -> Self {
        self.replaced_within = limit;
        self
    }

    /// One frame now, outside any polling, for a consumer that picks its own moments; `None`
    /// when there's no device.
    pub async fn capture(&self) -> Result<Option<DeviceFrame>, CrampetError> {
        match (self.device)().await? {
            Some(driver) => driver.screen_frame(self.scale).await.map(Some),
            None => Ok(None),
        }
    }

    /// Starts polling, on the current tokio runtime.
    pub fn start(&self) -> Frames {
        let channel = Arc::new(Channel::default());
        let frames = self.clone();
        let polling_channel = channel.clone();
        // Polling outlives this call and is driven by nobody's `await`: the consumer only reads
        // what it hands out, and dropping `Frames` aborts it, so no structured scope can hold it.
        let polling = tokio::spawn(async move {
            let error = match (frames.device)().await {
                Ok(Some(driver)) => frames.poll(driver, &polling_channel).await,
                Ok(None) => None,
                Err(error) => Some(error),
            };
            polling_channel.finish(error);
        });
        Frames { channel, polling }
    }

    /// Polls `driver`, then each one that replaces it, until the stream ends; with the error
    /// that ends it, if one does.
    async fn poll(
        &self,
        mut driver: Arc<dyn UiDriver>,
        channel: &Arc<Channel>,
    ) -> Option<CrampetError> {
        let progress = Arc::new(Mutex::new(Progress::default()));
        loop {
            let error = self.poll_one(&driver, &progress, channel).await?;
            driver = match self.replacement(&driver).await {
                Ok(Some(next)) => next,
                Ok(None) => return None,
                Err(()) => return Some(error),
            };
            progress
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .unreachable = 0;
        }
    }

    /// Runs the pollers until one stops, then stops the others; `Some` when the driver is gone.
    async fn poll_one(
        &self,
        driver: &Arc<dyn UiDriver>,
        progress: &Arc<Mutex<Progress>>,
        channel: &Arc<Channel>,
    ) -> Option<CrampetError> {
        let mut pollers = JoinSet::new();
        for slot in 0..REQUESTS_IN_FLIGHT {
            let (frames, driver, progress, channel) = (
                self.clone(),
                driver.clone(),
                progress.clone(),
                channel.clone(),
            );
            pollers.spawn(async move { frames.run(slot, driver, progress, channel).await });
        }
        let ended = pollers.join_next().await;
        pollers.shutdown().await;
        ended?.ok().flatten()
    }

    /// The driver to poll instead of the `gone` one: `None` when the device went on purpose,
    /// `Err` when there's still no other.
    async fn replacement(&self, gone: &Arc<dyn UiDriver>) -> Result<Option<Arc<dyn UiDriver>>, ()> {
        let deadline = Instant::now() + self.replaced_within;
        loop {
            match (self.device)().await {
                Ok(Some(next)) if !Arc::ptr_eq(&next, gone) => return Ok(Some(next)),
                Ok(Some(_)) if Instant::now() < deadline => {}
                Ok(Some(_)) => return Err(()),
                Ok(None) | Err(_) => return Ok(None),
            }
            tokio::time::sleep(REPLACEMENT_LOOK).await;
        }
    }

    /// Starts a request every `REQUESTS_IN_FLIGHT` periods, staggered from the other slots by
    /// one, which is `rate` a second together; a capture slower than that sets the pace.
    async fn run(
        &self,
        slot: u32,
        driver: Arc<dyn UiDriver>,
        progress: Arc<Mutex<Progress>>,
        channel: Arc<Channel>,
    ) -> Option<CrampetError> {
        let period = Duration::from_secs_f64(1.0 / self.rate);
        let mut next = Instant::now() + period * slot;
        loop {
            sleep_until(next).await;
            let started = Instant::now();
            match driver.screen_frame(self.scale).await {
                Ok(frame) => {
                    let is_new = {
                        let mut progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
                        progress.unreachable = 0;
                        if progress
                            .newest
                            .is_some_and(|newest| frame.captured_at <= newest)
                        {
                            false
                        } else {
                            progress.newest = Some(frame.captured_at);
                            true
                        }
                    };
                    if is_new {
                        if let Some(tap) = &self.tap {
                            tap(&frame);
                        }
                        if !channel.send(frame) {
                            return None;
                        }
                    }
                }
                Err(error) if error.code == Code::DriverUnavailable => {
                    let gone = {
                        let mut progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
                        progress.unreachable += 1;
                        progress.unreachable >= UNREACHABLE_LIMIT
                    };
                    if gone {
                        return Some(error);
                    }
                }
                // A failed frame is skipped.
                Err(_) => {}
            }
            next = (started + period * REQUESTS_IN_FLIGHT).max(Instant::now());
        }
    }
}

/// What the pollers share: the newest frame handed out, so a slow capture that finishes after a
/// later one is dropped, and how many requests in a row couldn't reach the driver.
#[derive(Default)]
struct Progress {
    newest: Option<SystemTime>,
    unreachable: u32,
}

/// The frames of a started `ScreenFrames`: the newest one only, then how the stream ended.
/// Dropping it stops the polling.
pub struct Frames {
    channel: Arc<Channel>,
    polling: JoinHandle<()>,
}

impl fmt::Debug for Frames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frames").finish_non_exhaustive()
    }
}

impl Frames {
    /// The next frame; `None` once the stream has ended, after an `Err` when it ended with one.
    pub async fn next(&mut self) -> Option<Result<DeviceFrame, CrampetError>> {
        loop {
            let notified = self.channel.notify.notified();
            {
                let mut state = self.channel.lock();
                if let Some(frame) = state.pending.take() {
                    return Some(Ok(frame));
                }
                if state.end.is_some() {
                    return match state.end.replace(End::Finished) {
                        Some(End::Failed(error)) => Some(Err(error)),
                        _ => None,
                    };
                }
            }
            notified.await;
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        self.channel.lock().closed = true;
        self.polling.abort();
    }
}

/// Swift's `AsyncThrowingStream` with `.bufferingNewest(1)`, for one consumer.
#[derive(Default)]
struct Channel {
    state: Mutex<ChannelState>,
    notify: Notify,
}

/// How the stream ended: with an error the consumer hasn't read yet, or without one (or after
/// it was read).
enum End {
    Failed(CrampetError),
    Finished,
}

#[derive(Default)]
struct ChannelState {
    pending: Option<DeviceFrame>,
    /// Set once the stream ends.
    end: Option<End>,
    /// The consumer is gone.
    closed: bool,
}

impl Channel {
    fn lock(&self) -> std::sync::MutexGuard<'_, ChannelState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hands `frame` out in place of any unread one; `false` once the stream has ended or nobody
    /// reads it.
    fn send(&self, frame: DeviceFrame) -> bool {
        {
            let mut state = self.lock();
            if state.closed || state.end.is_some() {
                return false;
            }
            state.pending = Some(frame);
        }
        self.notify.notify_one();
        true
    }

    /// Ends the stream after the frame still unread, if any; only the first call counts.
    fn finish(&self, error: Option<CrampetError>) {
        {
            let mut state = self.lock();
            if state.end.is_some() {
                return;
            }
            state.end = Some(error.map_or(End::Finished, End::Failed));
        }
        self.notify.notify_one();
    }
}

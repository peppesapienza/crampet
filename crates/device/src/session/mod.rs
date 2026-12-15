mod refs;
mod scrolling;

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Point, Rect};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, sleep, timeout_at};

use crate::{
    ActionOutcome, AlertAction, AppState, DeviceAlert, DeviceButton, DeviceFrame, ElementAction,
    ElementFingerprint, ElementNode, ElementRef, ElementTarget, Snapshot, UiDriver,
};

use refs::{Memory, SessionRefs};

/// Refuses an action by failing, given the element it would act on.
pub type ElementCheck<'a> = &'a (dyn Fn(&ElementNode) -> Result<(), CrampetError> + Send + Sync);
/// Refuses an answer to a prompt by failing, given the prompt.
pub type AlertCheck<'a> = &'a (dyn Fn(&DeviceAlert) -> Result<(), CrampetError> + Send + Sync);
/// Refuses a screenshot by failing, given the screen.
pub type SnapshotCheck<'a> = &'a (dyn Fn(&Snapshot) -> Result<(), CrampetError> + Send + Sync);

/// What an action did, and the screen after it.
#[derive(Debug, Clone)]
pub struct ActionReport {
    pub outcome: Option<ActionOutcome>,
    /// Whether the settled screen differs from the one the action started from. For input
    /// (taps, typing), in what it shows, frames and the keyboard's keys aside: a keyboard coming
    /// back moves the layout under a tap the app ignored (#149). For scrolls, alerts and the
    /// keyboard, in anything.
    pub changed: bool,
    /// The screen the action ended on (settled, unless it asked for `Settling::FirstChange`);
    /// also the session's latest snapshot.
    pub snapshot: Snapshot,
    /// The screen the action started from, which its ref was resolved on: what a trace records
    /// the target on, since a queued call's screen is only known at its turn.
    pub before: Snapshot,
}

/// When an action ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Settling {
    /// Once the screen differs from the one before and two snapshots in a row agree (D9): what
    /// an agent reads.
    #[default]
    Quiet,
    /// On the first snapshot that differs, or at the timeout. For the deterministic runner,
    /// which waits for its next target to hold still rather than for the whole screen (#245): a
    /// screen that never goes quiet (a spinner, a carousel) costs nothing. The snapshot is
    /// committed unsettled, so it can start but never complete a target's confirmation.
    FirstChange,
}

/// The latest snapshot and what is known of it.
#[derive(Debug, Clone)]
pub struct Committed {
    pub snapshot: Snapshot,
    /// Whether it was committed with the screen quiet (or by a snapshot or a wait, which commit
    /// whatever they see): `false` for the end of a `Settling::FirstChange` action, until the
    /// next commit.
    pub is_settled: bool,
    /// Whether it was committed within the reuse window.
    pub is_recent: bool,
}

impl Committed {
    /// The snapshot, when it's recent.
    pub fn recent(&self) -> Option<&Snapshot> {
        self.is_recent.then_some(&self.snapshot)
    }
}

/// How a wait ended, and the screen it ended on.
#[derive(Debug, Clone)]
pub struct WaitReport {
    /// Whether the condition held; `false` means the wait timed out.
    pub held: bool,
    /// The last screen polled; also the session's latest snapshot.
    pub snapshot: Snapshot,
    /// The latest snapshot when the wait began, at its turn; `None` before the first.
    pub before: Option<Snapshot>,
}

/// Which way content comes into view: `Down` reveals what's below, towards the end of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
}

impl ScrollDirection {
    pub const ALL: [ScrollDirection; 4] = [
        ScrollDirection::Up,
        ScrollDirection::Down,
        ScrollDirection::Left,
        ScrollDirection::Right,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ScrollDirection::Up => "up",
            ScrollDirection::Down => "down",
            ScrollDirection::Left => "left",
            ScrollDirection::Right => "right",
        }
    }

    fn opposite(self) -> ScrollDirection {
        match self {
            ScrollDirection::Up => ScrollDirection::Down,
            ScrollDirection::Down => ScrollDirection::Up,
            ScrollDirection::Left => ScrollDirection::Right,
            ScrollDirection::Right => ScrollDirection::Left,
        }
    }
}

/// How long `DeviceSession` waits and how often it polls.
#[derive(Debug, Clone, Copy)]
pub struct SessionTiming {
    /// How long the driver may wait for an element to be actionable.
    pub action_timeout: Duration,
    /// How long to wait for the screen to change and settle after an action.
    pub settle_timeout: Duration,
    /// The pause between two snapshots of a wait or a settle. A snapshot takes 50–110 ms on iOS,
    /// so a shorter pause buys little.
    pub poll_interval: Duration,
    /// How long `latest_committed` stands in for a new snapshot; zero for never.
    pub reuse_window: Duration,
}

impl Default for SessionTiming {
    fn default() -> Self {
        Self {
            action_timeout: Duration::from_secs(3),
            settle_timeout: Duration::from_secs(3),
            poll_interval: Duration::from_millis(100),
            reuse_window: Duration::from_millis(300),
        }
    }
}

/// A drag over this long still flings: on the fixture's list the content coasts about as far
/// again for ~2 s, and `settle` waits for it to stop. Holding before lifting off doesn't stop the
/// coasting with `XCTest`'s synthesised touches (measured 2026-10-08). Nor does a slower drag
/// pay: below ~350 pt/s there's no fling and a scroll takes 1.9 s, but moves 4 rows against 8 in
/// 3.2 s, so it takes more time to get anywhere (measured 2026-12-17, #359).
const SWIPE_DURATION: Duration = Duration::from_millis(500);

/// How long an agent's scroll that moved nothing waits before it says so (the content is at its
/// end), instead of the whole settle timeout. A drag's effect shows at once: the content follows
/// the finger, so the first full poll after the lift already differs. 0.6 s is six polls: a list
/// that fetches more rows on reaching its end shows them within that only if the fetch is quick;
/// for a slower one the agent sees "nothing changed" and scrolls again. A run has no next
/// scroll, so its `scroll_patiently` keeps the whole timeout. At the end of the fixture's list a
/// scroll took 4.1 s with the whole timeout, 2.25 s with this (#359).
const SCROLL_UNCHANGED_WINDOW: Duration = Duration::from_millis(600);

/// As `SCROLL_UNCHANGED_WINDOW`, for typing the text a field already shows: the screen it ends on
/// is the one it started on, and the driver has waited for the keyboard, the layout's only mover
/// (#149), before it returns. What's left is an app that reacts to the edit late (validation after
/// a debounce). Taps and the other actions keep the whole timeout: a tap can wait on a network
/// call (the fixture's sign-in takes 1 s, its single-use card 3 s), and no measurement here says
/// when a change is never coming.
const RETYPE_UNCHANGED_WINDOW: Duration = Duration::from_millis(750);

const CHECKED_ALERT_WAIT: Duration = Duration::from_secs(1);

/// One app on one device, as agents and the runner see it: snapshots with refs, and actions on
/// elements of the latest snapshot (docs/device-layer/interfaces.md §1).
///
/// - Refs belong to the session (`SessionRefs`) and are never reused, so a stale ref is rejected
///   rather than mistaken for another element.
/// - Actions go by identity (an `ElementQuery` the driver re-finds), never by coordinates from a
///   snapshot, then wait for the screen to settle and report whether it changed: for input, in
///   what it shows, as a layout that only moves isn't the app answering (#149).
/// - Calls run one at a time, in arrival order (`tokio::sync::Mutex` is fair), so overlapping
///   requests (a concurrent MCP batch, a UI preview) can't interleave snapshots and refs. A
///   queued action resolves its ref against the screen at its turn; dropping a waiting call's
///   future removes it from the queue.
pub struct DeviceSession {
    app_id: String,
    driver: Arc<dyn UiDriver>,
    timing: SessionTiming,
    /// Held for a call's whole turn.
    turn: tokio::sync::Mutex<Turn>,
    /// Read outside turns too, as the Swift actor's state is between suspension points.
    committed: Mutex<CommittedState>,
}

struct Turn {
    generation: u64,
    refs: SessionRefs,
}

struct CommittedState {
    /// The snapshot refs are resolved against.
    latest: Option<Snapshot>,
    committed_at: Option<Instant>,
    is_settled: bool,
}

impl fmt::Debug for DeviceSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceSession")
            .field("app_id", &self.app_id)
            .field("timing", &self.timing)
            .finish_non_exhaustive()
    }
}

impl DeviceSession {
    pub fn new(app_id: impl Into<String>, driver: Arc<dyn UiDriver>) -> Self {
        Self::with_timing(app_id, driver, SessionTiming::default())
    }

    pub fn with_timing(
        app_id: impl Into<String>,
        driver: Arc<dyn UiDriver>,
        timing: SessionTiming,
    ) -> Self {
        Self {
            app_id: app_id.into(),
            driver,
            timing,
            turn: tokio::sync::Mutex::new(Turn {
                generation: 0,
                refs: SessionRefs::default(),
            }),
            committed: Mutex::new(CommittedState {
                latest: None,
                committed_at: None,
                is_settled: true,
            }),
        }
    }

    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    /// The snapshot refs are resolved against.
    pub fn latest(&self) -> Option<Snapshot> {
        self.state().latest.clone()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, CommittedState> {
        self.committed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes a snapshot and makes it the one refs resolve against.
    pub async fn observe(&self) -> Result<Snapshot, CrampetError> {
        let mut turn = self.turn.lock().await;
        self.take_and_commit(&mut turn).await
    }

    /// `latest` with whether it's settled and recent (committed within `reuse_window`): the
    /// screen the last action ended on, milliseconds ago, saves the step after it a snapshot.
    /// What it shows may have gone since, so it's only good for finding an element (the driver
    /// re-finds it, and refuses when it can't), never for telling that something isn't there.
    /// `None` before the first snapshot; not recent after a launch, until the next one.
    pub async fn latest_committed(&self) -> Result<Option<Committed>, CrampetError> {
        let _turn = self.turn.lock().await;
        let state = self.state();
        Ok(state.latest.clone().map(|snapshot| Committed {
            snapshot,
            is_settled: state.is_settled,
            is_recent: state
                .committed_at
                .is_some_and(|at| at.elapsed() < self.timing.reuse_window),
        }))
    }

    /// A quiet tap with no check.
    pub async fn tap(&self, r#ref: &ElementRef) -> Result<ActionReport, CrampetError> {
        self.tap_with(r#ref, Settling::Quiet, None).await
    }

    /// `check` refuses the tap by failing, given the element `ref` names at the call's turn, so
    /// the element checked is the one acted on.
    pub async fn tap_with(
        &self,
        r#ref: &ElementRef,
        settling: Settling,
        check: Option<ElementCheck<'_>>,
    ) -> Result<ActionReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        self.act(&mut turn, &ElementAction::Tap, r#ref, settling, check)
            .await
    }

    /// `check` is as `tap_with`'s.
    pub async fn long_press(
        &self,
        r#ref: &ElementRef,
        duration: Duration,
        check: Option<ElementCheck<'_>>,
    ) -> Result<ActionReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        let action = ElementAction::LongPress(duration);
        self.act(&mut turn, &action, r#ref, Settling::Quiet, check)
            .await
    }

    pub async fn fill(&self, r#ref: &ElementRef, text: &str) -> Result<ActionReport, CrampetError> {
        self.type_text(text, r#ref, true, Settling::Quiet).await
    }

    pub async fn type_text(
        &self,
        text: &str,
        r#ref: &ElementRef,
        replace: bool,
        settling: Settling,
    ) -> Result<ActionReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        let action = ElementAction::TypeText {
            text: text.to_owned(),
            replace,
        };
        self.act(&mut turn, &action, r#ref, settling, None).await
    }

    /// Taps a point of the screen, in points. Only for a flow's explicit `point` selectors
    /// (grade F): everything else is tapped by identity.
    pub async fn tap_at(
        &self,
        point: Point,
        settling: Settling,
    ) -> Result<ActionReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        let before = self.current(&mut turn).await?;
        let outcome = self
            .driver
            .act(
                &ElementAction::Tap,
                &ElementTarget::Point(point),
                &self.app_id,
                self.timing.action_timeout,
            )
            .await?;
        self.settle(&mut turn, before, Some(outcome), true, settling, None)
            .await
    }

    /// The alert-style prompt showing now, the system's or the app's own; `None` when there's
    /// none.
    pub async fn alert(&self) -> Result<Option<DeviceAlert>, CrampetError> {
        let _turn = self.turn.lock().await;
        self.driver.alert(&self.app_id, Duration::ZERO).await
    }

    /// Answers the prompt showing, waiting up to `timeout` for one, then settles. `check` refuses
    /// the answer by failing, given the prompt found in the same turn. Fails with what `check`
    /// fails with, or `ALERT_NOT_FOUND` when none shows in time.
    pub async fn handle_alert(
        &self,
        action: &AlertAction,
        timeout: Duration,
        check: Option<AlertCheck<'_>>,
    ) -> Result<ActionReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        let before = self.current(&mut turn).await?;
        if let Some(check) = check
            && let Some(alert) = self.driver.alert(&self.app_id, timeout).await?
        {
            check(&alert)?;
        }
        // A check waited already, but the prompt it saw may still be animating in: wait long
        // enough for its buttons, and no longer, so another prompt hardly gets the unchecked
        // answer.
        let wait = if check.is_none() {
            timeout
        } else {
            timeout.min(CHECKED_ALERT_WAIT)
        };
        self.driver.handle_alert(action, &self.app_id, wait).await?;
        self.settle(&mut turn, before, None, false, Settling::Quiet, None)
            .await
    }

    pub async fn hide_keyboard(&self, settling: Settling) -> Result<ActionReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        let before = self.current(&mut turn).await?;
        self.driver.hide_keyboard(&self.app_id).await?;
        self.settle(&mut turn, before, None, false, settling, None)
            .await
    }

    /// Polls the screen until `condition` holds or `timeout` passes, every `poll_interval` and
    /// never sleeping past the deadline. The last snapshot becomes `latest` whether or not the
    /// condition held. A failing `condition` ends the wait.
    pub async fn wait_until(
        &self,
        timeout: Duration,
        mut condition: impl FnMut(&Snapshot) -> Result<bool, CrampetError> + Send,
    ) -> Result<WaitReport, CrampetError> {
        self.wait_until_compared(timeout, None, |snapshot, _| condition(snapshot))
            .await
    }

    /// `wait_until` whose condition also gets the snapshot polled before it (`first`, for the
    /// first poll), to tell that something held still between two.
    pub async fn wait_until_compared(
        &self,
        timeout: Duration,
        first: Option<Snapshot>,
        mut condition: impl FnMut(&Snapshot, Option<&Snapshot>) -> Result<bool, CrampetError> + Send,
    ) -> Result<WaitReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        let before = self.latest();
        let mut previous = first;
        let deadline = Instant::now() + timeout;
        loop {
            let (snapshot, memory) = self.take_snapshot(&mut turn, true).await?;
            let held = condition(&snapshot, previous.as_ref())?;
            let now = Instant::now();
            if held || now >= deadline {
                self.commit(&mut turn, snapshot.clone(), memory, true)?;
                return Ok(WaitReport {
                    held,
                    snapshot,
                    before,
                });
            }
            previous = Some(snapshot);
            sleep(self.timing.poll_interval.min(deadline - now)).await;
        }
    }

    /// Whether the app runs, and in the foreground.
    pub async fn app_state(&self) -> Result<AppState, CrampetError> {
        let _turn = self.turn.lock().await;
        self.driver.app_state(&self.app_id).await
    }

    /// Polls until the app is in the foreground (a launch returns before the driver sees it),
    /// then for it to answer a snapshot, all within `timeout`. Fails with `APP_NOT_RUNNING` when
    /// it isn't in the foreground by then, or with `DRIVER_UNAVAILABLE` when the driver is gone.
    /// Any other snapshot failure, or none in time, is only logged: an app that crashes after
    /// launch must fail at the step that finds it gone, not in setting up.
    pub async fn wait_until_foreground(&self, timeout: Duration) -> Result<(), CrampetError> {
        let mut turn = self.turn.lock().await;
        {
            // A launch happens outside the session, and `latest` shows the app from before it.
            let mut state = self.state();
            state.committed_at = None;
            state.is_settled = true;
        }
        let deadline = Instant::now() + timeout;
        loop {
            let state = self.driver.app_state(&self.app_id).await?;
            if state == AppState::Foreground {
                return self.warm_up(&mut turn, deadline).await;
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(CrampetError::new(
                    Code::AppNotRunning,
                    format!(
                        "{} isn't in the foreground after {}: it's {state}",
                        self.app_id,
                        crate::wire::swift_duration::description(timeout)
                    ),
                ));
            }
            sleep(self.timing.poll_interval.min(deadline - now)).await;
        }
    }

    /// Takes a snapshot and discards it. A new iOS process answers only once accessibility is
    /// loaded into it, seconds after it's in the foreground (#248): waited for here, not in the
    /// next step's timeout.
    async fn warm_up(&self, turn: &mut Turn, deadline: Instant) -> Result<(), CrampetError> {
        match timeout_at(deadline, self.take_snapshot(turn, false)).await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) if error.code == Code::DriverUnavailable => return Err(error),
            Ok(Err(error)) => {
                tracing::warn!(
                    "{}'s first snapshot after launch failed: {error}",
                    self.app_id
                );
            }
            Err(_) => tracing::warn!(
                "{} didn't answer a snapshot in the time left to launch it",
                self.app_id
            ),
        }
        Ok(())
    }

    /// Scrolls one swipe so that content `direction` of what's shown comes into view, then
    /// settles. The swipe runs through the middle of `container` (an element of the latest
    /// snapshot), by default the largest scroll view on screen, else the screen. `changed` false
    /// means the content was already at that end. A raw swipe, not an action on an element, so a
    /// moved layout can't make it hit the wrong one. A scroll that moves nothing is reported
    /// after `SCROLL_UNCHANGED_WINDOW`: an agent scrolls again if it doubts it.
    pub async fn scroll(
        &self,
        direction: ScrollDirection,
        container: Option<&ElementRef>,
    ) -> Result<ActionReport, CrampetError> {
        self.scroll_with(direction, container, Some(SCROLL_UNCHANGED_WINDOW))
            .await
    }

    /// `scroll` that waits the whole settle timeout for content that shows late, however long the
    /// screen stays as it was. For a run, where a scroll that moves nothing ends the search and
    /// fails the step: there's no next scroll to find rows a list fetched at its end.
    pub async fn scroll_patiently(
        &self,
        direction: ScrollDirection,
        container: Option<&ElementRef>,
    ) -> Result<ActionReport, CrampetError> {
        self.scroll_with(direction, container, None).await
    }

    async fn scroll_with(
        &self,
        direction: ScrollDirection,
        container: Option<&ElementRef>,
        unchanged_window: Option<Duration>,
    ) -> Result<ActionReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        self.drag(
            &mut turn,
            direction,
            container,
            &|snapshot| snapshot.scroll_area(direction),
            unchanged_window,
        )
        .await
    }

    /// Swipes the way the finger moves, so `Up` is a scroll `Down`: the same gesture as
    /// `scroll`, for dismissing a sheet or revealing a row's actions rather than reading on.
    /// Through the middle of `container`, by default of the screen: not of a scroll view, which
    /// would scroll instead.
    pub async fn swipe(
        &self,
        direction: ScrollDirection,
        container: Option<&ElementRef>,
    ) -> Result<ActionReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        self.drag(
            &mut turn,
            direction.opposite(),
            container,
            &|snapshot| Rect::from(snapshot.screen),
            Some(SCROLL_UNCHANGED_WINDOW),
        )
        .await
    }

    /// One swipe through the middle of `container`, else of `area` on the latest screen, that
    /// brings in content `direction` of what's shown; then settles.
    async fn drag(
        &self,
        turn: &mut Turn,
        direction: ScrollDirection,
        container: Option<&ElementRef>,
        area: &(dyn Fn(&Snapshot) -> Rect + Send + Sync),
        unchanged_window: Option<Duration>,
    ) -> Result<ActionReport, CrampetError> {
        let before = self.current(turn).await?;
        let screen = Rect::from(before.screen);
        let frame = match container {
            Some(container) => self.element(container)?.frame,
            None => area(&before),
        };
        let Some(area) = frame.intersection(&screen) else {
            let name = container.map_or_else(|| "It".to_owned(), ToString::to_string);
            return Err(
                CrampetError::new(Code::InvalidArguments, format!("{name} is off screen"))
                    .with_hint("Scroll its parent first"),
            );
        };
        let (start, end) = scrolling::swipe(area, direction);
        self.driver.swipe(start, end, SWIPE_DURATION).await?;
        self.settle(turn, before, None, false, Settling::Quiet, unchanged_window)
            .await
    }

    /// Goes back one screen: taps the navigation bar's back button of the latest screen, else
    /// presses the platform's back button, then settles. Fails with `UNSUPPORTED` when the
    /// screen has no back button and the platform has no hardware one (iOS).
    pub async fn back(&self) -> Result<ActionReport, CrampetError> {
        let mut turn = self.turn.lock().await;
        let before = self.current(&mut turn).await?;
        if let Some(button) = before.back_button() {
            let r#ref = button.r#ref.clone();
            return self
                .act(
                    &mut turn,
                    &ElementAction::Tap,
                    &r#ref,
                    Settling::Quiet,
                    None,
                )
                .await;
        }
        self.press_hardware_back().await?;
        self.settle(&mut turn, before, None, true, Settling::Quiet, None)
            .await
    }

    async fn press_hardware_back(&self) -> Result<(), CrampetError> {
        match self.driver.press_button(DeviceButton::Back).await {
            Err(error) if error.code == Code::Unsupported => Err(CrampetError::new(
                Code::Unsupported,
                "This screen has no back button",
            )
            .with_hint("Tap its close or cancel button, or swipe it away")),
            other => other,
        }
    }

    /// A picture of the screen as a JPEG, `scale` (in (0, 1]) of its pixels. `check` refuses it
    /// by failing, given a snapshot taken in the same turn, so no action lands between the two.
    /// That snapshot doesn't become `latest`, so refs stay as they were; an app that isn't
    /// running has none, and nothing of it to check. Fails with what `check` fails with, or
    /// `UNSUPPORTED` when the driver can't capture the screen.
    pub async fn screenshot(
        &self,
        scale: f64,
        check: Option<SnapshotCheck<'_>>,
    ) -> Result<DeviceFrame, CrampetError> {
        let turn = self.turn.lock().await;
        if let Some(check) = check {
            match self
                .driver
                .full_snapshot(&self.app_id, turn.generation + 1)
                .await
            {
                Ok(snapshot) => check(&snapshot)?,
                Err(error) if error.code == Code::AppNotRunning => {}
                Err(error) => return Err(error),
            }
        }
        self.driver.screen_frame(scale).await
    }

    /// A picture of `screen` as a JPEG, while it's still the latest snapshot: `None` once a call
    /// has committed another, so a picture is never taken as one call's when another moved the
    /// device on. `check` refuses it by failing, given `screen` itself: no snapshot is taken for
    /// it. Fails with what `check` fails with, or `UNSUPPORTED` when the driver can't capture the
    /// screen.
    pub async fn screenshot_if_still(
        &self,
        scale: f64,
        screen: &Snapshot,
        check: SnapshotCheck<'_>,
    ) -> Result<Option<DeviceFrame>, CrampetError> {
        let _turn = self.turn.lock().await;
        let latest_generation = self.state().latest.as_ref().map(|latest| latest.generation);
        if latest_generation != Some(screen.generation) {
            return Ok(None);
        }
        check(screen)?;
        self.driver.screen_frame(scale).await.map(Some)
    }

    /// The node `ref` names in the latest snapshot. Fails with `INVALID_ARGS` when there's no
    /// snapshot yet or `ref` isn't in it (stale or made up), and `UNSUPPORTED` for a system
    /// surface (alerts need their own tool).
    pub fn element(&self, r#ref: &ElementRef) -> Result<ElementNode, CrampetError> {
        let state = self.state();
        let path = Self::path(state.latest.as_ref(), r#ref)?;
        if path.is_system {
            return Err(CrampetError::new(
                Code::Unsupported,
                format!("{ref} is on a system surface (an alert, a prompt or the keyboard)"),
            )
            .with_hint("System alerts can't be acted on yet"));
        }
        Ok(path.nodes[0].clone())
    }

    /// The fingerprint of the element `ref` names in the latest snapshot, system surfaces
    /// included. Its strings aren't redacted: the session doesn't know the secrets typed. Fails
    /// with `INVALID_ARGS` when there's no snapshot yet, or `ref` isn't in the latest one.
    pub fn fingerprint(&self, r#ref: &ElementRef) -> Result<ElementFingerprint, CrampetError> {
        let state = self.state();
        let path = Self::path(state.latest.as_ref(), r#ref)?;
        Ok(ElementFingerprint::from_path(&path.nodes, path.is_system))
    }

    /// `Snapshot::path` in `latest`; fails with `INVALID_ARGS` when there's none yet or `ref`
    /// isn't in it.
    fn path<'a>(
        latest: Option<&'a Snapshot>,
        r#ref: &ElementRef,
    ) -> Result<crate::elements::SnapshotPath<'a>, CrampetError> {
        let Some(latest) = latest else {
            return Err(
                CrampetError::new(Code::InvalidArguments, "There's no screen yet")
                    .with_hint("Call observe first"),
            );
        };
        latest.path(r#ref).ok_or_else(|| {
            CrampetError::new(
                Code::InvalidArguments,
                format!(
                    "{ref} isn't on the latest screen (snapshot {})",
                    latest.generation
                ),
            )
            .with_hint("Use a ref from the most recent screen, or call observe")
        })
    }

    async fn act(
        &self,
        turn: &mut Turn,
        action: &ElementAction,
        r#ref: &ElementRef,
        settling: Settling,
        check: Option<ElementCheck<'_>>,
    ) -> Result<ActionReport, CrampetError> {
        let node = self.element(r#ref)?;
        if let Some(check) = check {
            check(&node)?;
        }
        let before = self.latest();
        let Some((before, query)) = before.and_then(|before| {
            let query = before.query(&node)?;
            Some((before, query))
        }) else {
            return Err(CrampetError::new(
                Code::Unsupported,
                format!(
                    "{ref} has no identifier, label or text, so it can't be found again safely"
                ),
            )
            .with_hint("Act on a labelled element instead"));
        };
        let target = ElementTarget::Element {
            query,
            expected_frame: Some(node.frame),
        };
        let outcome = self
            .driver
            .act(action, &target, &self.app_id, self.timing.action_timeout)
            .await
            .inspect_err(|error| {
                tracing::debug!(ref = %r#ref, error_code = %error.code, "action refused");
            })?;
        let unchanged_window = Self::retypes(action, &node).then_some(RETYPE_UNCHANGED_WINDOW);
        self.settle(
            turn,
            before,
            Some(outcome),
            true,
            settling,
            unchanged_window,
        )
        .await
    }

    /// Whether `action` replaces the text `node` shows with the same text. A field that shows
    /// its placeholder doesn't hold it: an empty one reports the placeholder as its value.
    fn retypes(action: &ElementAction, node: &ElementNode) -> bool {
        let ElementAction::TypeText {
            text,
            replace: true,
        } = action
        else {
            return false;
        };
        let shown = node.value.as_ref().or(node.text.as_ref());
        shown == Some(text) && shown != node.placeholder.as_ref()
    }

    /// Polls until the screen differs from `before` (in what it shows alone, `ignoring_layout`)
    /// and two snapshots in a row agree, or until `settle_timeout`; the last snapshot becomes
    /// `latest`. With `Settling::FirstChange` it ends on the first full snapshot that differs, or
    /// at the timeout, and commits it unsettled.
    ///
    /// The first poll skips the system surfaces (20–50 ms of a snapshot on iOS): it can't be
    /// committed, as nothing came before it to agree with. Every later one has them, so `latest`
    /// always does (prompts are found on it). The second agrees with the first on the app's tree
    /// alone, which stands only while the system surfaces are as they were in `before`; when
    /// they changed, a third has to confirm them.
    async fn settle(
        &self,
        turn: &mut Turn,
        before: Snapshot,
        outcome: Option<ActionOutcome>,
        ignoring_layout: bool,
        settling: Settling,
        unchanged_window: Option<Duration>,
    ) -> Result<ActionReport, CrampetError> {
        let started = Instant::now();
        let deadline = started + self.timing.settle_timeout;
        // The screen has equalled `before` since then, if it has.
        let mut unchanged_since = Some(started);
        let has_held = |since: Option<Instant>, now: Instant| {
            unchanged_window
                .zip(since)
                .is_some_and(|(window, since)| now.duration_since(since) >= window)
        };
        if settling == Settling::FirstChange {
            loop {
                // Always with the system surfaces: it's committed as soon as it differs.
                let (snapshot, memory) = self.take_snapshot(turn, true).await?;
                let changed = !snapshot.same_content(&before, ignoring_layout);
                let now = Instant::now();
                unchanged_since = if changed {
                    None
                } else {
                    unchanged_since.or(Some(now))
                };
                if changed || now >= deadline || has_held(unchanged_since, now) {
                    self.commit(turn, snapshot.clone(), memory, false)?;
                    return Ok(ActionReport {
                        outcome,
                        changed,
                        snapshot,
                        before,
                    });
                }
                sleep(self.timing.poll_interval.min(deadline - now)).await;
            }
        }
        let mut previous: Option<(Snapshot, bool)> = None;
        loop {
            let is_full = previous.is_some() || Instant::now() >= deadline;
            // Each poll is numbered against the screen the agent saw; only the one returned is
            // kept.
            let (snapshot, memory) = self.take_snapshot(turn, is_full).await?;
            let timed_out = Instant::now() >= deadline;
            if is_full {
                let changed = !snapshot.same_content(&before, ignoring_layout);
                let settled = match &previous {
                    Some((previous, true)) => snapshot.same_content(previous, false),
                    Some((previous, false)) => {
                        snapshot.root.same_content(&previous.root, false)
                            && snapshot.same_system_surfaces(&before, false)
                    }
                    None => false,
                };
                let now = Instant::now();
                unchanged_since = if changed {
                    None
                } else {
                    unchanged_since.or(Some(now))
                };
                if (changed && settled) || timed_out || has_held(unchanged_since, now) {
                    self.commit(turn, snapshot.clone(), memory, true)?;
                    return Ok(ActionReport {
                        outcome,
                        changed,
                        snapshot,
                        before,
                    });
                }
            }
            previous = Some((snapshot, is_full));
            // A first poll that ran into the deadline is followed at once by the one to commit.
            if !timed_out {
                sleep(self.timing.poll_interval).await;
            }
        }
    }

    async fn current(&self, turn: &mut Turn) -> Result<Snapshot, CrampetError> {
        if let Some(latest) = self.latest() {
            return Ok(latest);
        }
        self.take_and_commit(turn).await
    }

    async fn take_and_commit(&self, turn: &mut Turn) -> Result<Snapshot, CrampetError> {
        let (snapshot, memory) = self.take_snapshot(turn, true).await?;
        self.commit(turn, snapshot.clone(), memory, true)?;
        Ok(snapshot)
    }

    async fn take_snapshot(
        &self,
        turn: &mut Turn,
        including_system_surfaces: bool,
    ) -> Result<(Snapshot, Memory), CrampetError> {
        turn.generation += 1;
        let snapshot = self
            .driver
            .snapshot(&self.app_id, turn.generation, including_system_surfaces)
            .await?;
        Ok(turn.refs.number(&snapshot))
    }

    /// Makes `snapshot`, taken with its system surfaces, the screen refs resolve against.
    /// Refuses one older than `latest`: with calls taking turns that can't happen, so this is a
    /// backstop against handing out refs from a stale numbering.
    fn commit(
        &self,
        turn: &mut Turn,
        snapshot: Snapshot,
        memory: Memory,
        settled: bool,
    ) -> Result<(), CrampetError> {
        let mut state = self.state();
        if let Some(latest) = &state.latest
            && snapshot.generation < latest.generation
        {
            return Err(CrampetError::new(
                Code::Internal,
                format!(
                    "Snapshot {} arrived after snapshot {} was committed",
                    snapshot.generation, latest.generation
                ),
            ));
        }
        state.latest = Some(snapshot);
        state.committed_at = Some(Instant::now());
        state.is_settled = settled;
        turn.refs.commit(memory);
        Ok(())
    }
}

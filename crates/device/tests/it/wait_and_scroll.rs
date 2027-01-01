//! `DeviceSession`'s waits (`wait_until`, `wait_until_foreground`) and `scroll`, against drivers
//! that turn pages or report app states.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_device::{
    ActionOutcome, AppState, DeviceSession, ElementAction, ElementNode, ElementRef, ElementTarget,
    Method, ScrollDirection, SessionTiming, Settling, Snapshot, Traits,
};
use crampet_device_test_support::{ScreenOnlyDriver, action_verb, stacking, ui_driver};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Point, Rect, Role, Size};
use tokio::time::Instant;

const DEFAULT_FRAME: Rect = Rect {
    x: 0.0,
    y: 100.0,
    width: 300.0,
    height: 44.0,
};

/// One element of a page; its ref is given when the page is shown.
#[derive(Clone)]
struct Node {
    role: Role,
    native_type: &'static str,
    label: Option<&'static str>,
    value: Option<&'static str>,
    placeholder: Option<&'static str>,
    frame: Rect,
    traits: Traits,
}

impl Node {
    fn button(label: &'static str) -> Node {
        Node {
            role: Role::Button,
            native_type: "Button",
            label: Some(label),
            value: None,
            placeholder: None,
            frame: DEFAULT_FRAME,
            traits: Traits::ENABLED,
        }
    }

    fn static_text(label: &'static str, frame: Rect) -> Node {
        Node {
            role: Role::StaticText,
            native_type: "StaticText",
            label: Some(label),
            value: None,
            placeholder: None,
            frame,
            traits: Traits::ENABLED,
        }
    }

    fn text(label: &'static str) -> Node {
        Self::static_text(label, DEFAULT_FRAME)
    }

    fn field(value: &'static str, placeholder: &'static str) -> Node {
        Node {
            role: Role::TextField,
            native_type: "TextField",
            label: Some("Email"),
            value: Some(value),
            placeholder: Some(placeholder),
            frame: DEFAULT_FRAME,
            traits: Traits::ENABLED,
        }
    }

    fn list(frame: Rect) -> Node {
        Node {
            role: Role::List,
            native_type: "CollectionView",
            label: None,
            value: None,
            placeholder: None,
            frame,
            traits: Traits::ENABLED | Traits::SCROLLABLE,
        }
    }
}

/// The app's elements on one screen of 400×800 points.
#[derive(Clone)]
struct Page(Vec<Node>);

impl Page {
    fn snapshot(&self, generation: u64) -> Snapshot {
        let children = self
            .0
            .iter()
            .enumerate()
            .map(|(index, node)| ElementNode {
                label: node.label.map(str::to_owned),
                value: node.value.map(str::to_owned),
                placeholder: node.placeholder.map(str::to_owned),
                text: (node.role == Role::StaticText)
                    .then(|| node.label.map(str::to_owned))
                    .flatten(),
                traits: node.traits,
                ..ElementNode::new(
                    ElementRef::new(index + 2),
                    node.role,
                    node.native_type,
                    node.frame,
                )
            })
            .collect();
        let root = ElementNode::new(
            ElementRef::new(1),
            Role::Application,
            "Application",
            Rect::new(0.0, 0.0, 400.0, 800.0),
        )
        .with_children(children);
        Snapshot {
            generation,
            app_id: "app".to_owned(),
            root,
            system: Vec::new(),
            screen: Size::new(400.0, 800.0),
            taken_at: SystemTime::now(),
        }
    }
}

fn spinner() -> Page {
    Page(vec![Node::text("Loading…")])
}

fn loaded() -> Page {
    Page(vec![Node::button("Continue")])
}

fn has(snapshot: &Snapshot, label: &str) -> bool {
    snapshot
        .root
        .pre_order()
        .iter()
        .any(|node| node.label.as_deref() == Some(label))
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Swipe {
    from: Point,
    to: Point,
}

#[derive(Clone, Copy, PartialEq)]
enum Turn {
    OnSnapshot,
    OnSwipe,
}

/// Shows its pages in turn, moving to the next on every snapshot or on every swipe, and staying
/// on the last; records swipes and actions.
struct PagedDriver {
    pages: Vec<Page>,
    turns: Turn,
    state: Mutex<PagedState>,
}

#[derive(Default)]
struct PagedState {
    page: usize,
    snapshots: usize,
    swipes: Vec<Swipe>,
    actions: Vec<String>,
}

impl PagedDriver {
    fn new(pages: Vec<Page>, turns: Turn) -> Arc<Self> {
        Arc::new(Self {
            pages,
            turns,
            state: Mutex::new(PagedState::default()),
        })
    }

    fn snapshots(&self) -> usize {
        self.state.lock().unwrap().snapshots
    }

    fn swipes(&self) -> Vec<Swipe> {
        self.state.lock().unwrap().swipes.clone()
    }

    fn actions(&self) -> Vec<String> {
        self.state.lock().unwrap().actions.clone()
    }
}

#[async_trait]
impl ScreenOnlyDriver for PagedDriver {
    async fn snapshot(
        &self,
        _app_id: &str,
        generation: u64,
        _including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        let page = {
            let mut state = self.state.lock().unwrap();
            let page = state.page;
            state.snapshots += 1;
            if self.turns == Turn::OnSnapshot {
                state.page = (state.page + 1).min(self.pages.len() - 1);
            }
            page
        };
        Ok(self.pages[page].snapshot(generation))
    }

    async fn swipe(
        &self,
        start: Point,
        end: Point,
        _duration: Duration,
    ) -> Result<(), CrampetError> {
        let mut state = self.state.lock().unwrap();
        state.swipes.push(Swipe {
            from: start,
            to: end,
        });
        if self.turns == Turn::OnSwipe {
            state.page = (state.page + 1).min(self.pages.len() - 1);
        }
        Ok(())
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        let ElementTarget::Element {
            query,
            expected_frame,
        } = target
        else {
            return Err(CrampetError::new(Code::Internal, "Only element targets"));
        };
        self.state
            .lock()
            .unwrap()
            .actions
            .push(format!("{} {query}", action_verb(action)));
        Ok(ActionOutcome {
            method: Method::Element,
            resolved_frame: *expected_frame,
            matches: 1,
        })
    }
}

/// Reports its app states in turn, staying on the last; counts how often it's asked.
struct LaunchingDriver {
    states: Vec<AppState>,
    calls: Mutex<usize>,
    snapshots: Mutex<Vec<u64>>,
    /// What each snapshot fails with, if anything, and how long it takes to answer.
    fails: Option<Code>,
    takes: Duration,
}

impl LaunchingDriver {
    fn new(states: Vec<AppState>) -> Arc<Self> {
        Self::answering(states, None, Duration::ZERO)
    }

    fn answering(states: Vec<AppState>, fails: Option<Code>, takes: Duration) -> Arc<Self> {
        Arc::new(Self {
            states,
            calls: Mutex::new(0),
            snapshots: Mutex::new(Vec::new()),
            fails,
            takes,
        })
    }

    fn asked(&self) -> usize {
        *self.calls.lock().unwrap()
    }

    /// The generations asked for.
    fn snapshots(&self) -> Vec<u64> {
        self.snapshots.lock().unwrap().clone()
    }
}

#[async_trait]
impl ScreenOnlyDriver for LaunchingDriver {
    async fn app_state(&self, _app_id: &str) -> Result<AppState, CrampetError> {
        let mut calls = self.calls.lock().unwrap();
        let state = self.states[(*calls).min(self.states.len() - 1)];
        *calls += 1;
        Ok(state)
    }

    async fn snapshot(
        &self,
        _app_id: &str,
        generation: u64,
        _including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        self.snapshots.lock().unwrap().push(generation);
        tokio::time::sleep(self.takes).await;
        match self.fails {
            Some(code) => Err(CrampetError::new(code, "no snapshot")),
            None => Ok(stacking(&[], &[], generation)),
        }
    }

    async fn act(
        &self,
        _action: &ElementAction,
        _target: &ElementTarget,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        Err(CrampetError::new(Code::Internal, "No actions"))
    }
}

fn session_on<T: ScreenOnlyDriver>(driver: &Arc<T>, timing: SessionTiming) -> DeviceSession {
    DeviceSession::with_timing("app", ui_driver(driver), timing)
}

fn timing(settle_timeout: Option<u64>, poll_interval: u64) -> SessionTiming {
    let defaults = SessionTiming::default();
    SessionTiming {
        settle_timeout: settle_timeout.map_or(defaults.settle_timeout, Duration::from_millis),
        poll_interval: Duration::from_millis(poll_interval),
        ..defaults
    }
}

#[tokio::test(start_paused = true)]
async fn a_wait_returns_the_first_screen_that_holds_and_keeps_its_refs() {
    // Given a spinner that gives way to a button
    let driver = PagedDriver::new(vec![spinner(), spinner(), loaded()], Turn::OnSnapshot);
    let session = session_on(&driver, timing(Some(50), 5));

    // When waiting for the button
    let report = session
        .wait_until(Duration::from_secs(2), |snapshot| {
            Ok(has(snapshot, "Continue"))
        })
        .await
        .unwrap();

    // Then that screen is committed, and its refs work
    assert!(report.held);
    assert_eq!(driver.snapshots(), 3);
    assert_eq!(session.latest(), Some(report.snapshot.clone()));
    let button = report.snapshot.root.children.first().unwrap();
    session.tap(&button.r#ref).await.unwrap();
    assert_eq!(driver.actions(), [r#"tap type=Button label="Continue""#]);
}

#[tokio::test(start_paused = true)]
async fn a_wait_that_times_out_reports_the_last_screen_and_keeps_its_pace() {
    // Given a spinner that stays
    let driver = PagedDriver::new(vec![spinner()], Turn::OnSnapshot);
    let session = session_on(&driver, timing(None, 10));

    // When waiting 400 ms
    let start = Instant::now();
    let report = session
        .wait_until(Duration::from_millis(400), |snapshot| {
            Ok(has(snapshot, "Continue"))
        })
        .await
        .unwrap();

    // Then the last screen is reported
    assert!(!report.held);
    assert!(has(&report.snapshot, "Loading…"));
    assert_eq!(session.latest(), Some(report.snapshot));
    assert!(start.elapsed() < Duration::from_secs(1));

    // Then it polled every 10 ms: doubling the interval (10, 20, … 160 ms) would fit seven
    assert!(driver.snapshots() > 7);
}

#[tokio::test(start_paused = true)]
async fn a_condition_that_fails_ends_the_wait() {
    // Given any screen
    let driver = PagedDriver::new(vec![spinner()], Turn::OnSnapshot);
    let session = session_on(&driver, timing(None, 5));

    // When the condition errs
    let error = session
        .wait_until(Duration::from_secs(2), |_| {
            Err(CrampetError::new(
                Code::InvalidArguments,
                "no such variable",
            ))
        })
        .await
        .unwrap_err();

    // Then the wait ends with it at once
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(driver.snapshots(), 1);
}

fn swipe(from: (f64, f64), to: (f64, f64)) -> Swipe {
    Swipe {
        from: Point::new(from.0, from.1),
        to: Point::new(to.0, to.1),
    }
}

#[tokio::test(start_paused = true)]
async fn a_scroll_swipes_through_the_largest_scroll_view_on_screen() {
    // Given a list that runs past the screen, and a smaller horizontal carousel
    let list = Node::list(Rect::new(0.0, 100.0, 400.0, 1000.0));
    let carousel = Node::list(Rect::new(0.0, 0.0, 400.0, 90.0));
    let first = Page(vec![carousel.clone(), list.clone(), Node::text("Row 1")]);
    let second = Page(vec![carousel, list, Node::text("Row 9")]);
    let driver = PagedDriver::new(vec![first, second], Turn::OnSwipe);
    let session = session_on(&driver, timing(Some(200), 5));
    session.observe().await.unwrap();

    // When scrolling down
    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();
    assert!(report.changed);
    assert!(has(&report.snapshot, "Row 9"));

    // Then it swipes 70% to 30% of the list's visible part (y 100…800)
    assert_eq!(driver.swipes(), [swipe((200.0, 590.0), (200.0, 310.0))]);

    // When scrolling left on the last page
    let back = session.scroll(ScrollDirection::Left, None).await.unwrap();

    // Then nothing moved, and the wider carousel was swiped, 30% to 70%
    assert!(!back.changed, "Last page: the content didn't move");
    assert_eq!(
        driver.swipes().last(),
        Some(&swipe((120.0, 45.0), (280.0, 45.0)))
    );
}

#[tokio::test(start_paused = true)]
async fn a_scroll_uses_the_named_element_or_else_the_screen() {
    // Given a screen with no scroll view
    let row = Node::static_text("Row 1", Rect::new(0.0, 200.0, 400.0, 100.0));
    let driver = PagedDriver::new(vec![Page(vec![row])], Turn::OnSwipe);
    let session = session_on(&driver, timing(Some(50), 5));
    let screen = session.observe().await.unwrap();

    // When / Then the screen is swiped
    session.scroll(ScrollDirection::Up, None).await.unwrap();
    assert_eq!(driver.swipes(), [swipe((200.0, 240.0), (200.0, 560.0))]);

    // When / Then a named element is swiped
    session
        .scroll(ScrollDirection::Down, Some(&screen.root.children[0].r#ref))
        .await
        .unwrap();
    assert_eq!(
        driver.swipes().last(),
        Some(&swipe((200.0, 270.0), (200.0, 230.0)))
    );
}

async fn is_settled(session: &DeviceSession) -> Option<bool> {
    session
        .latest_committed()
        .await
        .unwrap()
        .map(|committed| committed.is_settled)
}

#[tokio::test(start_paused = true)]
async fn first_change_ends_on_the_first_screen_that_differs_and_commits_it_unsettled() {
    // Given a screen that turns on every snapshot
    let start = Page(vec![Node::button("Go")]);
    let moving = Page(vec![Node::button("Go"), Node::text("Loading")]);
    let other = Page(vec![
        Node::button("Go"),
        Node::text("Loading"),
        Node::text("…"),
    ]);
    // The observe shows the first page, the tap's polls the ones after.
    let driver = PagedDriver::new(vec![start.clone(), start, moving, other], Turn::OnSnapshot);
    let session = session_on(&driver, timing(Some(2000), 5));
    let screen = session.observe().await.unwrap();
    assert_eq!(is_settled(&session).await, Some(true));

    // When tapping for the first change
    let report = session
        .tap_with(&screen.root.children[0].r#ref, Settling::FirstChange, None)
        .await
        .unwrap();

    // Then it didn't wait for a second snapshot to agree
    assert!(report.changed);
    assert!(has(&report.snapshot, "Loading"));
    assert!(
        !has(&report.snapshot, "…"),
        "it didn't wait for a second snapshot to agree"
    );
    assert_eq!(driver.snapshots(), 3);
    assert_eq!(session.latest(), Some(report.snapshot));
    assert_eq!(is_settled(&session).await, Some(false));

    // When / Then the next observe is settled
    let observed = session.observe().await.unwrap();
    let committed = session.latest_committed().await.unwrap().unwrap();
    assert_eq!(committed.snapshot, observed);
    assert!(committed.is_settled);
}

#[tokio::test(start_paused = true)]
async fn first_change_times_out_on_a_screen_that_never_changes() {
    // Given a screen that never changes
    let driver = PagedDriver::new(vec![Page(vec![Node::button("Go")])], Turn::OnSnapshot);
    let session = session_on(&driver, timing(Some(100), 10));
    let screen = session.observe().await.unwrap();

    // When tapping for the first change
    let start = Instant::now();
    let report = session
        .tap_with(&screen.root.children[0].r#ref, Settling::FirstChange, None)
        .await
        .unwrap();

    // Then it waits out the timeout
    assert!(!report.changed);
    assert!(start.elapsed() >= Duration::from_millis(100));
    assert_eq!(is_settled(&session).await, Some(false));
}

#[tokio::test(start_paused = true)]
async fn a_wait_can_compare_a_snapshot_with_the_one_before() {
    // Given a row that moves, then rests
    let row = |y: f64| {
        Page(vec![Node::static_text(
            "Row",
            Rect::new(0.0, y, 100.0, 44.0),
        )])
    };
    let frames = [100.0, 120.0, 140.0, 140.0, 140.0].map(row).to_vec();
    let driver = PagedDriver::new(frames, Turn::OnSnapshot);
    let session = session_on(&driver, timing(None, 5));

    // When waiting for two equal frames
    let first_frame = |snapshot: &Snapshot| snapshot.root.children.first().map(|node| node.frame);
    let report = session
        .wait_until_compared(Duration::from_secs(2), None, |snapshot, previous| {
            Ok(previous.is_some_and(|previous| first_frame(previous) == first_frame(snapshot)))
        })
        .await
        .unwrap();

    // Then the first poll had nothing to compare with
    assert!(report.held);
    assert_eq!(
        driver.snapshots(),
        4,
        "the first poll has nothing to compare with"
    );

    // When / Then a seeded previous snapshot can hold at once
    let seed = row(140.0);
    let seeded_driver = PagedDriver::new(vec![seed.clone()], Turn::OnSnapshot);
    let seeded = session_on(&seeded_driver, timing(None, 5))
        .wait_until_compared(
            Duration::from_secs(2),
            Some(seed.snapshot(0)),
            |snapshot, previous| {
                Ok(previous.is_some_and(|previous| first_frame(previous) == first_frame(snapshot)))
            },
        )
        .await
        .unwrap();
    assert!(seeded.held);
}

#[tokio::test(start_paused = true)]
async fn a_launch_waits_for_the_foreground_and_warms_up_once() {
    // Given an app still launching
    let driver = LaunchingDriver::new(vec![
        AppState::NotRunning,
        AppState::Background,
        AppState::Foreground,
    ]);
    let session = session_on(&driver, timing(None, 5));

    // When waiting for it
    session
        .wait_until_foreground(Duration::from_secs(2))
        .await
        .unwrap();

    // Then one warm-up snapshot is taken, and not kept
    assert_eq!(driver.asked(), 3);
    assert_eq!(driver.snapshots(), [1], "a warm-up, once it's in front");
    assert_eq!(session.latest(), None, "the warm-up isn't kept");

    // Then each snapshot has its own generation
    assert_eq!(session.app_state().await.unwrap(), AppState::Foreground);
    session.observe().await.unwrap();
    assert_eq!(driver.snapshots(), [1, 2], "each has its own generation");
}

#[tokio::test(start_paused = true)]
async fn only_a_gone_driver_fails_the_launch_from_the_warm_up() {
    for (code, fails) in [
        (Code::Internal, None),
        // The app crashing: the next step's to report.
        (Code::AppNotRunning, None),
        (Code::DriverUnavailable, Some(Code::DriverUnavailable)),
    ] {
        // Given a warm-up snapshot that fails
        let driver =
            LaunchingDriver::answering(vec![AppState::Foreground], Some(code), Duration::ZERO);
        let session = session_on(&driver, timing(None, 5));

        // When launching
        let launched = session.wait_until_foreground(Duration::from_secs(2)).await;

        // Then only a driver that is gone fails it, after one look
        assert_eq!(launched.err().map(|error| error.code), fails, "{code}");
        assert_eq!(driver.snapshots(), [1], "{code}");
        assert_eq!(session.latest(), None, "{code}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_slow_warm_up_is_cut_at_the_timeout() {
    // Given a snapshot that takes a minute
    let driver = LaunchingDriver::answering(
        vec![AppState::Background, AppState::Foreground],
        None,
        Duration::from_secs(60),
    );
    let session = session_on(&driver, timing(None, 5));

    // When waiting 2 s for the foreground
    let start = Instant::now();
    session
        .wait_until_foreground(Duration::from_secs(2))
        .await
        .unwrap();

    // Then the launch succeeds at the timeout
    assert_eq!(start.elapsed(), Duration::from_secs(2));
    assert_eq!(driver.snapshots(), [1]);
}

#[tokio::test(start_paused = true)]
async fn a_launch_makes_the_latest_snapshot_old() {
    let driver = LaunchingDriver::new(vec![AppState::Foreground]);
    let session = session_on(
        &driver,
        SessionTiming {
            reuse_window: Duration::from_secs(60),
            ..timing(None, 5)
        },
    );

    // Given it was just observed
    let before = session.observe().await.unwrap();
    let recent = |committed: Option<crampet_device::Committed>| {
        committed.and_then(|committed| committed.recent().cloned())
    };
    assert_eq!(
        recent(session.latest_committed().await.unwrap()),
        Some(before.clone())
    );

    // When the app is launched
    session
        .wait_until_foreground(Duration::from_secs(2))
        .await
        .unwrap();

    // Then it isn't recent, but refs still resolve against it
    assert_eq!(recent(session.latest_committed().await.unwrap()), None);
    assert_eq!(
        session.latest(),
        Some(before),
        "refs still resolve against it"
    );
}

#[tokio::test(start_paused = true)]
async fn an_app_that_stays_in_the_background_is_not_running() {
    // Given an app that never comes forward
    let driver = LaunchingDriver::new(vec![AppState::Background]);
    let session = session_on(&driver, timing(None, 5));

    // When waiting
    let error = session
        .wait_until_foreground(Duration::from_millis(50))
        .await
        .unwrap_err();

    // Then it is not running
    assert_eq!(error.code, Code::AppNotRunning);
    // Swift's `Duration.description`, as the message quotes it.
    assert_eq!(
        error.message,
        "app isn't in the foreground after 0.05 seconds: it's background"
    );
}

/// `n` copies of `page` first (the observe and the polls before the screen moves), then `rest`.
fn after(n: usize, page: &Page, rest: Vec<Page>) -> Vec<Page> {
    let mut pages = vec![page.clone(); n];
    pages.extend(rest);
    pages
}

fn rows(label: &'static str) -> Page {
    Page(vec![
        Node::list(Rect::new(0.0, 100.0, 400.0, 700.0)),
        Node::text(label),
    ])
}

#[tokio::test(start_paused = true)]
async fn a_scroll_that_moves_nothing_ends_at_the_window_not_the_timeout() {
    // Given the end of a list
    let driver = PagedDriver::new(vec![rows("End")], Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    // When scrolling
    let start = Instant::now();
    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();

    // Then it ends after the window
    assert!(!report.changed);
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(600), "{took:?}");
    assert!(took < Duration::from_millis(1000), "{took:?}");
}

#[tokio::test(start_paused = true)]
async fn a_scroll_whose_content_shows_late_inside_the_window_is_seen() {
    // Given a snapshot every 100 ms, the first six of which show the old rows
    let old = rows("Row 1");
    let driver = PagedDriver::new(after(6, &old, vec![rows("Row 9")]), Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    // When scrolling
    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();

    // Then the new rows are seen
    assert!(report.changed);
    assert!(has(&report.snapshot, "Row 9"));
}

#[tokio::test(start_paused = true)]
async fn a_list_that_keeps_moving_is_not_cut_short() {
    // Given a list still for 300 ms, then moving for 2 s (longer than the window)
    let old = rows("Row 0");
    let moving: Vec<Page> = (1..=20)
        .map(|i| rows(Box::leak(format!("Row {i}").into_boxed_str())))
        .collect();
    let driver = PagedDriver::new(after(4, &old, moving), Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    // When scrolling
    let start = Instant::now();
    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();

    // Then it ends where the list stops
    assert!(report.changed);
    assert!(has(&report.snapshot, "Row 20"), "ended on the way");
    assert!(start.elapsed() >= Duration::from_millis(2000));
}

#[tokio::test(start_paused = true)]
async fn a_screen_that_bounces_back_restarts_the_window() {
    // Given a screen that moves for one poll, then is as it was
    let old = rows("Row 1");
    let pages = vec![old.clone(), old.clone(), rows("Row 2"), old.clone()];
    let driver = PagedDriver::new(pages, Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    // When scrolling
    let start = Instant::now();
    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();

    // Then the window counts from the bounce
    assert!(!report.changed);
    assert!(start.elapsed() >= Duration::from_millis(700));
}

async fn type_into(page: Page, text: &str, settling: Settling) -> (bool, Duration) {
    let driver = PagedDriver::new(vec![page], Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    let screen = session.observe().await.unwrap();
    let field = screen.root.children[0].r#ref.clone();
    let start = Instant::now();
    let report = session
        .type_text(text, &field, true, settling)
        .await
        .unwrap();
    (report.changed, start.elapsed())
}

#[tokio::test(start_paused = true)]
async fn typing_what_a_field_shows_ends_at_the_window_not_the_timeout() {
    // Given a field already holding the text, with either settling
    for settling in [Settling::Quiet, Settling::FirstChange] {
        // When typing it
        let (changed, took) =
            type_into(Page(vec![Node::field("a@b.c", "Email")]), "a@b.c", settling).await;

        // Then it ends after the window
        assert!(!changed);
        assert!(took >= Duration::from_millis(750), "{took:?}");
        assert!(took < Duration::from_millis(1200), "{took:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn typing_over_a_placeholder_or_an_idle_tap_waits_the_whole_timeout() {
    // When / Then typing a placeholder's text isn't typing what the field holds
    // (an empty field's value is its placeholder)
    let (_, took) = type_into(
        Page(vec![Node::field("Email", "Email")]),
        "Email",
        Settling::Quiet,
    )
    .await;
    assert!(took >= Duration::from_secs(3), "{took:?}");

    // When / Then a tap that changes nothing waits too
    let driver = PagedDriver::new(vec![loaded()], Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    let screen = session.observe().await.unwrap();
    let start = Instant::now();
    let report = session.tap(&screen.root.children[0].r#ref).await.unwrap();
    assert!(!report.changed);
    assert!(start.elapsed() >= Duration::from_secs(3));
}

#[tokio::test(start_paused = true)]
async fn a_patient_scroll_waits_the_whole_timeout() {
    // Given rows that show 1.5 s after the lift: past the window, inside the timeout
    let old = rows("Row 1");
    let driver = PagedDriver::new(after(16, &old, vec![rows("Row 9")]), Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    // When / Then a patient scroll sees them
    let report = session
        .scroll_patiently(ScrollDirection::Down, None)
        .await
        .unwrap();
    assert!(report.changed);
    assert!(has(&report.snapshot, "Row 9"));

    // When / Then at the end of a list it waits it all
    let driver = PagedDriver::new(vec![rows("End")], Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();
    let start = Instant::now();
    let report = session
        .scroll_patiently(ScrollDirection::Down, None)
        .await
        .unwrap();
    assert!(!report.changed);
    assert!(start.elapsed() >= Duration::from_secs(3));
}

//! `DeviceSession`'s waits
//! (`wait_until`, `wait_until_foreground`) and `scroll`, against drivers that turn pages or
//! report app states.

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

#[tokio::test]
async fn wait_returns_the_first_screen_that_holds_and_keeps_its_refs() {
    let driver = PagedDriver::new(vec![spinner(), spinner(), loaded()], Turn::OnSnapshot);
    let session = session_on(&driver, timing(Some(50), 5));
    let report = session
        .wait_until(Duration::from_secs(2), |snapshot| {
            Ok(has(snapshot, "Continue"))
        })
        .await
        .unwrap();

    assert!(report.held);
    assert_eq!(driver.snapshots(), 3);
    assert_eq!(session.latest(), Some(report.snapshot.clone()));
    let button = report.snapshot.root.children.first().unwrap();
    session.tap(&button.r#ref).await.unwrap();
    assert_eq!(driver.actions(), [r#"tap type=Button label="Continue""#]);
}

#[tokio::test]
async fn a_wait_that_times_out_reports_the_last_screen_and_keeps_its_pace() {
    let driver = PagedDriver::new(vec![spinner()], Turn::OnSnapshot);
    let session = session_on(&driver, timing(None, 10));
    let start = Instant::now();
    let report = session
        .wait_until(Duration::from_millis(400), |snapshot| {
            Ok(has(snapshot, "Continue"))
        })
        .await
        .unwrap();

    assert!(!report.held);
    assert!(has(&report.snapshot, "Loading…"));
    assert_eq!(session.latest(), Some(report.snapshot));
    assert!(start.elapsed() < Duration::from_secs(1));
    // Up to forty polls 10 ms apart; doubling the interval (10, 20, … 160 ms) would fit seven.
    assert!(driver.snapshots() > 7);
}

#[tokio::test]
async fn a_throwing_condition_ends_the_wait() {
    let driver = PagedDriver::new(vec![spinner()], Turn::OnSnapshot);
    let session = session_on(&driver, timing(None, 5));
    let error = session
        .wait_until(Duration::from_secs(2), |_| {
            Err(CrampetError::new(
                Code::InvalidArguments,
                "no such variable",
            ))
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(driver.snapshots(), 1);
}

fn swipe(from: (f64, f64), to: (f64, f64)) -> Swipe {
    Swipe {
        from: Point::new(from.0, from.1),
        to: Point::new(to.0, to.1),
    }
}

#[tokio::test]
async fn scroll_swipes_through_the_largest_scroll_view_on_screen() {
    // A list that runs past the bottom of the screen, and a smaller horizontal carousel.
    let list = Node::list(Rect::new(0.0, 100.0, 400.0, 1000.0));
    let carousel = Node::list(Rect::new(0.0, 0.0, 400.0, 90.0));
    let first = Page(vec![carousel.clone(), list.clone(), Node::text("Row 1")]);
    let second = Page(vec![carousel, list, Node::text("Row 9")]);
    let driver = PagedDriver::new(vec![first, second], Turn::OnSwipe);
    let session = session_on(&driver, timing(Some(200), 5));
    session.observe().await.unwrap();

    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();
    assert!(report.changed);
    assert!(has(&report.snapshot, "Row 9"));
    // The list's visible part is y 100…800: from 70% (590) to 30% (310), down the middle.
    assert_eq!(driver.swipes(), [swipe((200.0, 590.0), (200.0, 310.0))]);

    let back = session.scroll(ScrollDirection::Left, None).await.unwrap();
    assert!(!back.changed, "Last page: the content didn't move");
    // Left and right prefer the wider carousel: from 30% to 70% across it.
    assert_eq!(
        driver.swipes().last(),
        Some(&swipe((120.0, 45.0), (280.0, 45.0)))
    );
}

#[tokio::test]
async fn scroll_uses_the_named_container_or_else_the_screen() {
    let row = Node::static_text("Row 1", Rect::new(0.0, 200.0, 400.0, 100.0));
    let driver = PagedDriver::new(vec![Page(vec![row])], Turn::OnSwipe);
    let session = session_on(&driver, timing(Some(50), 5));
    let screen = session.observe().await.unwrap();

    session.scroll(ScrollDirection::Up, None).await.unwrap();
    assert_eq!(driver.swipes(), [swipe((200.0, 240.0), (200.0, 560.0))]);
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

#[tokio::test]
async fn first_change_ends_on_the_first_screen_that_differs_and_commits_it_unsettled() {
    let start = Page(vec![Node::button("Go")]);
    let moving = Page(vec![Node::button("Go"), Node::text("Loading")]);
    let other = Page(vec![
        Node::button("Go"),
        Node::text("Loading"),
        Node::text("…"),
    ]);
    // Turns on every snapshot: the observe shows the first, the tap's polls the second and
    // third.
    let driver = PagedDriver::new(vec![start.clone(), start, moving, other], Turn::OnSnapshot);
    let session = session_on(&driver, timing(Some(2000), 5));
    let screen = session.observe().await.unwrap();
    assert_eq!(is_settled(&session).await, Some(true));

    let report = session
        .tap_with(&screen.root.children[0].r#ref, Settling::FirstChange, None)
        .await
        .unwrap();
    assert!(report.changed);
    assert!(has(&report.snapshot, "Loading"));
    assert!(
        !has(&report.snapshot, "…"),
        "it didn't wait for a second snapshot to agree"
    );
    assert_eq!(driver.snapshots(), 3);
    assert_eq!(session.latest(), Some(report.snapshot));
    assert_eq!(is_settled(&session).await, Some(false));

    let observed = session.observe().await.unwrap();
    let committed = session.latest_committed().await.unwrap().unwrap();
    assert_eq!(committed.snapshot, observed);
    assert!(committed.is_settled);
}

#[tokio::test]
async fn first_change_times_out_on_a_screen_that_never_changes() {
    let driver = PagedDriver::new(vec![Page(vec![Node::button("Go")])], Turn::OnSnapshot);
    let session = session_on(&driver, timing(Some(100), 10));
    let screen = session.observe().await.unwrap();

    let start = Instant::now();
    let report = session
        .tap_with(&screen.root.children[0].r#ref, Settling::FirstChange, None)
        .await
        .unwrap();
    assert!(!report.changed);
    assert!(start.elapsed() >= Duration::from_millis(100));
    assert_eq!(is_settled(&session).await, Some(false));
}

#[tokio::test]
async fn wait_until_can_compare_a_snapshot_with_the_one_before() {
    let row = |y: f64| {
        Page(vec![Node::static_text(
            "Row",
            Rect::new(0.0, y, 100.0, 44.0),
        )])
    };
    let frames = [100.0, 120.0, 140.0, 140.0, 140.0].map(row).to_vec();
    let driver = PagedDriver::new(frames, Turn::OnSnapshot);
    let session = session_on(&driver, timing(None, 5));
    let first_frame = |snapshot: &Snapshot| snapshot.root.children.first().map(|node| node.frame);
    let report = session
        .wait_until_compared(Duration::from_secs(2), None, |snapshot, previous| {
            Ok(previous.is_some_and(|previous| first_frame(previous) == first_frame(snapshot)))
        })
        .await
        .unwrap();
    assert!(report.held);
    assert_eq!(
        driver.snapshots(),
        4,
        "the first poll has nothing to compare with"
    );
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

#[tokio::test]
async fn waits_for_the_app_to_come_to_the_foreground() {
    let driver = LaunchingDriver::new(vec![
        AppState::NotRunning,
        AppState::Background,
        AppState::Foreground,
    ]);
    let session = session_on(&driver, timing(None, 5));
    session
        .wait_until_foreground(Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(driver.asked(), 3);
    assert_eq!(driver.snapshots(), [1], "a warm-up, once it's in front");
    assert_eq!(session.latest(), None, "the warm-up isn't kept");
    assert_eq!(session.app_state().await.unwrap(), AppState::Foreground);
    session.observe().await.unwrap();
    assert_eq!(driver.snapshots(), [1, 2], "each has its own generation");
}

#[tokio::test]
async fn a_warm_up_that_fails_doesnt_fail_the_launch() {
    // APP_NOT_RUNNING is the app crashing: the next step's to report.
    for code in [Code::Internal, Code::AppNotRunning] {
        let driver =
            LaunchingDriver::answering(vec![AppState::Foreground], Some(code), Duration::ZERO);
        let session = session_on(&driver, timing(None, 5));
        session
            .wait_until_foreground(Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(driver.snapshots(), [1]);
        assert_eq!(session.latest(), None);
    }
}

#[tokio::test]
async fn a_warm_up_passes_on_that_the_driver_is_gone() {
    let driver = LaunchingDriver::answering(
        vec![AppState::Foreground],
        Some(Code::DriverUnavailable),
        Duration::ZERO,
    );
    let session = session_on(&driver, timing(None, 5));
    let error = session
        .wait_until_foreground(Duration::from_secs(2))
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::DriverUnavailable);
}

#[tokio::test(start_paused = true)]
async fn a_slow_warm_up_is_cut_at_the_timeout() {
    let driver = LaunchingDriver::answering(
        vec![AppState::Background, AppState::Foreground],
        None,
        Duration::from_secs(60),
    );
    let session = session_on(&driver, timing(None, 5));
    let start = Instant::now();
    session
        .wait_until_foreground(Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(start.elapsed(), Duration::from_secs(2));
    assert_eq!(driver.snapshots(), [1]);
}

#[tokio::test]
async fn a_launch_makes_the_latest_snapshot_old() {
    let driver = LaunchingDriver::new(vec![AppState::Foreground]);
    let session = session_on(
        &driver,
        SessionTiming {
            reuse_window: Duration::from_secs(60),
            ..timing(None, 5)
        },
    );
    let before = session.observe().await.unwrap();
    let recent = |committed: Option<crampet_device::Committed>| {
        committed.and_then(|committed| committed.recent().cloned())
    };
    assert_eq!(
        recent(session.latest_committed().await.unwrap()),
        Some(before.clone())
    );

    session
        .wait_until_foreground(Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(recent(session.latest_committed().await.unwrap()), None);
    assert_eq!(
        session.latest(),
        Some(before),
        "refs still resolve against it"
    );
}

#[tokio::test]
async fn an_app_that_stays_in_the_background_is_not_running() {
    let driver = LaunchingDriver::new(vec![AppState::Background]);
    let session = session_on(&driver, timing(None, 5));
    let error = session
        .wait_until_foreground(Duration::from_millis(50))
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::AppNotRunning);
    assert!(
        error.message.ends_with("it's background"),
        "{}",
        error.message
    );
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
    let driver = PagedDriver::new(vec![rows("End")], Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    let start = Instant::now();
    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();
    assert!(!report.changed);
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(600), "{took:?}");
    assert!(took < Duration::from_millis(1000), "{took:?}");
}

#[tokio::test(start_paused = true)]
async fn a_scroll_whose_content_shows_late_inside_the_window_is_seen() {
    // One snapshot every 100 ms: the observe, then five that still show the old rows, then the
    // new ones, which agree with the next.
    let old = rows("Row 1");
    let driver = PagedDriver::new(after(6, &old, vec![rows("Row 9")]), Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();
    assert!(report.changed);
    assert!(has(&report.snapshot, "Row 9"));
}

#[tokio::test(start_paused = true)]
async fn a_list_that_keeps_moving_is_not_cut_short() {
    // Still for 300 ms, then a new screen every poll for 2 s (longer than the window), then
    // still.
    let old = rows("Row 0");
    let moving: Vec<Page> = (1..=20)
        .map(|i| rows(Box::leak(format!("Row {i}").into_boxed_str())))
        .collect();
    let driver = PagedDriver::new(after(4, &old, moving), Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    let start = Instant::now();
    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();
    assert!(report.changed);
    assert!(has(&report.snapshot, "Row 20"), "ended on the way");
    assert!(start.elapsed() >= Duration::from_millis(2000));
}

#[tokio::test(start_paused = true)]
async fn a_screen_that_comes_back_to_what_it_was_restarts_the_window() {
    // Bounces: moves for one poll, then is as it was.
    let old = rows("Row 1");
    let pages = vec![old.clone(), old.clone(), rows("Row 2"), old.clone()];
    let driver = PagedDriver::new(pages, Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    let start = Instant::now();
    let report = session.scroll(ScrollDirection::Down, None).await.unwrap();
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
    for settling in [Settling::Quiet, Settling::FirstChange] {
        let (changed, took) =
            type_into(Page(vec![Node::field("a@b.c", "Email")]), "a@b.c", settling).await;
        assert!(!changed);
        assert!(took >= Duration::from_millis(750), "{took:?}");
        assert!(took < Duration::from_millis(1200), "{took:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn typing_over_a_placeholder_or_a_tap_that_changes_nothing_waits_the_whole_timeout() {
    // An empty field's value is its placeholder: typing that text isn't typing what it holds.
    let (_, took) = type_into(
        Page(vec![Node::field("Email", "Email")]),
        "Email",
        Settling::Quiet,
    )
    .await;
    assert!(took >= Duration::from_secs(3), "{took:?}");

    let driver = PagedDriver::new(vec![loaded()], Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    let screen = session.observe().await.unwrap();
    let start = Instant::now();
    let report = session.tap(&screen.root.children[0].r#ref).await.unwrap();
    assert!(!report.changed);
    assert!(start.elapsed() >= Duration::from_secs(3));
}

#[tokio::test(start_paused = true)]
async fn a_patient_scroll_waits_the_whole_timeout_for_content_that_shows_late() {
    // The rows show 1.5 s after the lift: past the agent's window, inside the timeout.
    let old = rows("Row 1");
    let driver = PagedDriver::new(after(16, &old, vec![rows("Row 9")]), Turn::OnSnapshot);
    let session = session_on(&driver, SessionTiming::default());
    session.observe().await.unwrap();

    let report = session
        .scroll_patiently(ScrollDirection::Down, None)
        .await
        .unwrap();
    assert!(report.changed);
    assert!(has(&report.snapshot, "Row 9"));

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

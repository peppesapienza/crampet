//! `DeviceSession` and identity queries against a scripted `UiDriver`. The test that ref numbers
//! never go backwards reads the crate-private `SessionRefs`, so it's a unit test in
//! `src/session/refs.rs`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{
    ActionOutcome, DeviceSession, ElementAction, ElementRef, ElementTarget, SessionTiming, Snapshot,
};
use crampet_device_test_support::{
    Element, ScreenOnlyDriver, ScriptedDriver, session, stacking, ui_driver,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Rect, Role};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep, timeout};

fn welcome() -> Vec<Element> {
    vec![
        Element::new(Role::StaticText, "Other").label("Welcome"),
        Element::new(Role::Button, "Button")
            .identifier("welcome.signIn")
            .label("Sign in"),
        Element::new(Role::Button, "Button").label("Create account"),
    ]
}

fn sign_in() -> Vec<Element> {
    vec![
        Element::new(Role::TextField, "TextField")
            .identifier("signIn.email")
            .placeholder("Email"),
        Element::new(Role::Button, "Button").label("Continue"),
    ]
}

fn scripted(screens: Vec<Vec<Element>>) -> Arc<ScriptedDriver> {
    Arc::new(ScriptedDriver::new(screens))
}

fn on(driver: &Arc<ScriptedDriver>) -> DeviceSession {
    session(ui_driver(driver), Duration::from_millis(200))
}

fn refs(snapshot: &Snapshot) -> Vec<ElementRef> {
    snapshot
        .root
        .children
        .iter()
        .map(|node| node.r#ref.clone())
        .collect()
}

#[test]
fn a_query_uses_the_identifier_else_type_and_label_else_nothing() {
    // Given elements with and without identities, two of them alike
    let snapshot = stacking(
        &[
            Element::new(Role::Button, "Button")
                .identifier("pay")
                .label("Pay"),
            Element::new(Role::Button, "Button").label("Cancel"),
            Element::new(Role::StaticText, "StaticText").label("Cancel"),
            Element::new(Role::Button, "Button").label("Row"),
            Element::new(Role::Button, "Button").label("Row"),
            Element::new(Role::Image, "Image"),
        ],
        &[],
        1,
    );

    // When querying each
    let nodes = &snapshot.root.children;
    let query = |index: usize| snapshot.query(&nodes[index]).map(|q| q.to_string());

    // Then the strongest identity is used, with an index only for twins
    assert_eq!(query(0).as_deref(), Some(r#"identifier="pay""#));
    assert_eq!(query(1).as_deref(), Some(r#"type=Button label="Cancel""#));
    assert_eq!(
        query(2).as_deref(),
        Some(r#"type=StaticText label="Cancel""#)
    );
    assert_eq!(
        query(4).as_deref(),
        Some(r#"type=Button label="Row" index=1"#)
    );
    assert_eq!(query(5), None);
}

#[tokio::test(start_paused = true)]
async fn unchanged_elements_keep_their_refs() {
    // Given a screen that stays the same
    let session = on(&scripted(vec![welcome()]));

    // When observing it twice
    let first = session.observe().await.unwrap();
    let second = session.observe().await.unwrap();

    // Then the refs are the same
    assert_eq!(
        refs(&first),
        [ElementRef::new(2), ElementRef::new(3), ElementRef::new(4)]
    );
    assert_eq!(refs(&second), refs(&first));
}

#[tokio::test(start_paused = true)]
async fn the_ref_of_an_element_that_left_is_refused() {
    // Given a tap that changed the screen
    let driver = scripted(vec![welcome(), sign_in()]);
    let session = on(&driver);
    let welcome = session.observe().await.unwrap();
    let create_account = welcome.root.children[2].r#ref.clone();
    session.tap(&welcome.root.children[1].r#ref).await.unwrap();

    // When tapping a ref from the old one
    let error = session.tap(&create_account).await.unwrap_err();

    // Then it is stale, and the driver is not asked
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(driver.actions().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn batched_actions_on_untouched_elements_work() {
    // Given a form whose keyboard shows once the email is filled
    let mut with_keyboard = sign_in();
    with_keyboard.push(Element::new(Role::Keyboard, "Keyboard"));
    let driver = scripted(vec![sign_in(), with_keyboard.clone(), with_keyboard]);
    let session = on(&driver);
    let screen = session.observe().await.unwrap();
    let (email, continue_button) = (
        &screen.root.children[0].r#ref,
        &screen.root.children[1].r#ref,
    );

    // When filling it, then tapping a button ref from before
    let first = session.fill(email, "qa@example.com").await.unwrap();
    session.tap(continue_button).await.unwrap();

    // Then both reach the driver, and the text replaces the old one
    assert!(first.changed);
    assert_eq!(driver.actions().len(), 2);
    assert!(driver.actions()[0].starts_with(r#"type "qa@example.com" (replace) identifier="#));
}

#[tokio::test(start_paused = true)]
async fn the_same_identity_elsewhere_is_a_new_element() {
    // Given a "Continue" that sits lower on the next screen
    let next = vec![
        Element::new(Role::StaticText, "StaticText").label("Done"),
        Element::new(Role::StaticText, "StaticText").label("All set"),
        sign_in()[1].clone(),
    ];
    let driver = scripted(vec![sign_in(), next]);
    let session = on(&driver);
    let screen = session.observe().await.unwrap();
    let continue_button = screen.root.children[1].r#ref.clone();

    // When tapping brings that screen up
    let report = session.tap(&continue_button).await.unwrap();

    // Then it has a new ref
    assert_ne!(report.snapshot.root.children[2].r#ref, continue_button);
}

#[tokio::test(start_paused = true)]
async fn a_tap_acts_by_identity_and_returns_the_settled_screen() {
    // Given the welcome screen
    let driver = scripted(vec![welcome(), sign_in()]);
    let session = on(&driver);
    let screen = session.observe().await.unwrap();
    let sign_in_button = &screen.root.children[1];

    // When tapping Sign in
    let report = session.tap(&sign_in_button.r#ref).await.unwrap();

    // Then the next screen is committed, and the driver got identity and frame
    assert!(report.changed);
    let identifiers: Vec<&str> = report
        .snapshot
        .root
        .children
        .iter()
        .filter_map(|node| node.identifier.as_deref())
        .collect();
    assert_eq!(identifiers, ["signIn.email"]);
    assert_eq!(session.latest(), Some(report.snapshot));
    assert_eq!(
        driver.actions(),
        ["tap identifier=\"welcome.signIn\" expected (0.0, 40.0, 100.0, 40.0)"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_tap_reports_whether_the_screen_changed() {
    let mut answered = form(true);
    answered.push(Element::new(Role::StaticText, "StaticText").label("Signing in"));
    for (name, screens, tapped, changed, top) in [
        ("nothing happens", vec![welcome()], 2, false, 80.0),
        // The keyboard comes back from below and lifts the form, but the app ignored the tap
        // (#149).
        (
            "the layout only moves",
            vec![form(false), form(true)],
            1,
            false,
            253.0,
        ),
        (
            "a moved layout shows more",
            vec![form(false), answered],
            1,
            true,
            253.0,
        ),
    ] {
        // Given the screens before and after
        let session = on(&scripted(screens));
        let screen = session.observe().await.unwrap();

        // When tapping
        let report = session
            .tap(&screen.root.children[tapped].r#ref)
            .await
            .unwrap();

        // Then only something new to see is a change
        assert_eq!(report.changed, changed, "{name}");
        let y = report.snapshot.root.children[tapped].frame.y;
        assert!((y - top).abs() < f64::EPSILON, "{name}: {y}");
    }
}

/// The sign-in form, centred on the screen above a keyboard minimized below it, or lifted by
/// the keyboard back on screen.
fn form(lifted: bool) -> Vec<Element> {
    let top = if lifted { 253.0 } else { 400.0 };
    let mut fields: Vec<Element> = sign_in()
        .into_iter()
        .enumerate()
        .map(|(index, element)| {
            #[expect(clippy::cast_precision_loss, reason = "a handful of fields")]
            let y = top - 40.0 + index as f64 * 40.0;
            element.frame(Rect::new(0.0, y, 100.0, 40.0))
        })
        .collect();
    let keyboard = Rect::new(0.0, if lifted { 574.0 } else { 830.0 }, 400.0, 226.0);
    fields.push(Element::new(Role::Keyboard, "Keyboard").frame(keyboard));
    fields
}

#[tokio::test(start_paused = true)]
async fn acting_on_a_system_surface_is_refused() {
    // Given a system alert
    let driver = Arc::new(ScriptedDriver::with_system(
        vec![welcome()],
        vec![Element::new(Role::Alert, "Alert").label("Allow notifications?")],
        0,
    ));
    let session = on(&driver);
    let screen = session.observe().await.unwrap();

    // When tapping it
    let error = session.tap(&screen.system[0].r#ref).await.unwrap_err();

    // Then it is unsupported
    assert_eq!(error.code, Code::Unsupported);
}

// Settling

fn alert() -> Element {
    Element::new(Role::Alert, "Alert").label("Allow notifications?")
}

fn system_labels(snapshot: &Snapshot) -> Vec<Option<String>> {
    snapshot
        .system
        .iter()
        .map(|node| node.label.clone())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn settling_skips_system_surfaces_on_its_first_poll_only() {
    // Given a system alert over both screens
    let driver = Arc::new(ScriptedDriver::with_system(
        vec![welcome(), sign_in()],
        vec![alert()],
        0,
    ));
    let session = on(&driver);
    let screen = session.observe().await.unwrap();

    // When tapping
    let report = session.tap(&screen.root.children[1].r#ref).await.unwrap();

    // Then only the settle's first poll asks for the app's tree alone
    assert!(report.changed);
    assert_eq!(driver.snapshots(), [true, false, true]);
    assert_eq!(
        system_labels(&report.snapshot),
        [Some("Allow notifications?".to_owned())]
    );
    assert_eq!(session.latest(), Some(report.snapshot));
}

#[tokio::test(start_paused = true)]
async fn a_system_surface_that_came_up_is_confirmed_by_another_snapshot() {
    // Given a tap that brings up a system prompt over an app that stays as it was
    let driver = Arc::new(ScriptedDriver::with_system(
        vec![welcome(), welcome()],
        vec![alert()],
        1,
    ));
    let session = on(&driver);
    let screen = session.observe().await.unwrap();
    assert_eq!(screen.system, Vec::new());

    // When tapping
    let report = session.tap(&screen.root.children[1].r#ref).await.unwrap();

    // Then the first poll can't vouch for the prompt, so a second one does
    assert!(report.changed);
    assert_eq!(driver.snapshots(), [true, false, true, true]);
    assert_eq!(
        system_labels(&report.snapshot),
        [Some("Allow notifications?".to_owned())]
    );
}

#[tokio::test(start_paused = true)]
async fn a_settle_that_times_out_still_commits_the_system_surfaces() {
    // Given no time to settle
    let driver = Arc::new(ScriptedDriver::with_system(
        vec![welcome()],
        vec![alert()],
        0,
    ));
    let session = session(ui_driver(&driver), Duration::ZERO);
    let screen = session.observe().await.unwrap();

    // When tapping
    let report = session.tap(&screen.root.children[2].r#ref).await.unwrap();

    // Then the last snapshot includes the alert
    assert!(!report.changed);
    assert_eq!(driver.snapshots().last(), Some(&true));
    assert_eq!(report.snapshot.system.len(), 1);
}

// The latest snapshot, while it's recent

fn timed(driver: &Arc<ScriptedDriver>, reuse_window: Duration) -> DeviceSession {
    DeviceSession::with_timing(
        "app",
        ui_driver(driver),
        SessionTiming {
            poll_interval: Duration::from_millis(10),
            reuse_window,
            ..SessionTiming::default()
        },
    )
}

async fn recent(session: &DeviceSession) -> Option<Snapshot> {
    session
        .latest_committed()
        .await
        .unwrap()
        .and_then(|committed| committed.recent().cloned())
}

#[tokio::test(start_paused = true)]
async fn the_latest_snapshot_is_recent_within_the_reuse_window() {
    // Given a session with a 300 ms window and no screen yet
    let driver = scripted(vec![welcome(), sign_in()]);
    let session = timed(&driver, Duration::from_millis(300));
    assert_eq!(recent(&session).await, None, "no screen yet");

    // When / Then each committed screen is recent
    let welcome = session.observe().await.unwrap();
    assert_eq!(recent(&session).await, Some(welcome.clone()));
    let report = session.tap(&welcome.root.children[1].r#ref).await.unwrap();
    assert_eq!(recent(&session).await, Some(report.snapshot.clone()));
    let asked = driver.snapshots().len();

    // When / Then it ages out, without asking the driver, and refs still resolve
    sleep(Duration::from_millis(400)).await;
    assert_eq!(recent(&session).await, None);
    assert_eq!(session.latest(), Some(report.snapshot));
    assert_eq!(driver.snapshots().len(), asked, "it never asks the driver");
}

#[tokio::test(start_paused = true)]
async fn a_zero_reuse_window_never_reuses_the_latest_snapshot() {
    // Given no reuse window
    let session = timed(&scripted(vec![welcome()]), Duration::ZERO);

    // When observing
    session.observe().await.unwrap();

    // Then nothing is recent
    assert_eq!(recent(&session).await, None);
}

// Overlapping calls

#[tokio::test(start_paused = true)]
async fn overlapping_calls_run_in_order_and_never_share_a_ref() {
    timeout(Duration::from_secs(60), async {
        // Given a tap suspended in the driver
        let driver = Arc::new(GatedDriver::new(vec![welcome(), sign_in()]));
        let session = Arc::new(session(ui_driver(&driver), Duration::from_secs(2)));
        let welcome = session.observe().await.unwrap();

        driver.close();
        let tap = tokio::spawn({
            let (session, r#ref) = (session.clone(), welcome.root.children[1].r#ref.clone());
            async move { session.tap(&r#ref).await }
        });
        driver.wait_until_suspended().await;

        // When observing meanwhile
        let observe = tokio::spawn({
            let session = session.clone();
            async move { session.observe().await }
        });
        sleep(Duration::from_millis(100)).await;
        assert_eq!(
            driver.suspended(),
            1,
            "the observe waits for the tap instead of reaching the driver"
        );
        driver.open();

        // Then it ran after the tap
        let tapped = tap.await.unwrap().unwrap();
        let observed = observe.await.unwrap().unwrap();
        assert!(observed.generation > tapped.snapshot.generation);
        assert_eq!(session.latest(), Some(observed.clone()));
        assert_eq!(driver.generations().last(), Some(&observed.generation));

        // Then a ref names one element across every screen the agent was shown
        let mut elements: HashMap<ElementRef, String> = HashMap::new();
        for screen in [&welcome, &tapped.snapshot, &observed] {
            for node in screen.root.pre_order() {
                let element = format!(
                    "{} {} {} {}",
                    node.native_type,
                    node.identifier.as_deref().unwrap_or(""),
                    node.label.as_deref().unwrap_or(""),
                    node.frame
                );
                let known = elements
                    .entry(node.r#ref.clone())
                    .or_insert_with(|| element.clone());
                assert_eq!(*known, element, "{} reused", node.r#ref);
            }
        }
    })
    .await
    .expect("within a minute");
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_waiting_call_leaves_the_queue() {
    timeout(Duration::from_secs(60), async {
        // Given a second tap queued behind a suspended one
        let driver = Arc::new(GatedDriver::new(vec![welcome(), sign_in()]));
        let session = Arc::new(session(ui_driver(&driver), Duration::from_secs(2)));
        let welcome = session.observe().await.unwrap();

        driver.close();
        let tap = tokio::spawn({
            let (session, r#ref) = (session.clone(), welcome.root.children[1].r#ref.clone());
            async move { session.tap(&r#ref).await }
        });
        driver.wait_until_suspended().await;
        let create_account = tokio::spawn({
            let (session, r#ref) = (session.clone(), welcome.root.children[2].r#ref.clone());
            async move { session.tap(&r#ref).await }
        });
        sleep(Duration::from_millis(50)).await;

        // When it is cancelled, which is dropping its future
        create_account.abort();
        assert!(create_account.await.unwrap_err().is_cancelled());
        driver.open();

        // Then it never runs, and the queue isn't stuck behind it
        tap.await.unwrap().unwrap();
        session.observe().await.unwrap();
        assert_eq!(driver.scripted.actions().len(), 1);
    })
    .await
    .expect("within a minute");
}

/// A `ScriptedDriver` whose snapshots wait while the gate is closed (or until their call is
/// dropped).
struct GatedDriver {
    scripted: ScriptedDriver,
    state: Mutex<GateState>,
    opened: Notify,
}

#[derive(Default)]
struct GateState {
    closed: bool,
    waiting: usize,
    generations: Vec<u64>,
}

impl GatedDriver {
    fn new(screens: Vec<Vec<Element>>) -> Self {
        Self {
            scripted: ScriptedDriver::new(screens),
            state: Mutex::new(GateState::default()),
            opened: Notify::new(),
        }
    }

    fn suspended(&self) -> usize {
        self.state.lock().unwrap().waiting
    }

    fn generations(&self) -> Vec<u64> {
        self.state.lock().unwrap().generations.clone()
    }

    fn close(&self) {
        self.state.lock().unwrap().closed = true;
    }

    fn open(&self) {
        self.state.lock().unwrap().closed = false;
        self.opened.notify_waiters();
    }

    async fn wait_until_suspended(&self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.suspended() == 0 {
            assert!(Instant::now() < deadline, "no snapshot suspended");
            sleep(Duration::from_millis(5)).await;
        }
    }
}

/// Counts a suspended snapshot until its call returns or is dropped.
struct Suspended<'a>(&'a Mutex<GateState>);

impl Drop for Suspended<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap().waiting -= 1;
    }
}

#[async_trait]
impl ScreenOnlyDriver for GatedDriver {
    async fn snapshot(
        &self,
        app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        loop {
            let opened = self.opened.notified();
            {
                let mut state = self.state.lock().unwrap();
                if !state.closed {
                    break;
                }
                state.waiting += 1;
            }
            let _suspended = Suspended(&self.state);
            opened.await;
        }
        self.state.lock().unwrap().generations.push(generation);
        self.scripted
            .snapshot(app_id, generation, including_system_surfaces)
            .await
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        app_id: &str,
        timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        self.scripted.act(action, target, app_id, timeout).await
    }
}

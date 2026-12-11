//! `UIDriverE2ETests`: the `UIDriver` port (`HttpUIDriver` with iOS's rules) against the fixture
//! app on a real simulator: every port method, the element actions and the driver's refusals.
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-device-ios --test ui_driver_e2e --run-ignored all
//!
//! `CRAMPET_E2E_DEVICE_ID` (a UDID) picks the simulator.
#![cfg(target_os = "macos")]

mod support;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use crampet_device::{
    ActionOutcome, AlertAction, AppState, DeviceButton, DeviceSession, DeviceSettings,
    ElementAction, ElementNode, ElementQuery, ElementTarget, Method, ScrollDirection, Snapshot,
    Traits, UIDriver,
};
use crampet_device_ios::IosRules;
use crampet_driver_client::HttpUIDriver;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Point, Rect, Role};
use support::{APP_ID, enabled, poll, wait_until};

type Driver = HttpUIDriver;

/// `support::with_fixture`, through the `UIDriver` port.
async fn with_fixture<F: Future<Output = Result<(), CrampetError>>>(
    arguments: &[&str],
    reinstall: bool,
    settings: Option<DeviceSettings>,
    test: &str,
    body: impl FnOnce(Arc<Driver>) -> F,
) {
    support::with_fixture(arguments, reinstall, settings, test, |client, _| {
        body(Arc::new(HttpUIDriver::new(client, IosRules)))
    })
    .await;
}

const SIGNED_IN: [&str; 2] = ["-crampetSkipLogin", "-crampetDisableAnimations"];

fn element(query: ElementQuery) -> ElementTarget {
    ElementTarget::Element {
        query,
        expected_frame: None,
    }
}

fn label(label: &str, native_type: Option<&str>) -> ElementTarget {
    let query = ElementQuery::label(label);
    element(match native_type {
        Some(native_type) => query.native_type(native_type),
        None => query,
    })
}

fn type_text(text: &str, replace: bool) -> ElementAction {
    ElementAction::TypeText {
        text: text.into(),
        replace,
    }
}

async fn act(
    driver: &Driver,
    action: ElementAction,
    target: &ElementTarget,
) -> Result<ActionOutcome, CrampetError> {
    act_within(driver, action, target, Duration::from_secs(5)).await
}

async fn act_within(
    driver: &Driver,
    action: ElementAction,
    target: &ElementTarget,
    timeout: Duration,
) -> Result<ActionOutcome, CrampetError> {
    driver.act(&action, target, APP_ID, timeout).await
}

async fn snapshot(driver: &Driver, generation: u64) -> Result<Snapshot, CrampetError> {
    driver.snapshot(APP_ID, generation, true).await
}

fn node<'a>(snapshot: &'a Snapshot, identifier: &str) -> Option<&'a ElementNode> {
    snapshot
        .root
        .pre_order()
        .into_iter()
        .find(|node| node.identifier.as_deref() == Some(identifier))
}

async fn find(driver: &Driver, identifier: &str) -> Result<Option<ElementNode>, CrampetError> {
    Ok(node(&snapshot(driver, 0).await?, identifier).cloned())
}

/// Whether the app reaches `state` within 10 s.
async fn wait_for_state(driver: &Driver, state: AppState) -> Result<bool, CrampetError> {
    wait_until(
        Duration::from_secs(10),
        Duration::from_millis(100),
        || async { Ok(driver.app_state(APP_ID).await? == state) },
    )
    .await
}

/// The element with `identifier`, once a snapshot shows it (up to 10 s).
async fn wait_for(driver: &Driver, identifier: &str) -> Result<ElementNode, CrampetError> {
    poll(Duration::from_secs(10), || find(driver, identifier))
        .await?
        .ok_or_else(|| {
            CrampetError::new(Code::TargetNotFound, format!("{identifier} never showed"))
        })
}

/// Whether the element with `identifier` leaves the screen within 5 s.
async fn wait_until_gone(driver: &Driver, identifier: &str) -> Result<bool, CrampetError> {
    wait_until(
        Duration::from_secs(5),
        Duration::from_millis(100),
        || async { Ok(find(driver, identifier).await?.is_none()) },
    )
    .await
}

async fn value(driver: &Driver, identifier: &str) -> Result<Option<String>, CrampetError> {
    Ok(find(driver, identifier).await?.and_then(|node| node.value))
}

async fn focused_identifiers(driver: &Driver) -> Result<Vec<Option<String>>, CrampetError> {
    Ok(snapshot(driver, 0)
        .await?
        .root
        .pre_order()
        .into_iter()
        .filter(|node| node.traits.contains(Traits::FOCUSED))
        .map(|node| node.identifier.clone())
        .collect())
}

fn screen_rect(snapshot: &Snapshot) -> Rect {
    Rect::new(0.0, 0.0, snapshot.screen.width, snapshot.screen.height)
}

fn shows_keyboard(snapshot: &Snapshot) -> bool {
    let screen = screen_rect(snapshot);
    std::iter::once(&snapshot.root)
        .chain(&snapshot.system)
        .flat_map(ElementNode::pre_order)
        .any(|node| node.role == Role::Keyboard && node.frame.intersects(&screen))
}

fn on_screen(snapshot: &Snapshot, label: &str) -> bool {
    let screen = screen_rect(snapshot);
    snapshot.root.pre_order().into_iter().any(|node| {
        (node.label.as_deref() == Some(label) || node.text.as_deref() == Some(label))
            && node.frame.intersection(&screen) == Some(node.frame)
    })
}

/// `health`, `app_state`, `press_button` and `activate`: home sends the app to the background,
/// activate brings it back.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn health_and_app_lifecycle() {
    if !enabled() {
        return;
    }
    with_fixture(&SIGNED_IN, false, None, "health", |driver| async move {
        let health = driver.health().await?;
        println!("▸ {health:?}");
        assert!(health.os_version.starts_with("27"));
        assert!(!health.driver_version.is_empty() && !health.device_name.is_empty());
        assert!(health.uptime > Duration::ZERO);

        assert_eq!(driver.app_state(APP_ID).await?, AppState::Foreground);
        driver.press_button(DeviceButton::Home).await?;
        assert!(wait_for_state(&driver, AppState::Background).await?);

        let back = driver.press_button(DeviceButton::Back).await.unwrap_err();
        assert_eq!(back.code, Code::Unsupported);

        assert_eq!(driver.activate(APP_ID).await?, AppState::Foreground);
        assert!(node(&snapshot(&driver, 1).await?, "home.greeting").is_some());
        Ok(())
    })
    .await;
}

/// Every `ElementAction` on an element, a point target, and the refusals that need no special
/// screen (`TARGET_NOT_FOUND`, `TARGET_MOVED`).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn element_actions() {
    if !enabled() {
        return;
    }
    let arguments = ["-crampetTestMode", "-crampetDisableAnimations"];
    with_fixture(&arguments, false, None, "actions", |driver| async move {
        let driver = &*driver;
        let sign_in = element(ElementQuery::identifier("welcome.signIn"));
        let outcome = act_within(
            driver,
            ElementAction::Tap,
            &sign_in,
            Duration::from_secs(10),
        )
        .await?;
        assert_eq!(outcome.method, Method::Element);
        assert_eq!(outcome.matches, 1);

        let email_query = ElementQuery::identifier("signIn.email").native_type("textField");
        let email = element(email_query.clone());
        act(driver, type_text("first@example.com", false), &email).await?;
        assert_eq!(
            value(driver, "signIn.email").await?.as_deref(),
            Some("first@example.com")
        );
        act(driver, type_text("ada@example.com", true), &email).await?;
        assert_eq!(
            value(driver, "signIn.email").await?.as_deref(),
            Some("ada@example.com")
        );
        act(driver, ElementAction::Clear, &email).await?;
        let cleared = value(driver, "signIn.email").await?;
        assert!(
            matches!(cleared.as_deref(), None | Some("Email")),
            "empty, or showing its placeholder: {cleared:?}"
        );

        // Gestures with no effect to check beyond the outcome.
        let outcome = act(driver, ElementAction::DoubleTap, &email).await?;
        assert_eq!(outcome.method, Method::Element);
        let long_press = ElementAction::LongPress(Duration::from_millis(600));
        let outcome = act(driver, long_press, &email).await?;
        assert_eq!(outcome.method, Method::Element);

        // A point target: the password field's centre, taken just now (grade F selectors only).
        let password = node(&snapshot(driver, 2).await?, "signIn.password")
            .expect("the password field")
            .frame
            .center();
        let outcome = act(driver, ElementAction::Tap, &ElementTarget::Point(password)).await?;
        assert_eq!(outcome.method, Method::Point);
        let type_at_point = act(
            driver,
            type_text("secret", false),
            &ElementTarget::Point(password),
        )
        .await
        .unwrap_err();
        assert_eq!(
            type_at_point.code,
            Code::InvalidArguments,
            "text needs an element target"
        );

        let missing = element(ElementQuery::identifier("signIn.missing"));
        let not_found = act_within(driver, ElementAction::Tap, &missing, Duration::ZERO)
            .await
            .unwrap_err();
        assert_eq!(not_found.code, Code::TargetNotFound);

        let elsewhere = ElementTarget::Element {
            query: email_query,
            expected_frame: Some(Rect::new(0.0, 700.0, 100.0, 40.0)),
        };
        let moved = act(driver, ElementAction::Tap, &elsewhere)
            .await
            .unwrap_err();
        assert_eq!(moved.code, Code::TargetMoved);
        Ok(())
    })
    .await;
}

/// `TypeText` types into its target only (#88): straight from one field into the next, the
/// secure one included, and `NOT_FOCUSED` for a target that can't take focus while another
/// field has it. The snapshot marks the field being typed into, and only it, `focused` (#130).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn typing_goes_into_the_target() {
    if !enabled() {
        return;
    }
    let arguments = ["-crampetDisableAnimations"];
    with_fixture(&arguments, false, None, "typing", |driver| async move {
        let driver = &*driver;
        let sign_in = label("Sign in", Some("button"));
        act_within(
            driver,
            ElementAction::Tap,
            &sign_in,
            Duration::from_secs(10),
        )
        .await?;
        let email = element(ElementQuery::identifier("signIn.email"));
        let password = element(ElementQuery::identifier("signIn.password"));

        act(driver, type_text("first@example.com", false), &email).await?;
        assert_eq!(
            focused_identifiers(driver).await?,
            [Some("signIn.email".to_owned())]
        );
        // Continue stays disabled while the password is empty.
        let not_focused = act_within(
            driver,
            type_text("stray", false),
            &label("Continue", Some("button")),
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
        assert_eq!(not_focused.code, Code::NotFocused);
        assert_eq!(
            value(driver, "signIn.email").await?.as_deref(),
            Some("first@example.com")
        );

        for round in 1..=3 {
            let address = format!("user{round}@example.com");
            let secret = "s".repeat(8 + round);
            act(driver, type_text(&address, true), &email).await?;
            act(driver, type_text(&secret, true), &password).await?;
            assert_eq!(
                value(driver, "signIn.email").await?.as_deref(),
                Some(address.as_str()),
                "round {round}"
            );
            // A secure field shows one bullet per character.
            assert_eq!(
                value(driver, "signIn.password")
                    .await?
                    .map(|value| value.chars().count()),
                Some(secret.len()),
                "round {round}"
            );
            assert_eq!(
                focused_identifiers(driver).await?,
                [Some("signIn.password".to_owned())],
                "round {round}"
            );
        }
        Ok(())
    })
    .await;
}

/// `ScrollIntoView`, a raw `swipe` that dismisses a sheet, and the refusals that need a
/// particular screen: `TARGET_AMBIGUOUS` and `TARGET_NOT_HITTABLE` (a toast over "Done").
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn scrolling_swiping_and_refusals() {
    if !enabled() {
        return;
    }
    with_fixture(&SIGNED_IN, false, None, "scrolling", |driver| async move {
        let driver = &*driver;
        act(
            driver,
            ElementAction::Tap,
            &label("Show details", Some("button")),
        )
        .await?;
        let sheet = wait_for(driver, "details.close").await?;
        let screen = snapshot(driver, 3).await?.screen;
        let x = screen.width / 2.0;
        driver
            .swipe(
                Point::new(x, sheet.frame.y),
                Point::new(x, screen.height - 20.0),
                Duration::from_millis(200),
            )
            .await?;
        assert!(wait_until_gone(driver, "details.close").await?);

        // "Pay" is both the tab button and the screen's title.
        act(driver, ElementAction::Tap, &label("Pay", Some("button"))).await?;
        wait_for(driver, "tab.pay").await?;
        let ambiguous = act(driver, ElementAction::Tap, &label("Pay", None))
            .await
            .unwrap_err();
        assert_eq!(ambiguous.code, Code::TargetAmbiguous);

        // Row 27 isn't in the tree until scrolled near it.
        let row = label("Single-use card", Some("button"));
        let scrolled = act_within(
            driver,
            ElementAction::ScrollIntoView,
            &row,
            Duration::from_secs(20),
        )
        .await?;
        assert_eq!(scrolled.method, Method::Element);
        act(driver, ElementAction::Tap, &row).await?;
        act(driver, ElementAction::Tap, &label("Got it", Some("button"))).await?;
        let generate = element(ElementQuery::identifier("suc.generate"));
        act(driver, ElementAction::Tap, &generate).await?;

        // The toast covers "Done" for 3 s: a short timeout is refused, never a tap on the toast.
        wait_for(driver, "toast.message").await?;
        let done = element(ElementQuery::identifier("suc.done"));
        let covered = act_within(
            driver,
            ElementAction::Tap,
            &done,
            Duration::from_millis(300),
        )
        .await
        .unwrap_err();
        assert_eq!(covered.code, Code::TargetNotHittable);
        Ok(())
    })
    .await;
}

/// An index among identical matches: the driver counts and locates the target in the app's
/// snapshot but taps through `XCUIElementQuery.element(boundBy:)`, so index N must be the
/// element the host's snapshot numbers N (`Snapshot::query`).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn tap_by_index_among_identical_matches() {
    if !enabled() {
        return;
    }
    with_fixture(&SIGNED_IN, false, None, "index", |driver| async move {
        let driver = &*driver;
        let screen = snapshot(driver, 1).await?;
        let buttons: Vec<&ElementNode> = screen
            .root
            .pre_order()
            .into_iter()
            .filter(|node| node.native_type == "button" && node.label.as_deref() == Some("Pick"))
            .collect();
        assert_eq!(
            buttons.len(),
            2,
            "The fixture's Home screen has two \"Pick\" buttons"
        );
        // The host numbers them in tree order, which is also top to bottom here.
        assert!(buttons[0].frame.y < buttons[1].frame.y);
        let queries: Vec<ElementQuery> = buttons
            .iter()
            .map(|button| screen.query(button).expect("a query for each button"))
            .collect();
        let pick = ElementQuery::label("Pick").native_type("button");
        assert_eq!(queries, [pick.clone().index(0), pick.clone().index(1)]);

        let ambiguous = act(driver, ElementAction::Tap, &element(pick.clone()))
            .await
            .unwrap_err();
        assert_eq!(ambiguous.code, Code::TargetAmbiguous);

        // Each index lands on its own button, whichever was tapped before it.
        for (index, expected) in [(1, "second"), (0, "first"), (1, "second")] {
            let target = element(queries[index].clone());
            let outcome = act(driver, ElementAction::Tap, &target).await?;
            assert_eq!(outcome.matches, 2);
            let shown = poll(Duration::from_secs(5), || async {
                let picked = node(&snapshot(driver, 2).await?, "home.picked")
                    .and_then(|node| node.label.clone());
                Ok(picked.filter(|label| label == expected))
            })
            .await?;
            assert_eq!(
                shown.as_deref(),
                Some(expected),
                "Index {index} should have picked \"{expected}\""
            );
        }

        let out_of_range = act(driver, ElementAction::Tap, &element(pick.index(2)))
            .await
            .unwrap_err();
        assert_eq!(out_of_range.code, Code::TargetNotFound);
        Ok(())
    })
    .await;
}

/// A row whose centre is under the tab bar (#126, D63): the tap scrolls it clear and opens it,
/// rather than landing on the "Pay" tab over it, which would scroll the list back to the top.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn tap_scrolls_a_target_clear_of_the_tab_bar() {
    if !enabled() {
        return;
    }
    with_fixture(&SIGNED_IN, false, None, "tab-bar", |driver| async move {
        let driver = &*driver;
        act(driver, ElementAction::Tap, &label("Pay", Some("button"))).await?;
        wait_for(driver, "tab.pay").await?;

        let row = label("Single-use card", Some("button"));
        act_within(
            driver,
            ElementAction::ScrollIntoView,
            &row,
            Duration::from_secs(20),
        )
        .await?;

        // Park the row's centre on the tab bar with slow swipes (they barely coast).
        let mut parked = false;
        for _ in 0..10 {
            let screen = snapshot(driver, 1).await?;
            let nodes = screen.root.pre_order();
            let bar = nodes
                .iter()
                .find(|node| node.role == Role::TabBar)
                .expect("a tab bar")
                .frame;
            let card = nodes
                .iter()
                .find(|node| {
                    node.native_type == "button" && node.label.as_deref() == Some("Single-use card")
                })
                .expect("the card row");
            let shift = card.frame.center().y - bar.center().y;
            parked = shift.abs() < bar.height / 4.0;
            if parked {
                break;
            }
            let (x, from) = (screen.screen.width / 2.0, screen.screen.height / 2.0);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a swipe of a few hundred points"
            )]
            let duration = Duration::from_millis((shift.abs() * 10.0) as u64);
            driver
                .swipe(Point::new(x, from), Point::new(x, from - shift), duration)
                .await?;
        }
        assert!(parked, "Couldn't park the row under the tab bar");

        let outcome = act_within(driver, ElementAction::Tap, &row, Duration::from_secs(10)).await?;
        assert_eq!(outcome.method, Method::Element);
        let opened = wait_until(
            Duration::from_secs(5),
            Duration::from_millis(100),
            || async {
                let screen = snapshot(driver, 2).await?;
                Ok(node(&screen, "suc.generate").is_some()
                    || screen
                        .root
                        .pre_order()
                        .iter()
                        .any(|node| node.label.as_deref() == Some("Got it")))
            },
        )
        .await?;
        assert!(opened, "The card screen didn't open");
        Ok(())
    })
    .await;
}

/// `alert` and `handle_alert` on a system prompt: iOS's "Save Password?" sheet after signing
/// in, which the system presents inside the app's tree. A fresh install makes iOS offer it.
/// `SpringBoard` alerts: `spring_board_alert`; the app's own alerts: `e2e.rs`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn system_alert() {
    if !enabled() {
        return;
    }
    // A Runner run before this one may have prevented the OS's prompts on the device (D28).
    let settings = DeviceSettings {
        prevents_system_prompts: Some(false),
        ..DeviceSettings::default()
    };
    let arguments = ["-crampetTestMode", "-crampetDisableAnimations"];
    with_fixture(
        &arguments,
        true,
        Some(settings),
        "system-alert",
        |driver| async move {
            let driver = &*driver;
            assert_eq!(driver.alert(APP_ID, Duration::ZERO).await?, None);

            let sign_in = label("Sign in", Some("button"));
            act_within(
                driver,
                ElementAction::Tap,
                &sign_in,
                Duration::from_secs(10),
            )
            .await?;
            let email = element(ElementQuery::identifier("signIn.email"));
            let password = element(ElementQuery::identifier("signIn.password"));
            act(driver, type_text("ada@example.com", true), &email).await?;
            act(driver, type_text("correct horse", true), &password).await?;
            act(
                driver,
                ElementAction::Tap,
                &label("Continue", Some("button")),
            )
            .await?;

            let shown = driver
                .alert(APP_ID, Duration::from_secs(10))
                .await?
                .expect("the Save Password prompt");
            println!("▸ {shown:?}");
            assert!(shown.buttons.iter().any(|button| button == "Not Now"));

            let later = AlertAction::TapButton("Later".into());
            let no_such_button = driver
                .handle_alert(&later, APP_ID, Duration::from_secs(2))
                .await
                .unwrap_err();
            assert_eq!(no_such_button.code, Code::TargetNotFound);

            let dismissed = driver
                .handle_alert(&AlertAction::Dismiss, APP_ID, Duration::from_secs(2))
                .await?;
            assert_eq!(dismissed, shown);
            assert_eq!(
                driver.alert(APP_ID, Duration::from_millis(500)).await?,
                None
            );

            let none = driver
                .handle_alert(&AlertAction::Accept, APP_ID, Duration::from_millis(200))
                .await
                .unwrap_err();
            assert_eq!(none.code, Code::AlertNotFound);
            Ok(())
        },
    )
    .await;
}

/// `hide_keyboard`: the email keyboard has no button that only hides it; the OTP number pad
/// has the "Done" of a keyboard toolbar, which iOS 27 floats above the keyboard.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn hide_keyboard() {
    if !enabled() {
        return;
    }
    let arguments = ["-crampetDisableAnimations"];
    with_fixture(&arguments, false, None, "keyboard", |driver| async move {
        let driver = &*driver;
        let sign_in = label("Sign in", Some("button"));
        act_within(
            driver,
            ElementAction::Tap,
            &sign_in,
            Duration::from_secs(10),
        )
        .await?;
        let email = element(ElementQuery::identifier("signIn.email"));
        let password = element(ElementQuery::identifier("signIn.password"));
        act(driver, type_text("ada@example.com", true), &email).await?;
        let unsupported = driver.hide_keyboard(APP_ID).await.unwrap_err();
        assert_eq!(
            unsupported.code,
            Code::Unsupported,
            "only Return leaves the email keyboard"
        );

        act(driver, type_text("correct horse", true), &password).await?;
        act(
            driver,
            ElementAction::Tap,
            &label("Continue", Some("button")),
        )
        .await?;
        let on_otp = wait_until(
            Duration::from_secs(10),
            Duration::from_millis(100),
            || async {
                // iOS may offer to save the password first.
                if driver.alert(APP_ID, Duration::ZERO).await?.is_some() {
                    driver
                        .handle_alert(&AlertAction::Dismiss, APP_ID, Duration::from_secs(2))
                        .await?;
                }
                Ok(node(&snapshot(driver, 4).await?, "otp.code").is_some())
            },
        )
        .await?;
        assert!(on_otp);

        let code = element(ElementQuery::identifier("otp.code"));
        act(driver, type_text("123", true), &code).await?;
        // Straight away, while the number pad is still sliding in.
        driver.hide_keyboard(APP_ID).await?;
        let hidden = wait_until(
            Duration::from_secs(3),
            Duration::from_millis(100),
            || async { Ok(!shows_keyboard(&snapshot(driver, 5).await?)) },
        )
        .await?;
        assert!(hidden);
        assert_eq!(value(driver, "otp.code").await?.as_deref(), Some("123"));
        // No keyboard: nothing to do.
        driver.hide_keyboard(APP_ID).await?;
        Ok(())
    })
    .await;
}

/// A `SpringBoard` alert: the location permission prompt (the notifications one stays pending
/// on the iOS 27 simulator). It's a system surface in the snapshot, `alert` reads it, and
/// `Dismiss` picks "Don't Allow". A fresh install makes the status "not determined" again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn spring_board_alert() {
    if !enabled() {
        return;
    }
    with_fixture(&SIGNED_IN, true, None, "springboard", |driver| async move {
        let driver = &*driver;
        act(
            driver,
            ElementAction::Tap,
            &label("Settings", Some("button")),
        )
        .await?;
        let status = wait_for(driver, "settings.locationStatus").await?;
        assert_eq!(status.label.as_deref(), Some("Location: not asked"));

        let request = element(ElementQuery::identifier("settings.location"));
        act(driver, ElementAction::Tap, &request).await?;
        let shown = driver
            .alert(APP_ID, Duration::from_secs(10))
            .await?
            .expect("the location prompt");
        println!("▸ {shown:?}");
        assert!(
            shown
                .buttons
                .iter()
                .any(|button| button.starts_with("Allow"))
        );
        assert!(
            shown
                .buttons
                .iter()
                .any(|button| button == "Don’t Allow" || button == "Don't Allow")
        );
        assert_ne!(snapshot(driver, 4).await?.system.len(), 0);

        let dismissed = driver
            .handle_alert(&AlertAction::Dismiss, APP_ID, Duration::from_secs(2))
            .await?;
        assert_eq!(dismissed, shown);
        assert_eq!(
            driver.alert(APP_ID, Duration::from_millis(500)).await?,
            None
        );
        let denied = wait_until(
            Duration::from_secs(5),
            Duration::from_millis(100),
            || async {
                let status = wait_for(driver, "settings.locationStatus").await?;
                Ok(status.label.as_deref() == Some("Location: denied"))
            },
        )
        .await?;
        assert!(denied, "The app never saw the denial");
        Ok(())
    })
    .await;
}

/// `DeviceSession::wait_until` and `scroll` on the fixture's long Pay list: scroll down until
/// the single-use card row is on screen, then to the end (the content stops moving), then back
/// up.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn session_waits_and_scrolls() {
    if !enabled() {
        return;
    }
    with_fixture(&SIGNED_IN, false, None, "session", |driver| async move {
        let session = DeviceSession::new(APP_ID, driver.clone());
        act(&driver, ElementAction::Tap, &label("Pay", Some("button"))).await?;
        let pay = session
            .wait_until(Duration::from_secs(10), |screen| {
                Ok(on_screen(screen, "Transfer"))
            })
            .await?;
        assert!(pay.held);
        assert!(!on_screen(&pay.snapshot, "Single-use card"));

        let mut scrolls = 0;
        let mut screen = pay.snapshot;
        while !on_screen(&screen, "Single-use card") && scrolls < 10 {
            let start = std::time::Instant::now();
            let report = session.scroll(ScrollDirection::Down, None).await?;
            scrolls += 1;
            println!(
                "▸ Scroll {scrolls}: changed={} in {:?}",
                report.changed,
                start.elapsed()
            );
            assert!(report.changed);
            screen = report.snapshot;
        }
        assert!(
            on_screen(&screen, "Single-use card"),
            "Not reached in {scrolls} scrolls"
        );

        let mut at_end = false;
        for _ in 0..5 {
            at_end = !session.scroll(ScrollDirection::Down, None).await?.changed;
            if at_end {
                break;
            }
        }
        assert!(at_end, "The list never stopped moving");
        assert!(on_screen(&session.observe().await?, "Limits"));

        let up = session.scroll(ScrollDirection::Up, None).await?;
        assert!(up.changed);
        Ok(())
    })
    .await;
}

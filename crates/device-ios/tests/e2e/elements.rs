//! Finding and acting on elements through the `UiDriver` port, and what the driver refuses.

use std::time::Duration;

use crampet_device::{
    AlertAction, AppState, DeviceButton, ElementAction, ElementNode, ElementQuery, ElementTarget,
    Method, Snapshot, Traits, UiDriver,
};
use crampet_driver_client::HttpUiDriver;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Rect, Role};

use crate::support::{
    APP_ID, Fixture, act, act_within, button, element, fill, find, id, node, snapshot, tap,
    wait_for, wait_for_label, wait_for_state, wait_until,
};

type Steps = Result<(), CrampetError>;

async fn value(driver: &HttpUiDriver, identifier: &str) -> Result<Option<String>, CrampetError> {
    Ok(find(driver, identifier).await?.and_then(|node| node.value))
}

async fn focused(driver: &HttpUiDriver) -> Result<Vec<Option<String>>, CrampetError> {
    Ok(snapshot(driver)
        .await?
        .root
        .pre_order()
        .into_iter()
        .filter(|node| node.traits.contains(Traits::FOCUSED))
        .map(|node| node.identifier.clone())
        .collect())
}

/// From the welcome screen to the sign-in form.
async fn open_sign_in(driver: &HttpUiDriver) -> Result<(), CrampetError> {
    tap(driver, &id("welcome.signIn")).await?;
    wait_for(driver, "signIn.password").await.map(drop)
}

pub async fn leaves_and_returns(fixture: Fixture) -> Steps {
    // Given a healthy driver with the app in front
    let driver = &*fixture.driver;
    assert!(driver.health().await?.uptime > Duration::ZERO);

    // When the home button is pressed
    driver.press_button(DeviceButton::Home).await?;

    // Then the app goes to the background, and activating it brings its screen back
    wait_for_state(driver, AppState::Background).await?;
    assert_eq!(driver.activate(APP_ID).await?, AppState::Foreground);
    wait_for(driver, "home.greeting").await?;

    // And an iPhone has no back button
    let back = driver.press_button(DeviceButton::Back).await.unwrap_err();
    assert_eq!(back.code, Code::Unsupported);
    Ok(())
}

/// #88: what's typed goes into its target only, and #130: the snapshot marks that field, and only
/// it, `focused`.
pub async fn types_only_into_the_target(fixture: Fixture) -> Steps {
    // Given the sign-in form with an address in it
    let driver = &*fixture.driver;
    open_sign_in(driver).await?;
    let (email, password) = (id("signIn.email"), id("signIn.password"));
    fill(driver, &email, "first@example.com").await?;
    assert_eq!(focused(driver).await?, [Some("signIn.email".to_owned())]);

    // When text is meant for a button, which can't take the focus from the field
    let stray = ElementAction::TypeText {
        text: "stray".into(),
        replace: false,
    };
    let refused = act_within(driver, stray, &button("Continue"), Duration::from_secs(1))
        .await
        .unwrap_err();

    // Then it's refused and the field keeps its text
    assert_eq!(refused.code, Code::NotFocused);
    assert_eq!(
        value(driver, "signIn.email").await?.as_deref(),
        Some("first@example.com")
    );

    // When typing goes straight from one field into the next, and back
    for (address, secret) in [
        ("ada@example.com", "ten-digits"),
        ("bo@example.com", "six666"),
    ] {
        fill(driver, &email, address).await?;
        fill(driver, &password, secret).await?;

        // Then each field has its own text (a secure one, a bullet per character) and no more
        assert_eq!(
            value(driver, "signIn.email").await?.as_deref(),
            Some(address)
        );
        let bullets = value(driver, "signIn.password").await?;
        assert_eq!(
            bullets.map(|value| value.chars().count()),
            Some(secret.len())
        );
        assert_eq!(focused(driver).await?, [Some("signIn.password".to_owned())]);
    }

    // When the field is cleared
    act(driver, ElementAction::Clear, &email).await?;

    // Then it's empty, or shows its placeholder
    let cleared = value(driver, "signIn.email").await?;
    assert!(
        matches!(cleared.as_deref(), None | Some("Email")),
        "{cleared:?}"
    );
    Ok(())
}

pub async fn performs_every_gesture(fixture: Fixture) -> Steps {
    // Given the sign-in form
    let driver = &*fixture.driver;
    open_sign_in(driver).await?;
    let email = id("signIn.email");

    // When / Then each gesture reaches the element it's meant for
    for gesture in [
        ElementAction::Tap,
        ElementAction::DoubleTap,
        ElementAction::LongPress(Duration::from_millis(600)),
    ] {
        let name = format!("{gesture:?}");
        let outcome = act(driver, gesture, &email).await?;
        assert_eq!(outcome.method, Method::Element, "{name}");
    }

    // When a point is tapped, taken now that the keyboard has moved the form
    let password = wait_for(driver, "signIn.password").await?;
    let outcome = tap(driver, &ElementTarget::Point(password.frame.center())).await?;

    // Then the field under it gets the focus
    assert_eq!(outcome.method, Method::Point);
    assert_eq!(focused(driver).await?, [Some("signIn.password".to_owned())]);
    Ok(())
}

/// Boundary 9: the driver refuses rather than guessing.
pub async fn refuses_rather_than_guesses(fixture: Fixture) -> Steps {
    // Given the sign-in form
    let driver = &*fixture.driver;
    open_sign_in(driver).await?;
    let email = wait_for(driver, "signIn.email").await?;
    let moved = ElementTarget::Element {
        query: ElementQuery::identifier("signIn.email").native_type("textField"),
        expected_frame: Some(Rect::new(0.0, 700.0, 100.0, 40.0)),
    };
    let typing = ElementAction::TypeText {
        text: "secret".into(),
        replace: false,
    };

    // When / Then an action on a target that isn't exactly what the host saw is an error
    for (action, target, code) in [
        (
            ElementAction::Tap,
            id("signIn.missing"),
            Code::TargetNotFound,
        ),
        (ElementAction::Tap, moved, Code::TargetMoved),
        (
            typing,
            ElementTarget::Point(email.frame.center()),
            Code::InvalidArguments,
        ),
    ] {
        let refused = act_within(driver, action, &target, Duration::from_millis(300)).await;
        assert_eq!(refused.unwrap_err().code, code, "{target:?}");
    }
    Ok(())
}

/// The driver counts twins in the app's snapshot but taps through
/// `XCUIElementQuery.element(boundBy:)`, so index N must be the element the host numbers N.
pub async fn taps_the_indexed_twin(fixture: Fixture) -> Steps {
    // Given two "Pick" buttons, which the host numbers from the top
    let driver = &*fixture.driver;
    let pick = ElementQuery::label("Pick").native_type("button");
    let screen = snapshot(driver).await?;
    let twins: Vec<&ElementNode> = screen
        .root
        .pre_order()
        .into_iter()
        .filter(|node| node.native_type == "button" && node.label.as_deref() == Some("Pick"))
        .collect();
    assert!(twins[0].frame.y < twins[1].frame.y);
    let queries: Vec<_> = twins.iter().filter_map(|twin| screen.query(twin)).collect();
    assert_eq!(queries, [pick.clone().index(0), pick.clone().index(1)]);

    // When / Then each index taps its own button, whichever was tapped before
    for (index, picked) in [(1, "second"), (0, "first")] {
        let outcome = tap(driver, &element(pick.clone().index(index))).await?;
        assert_eq!(outcome.matches, 2);
        wait_for_label(driver, "home.picked", picked).await?;
    }

    // And without an index, or past the last one, it's refused
    for (query, code) in [
        (pick.clone(), Code::TargetAmbiguous),
        (pick.index(2), Code::TargetNotFound),
    ] {
        let target = element(query);
        let refused = act_within(
            driver,
            ElementAction::Tap,
            &target,
            Duration::from_millis(300),
        )
        .await;
        assert_eq!(refused.unwrap_err().code, code, "{target:?}");
    }
    Ok(())
}

fn shows_keyboard(snapshot: &Snapshot) -> bool {
    let screen = Rect::new(0.0, 0.0, snapshot.screen.width, snapshot.screen.height);
    std::iter::once(&snapshot.root)
        .chain(&snapshot.system)
        .flat_map(ElementNode::pre_order)
        .any(|node| node.role == Role::Keyboard && node.frame.intersects(&screen))
}

pub async fn hides_the_keyboard(fixture: Fixture) -> Steps {
    // Given the email keyboard, which only Return leaves
    let driver = &*fixture.driver;
    open_sign_in(driver).await?;
    fill(driver, &id("signIn.email"), "ada@example.com").await?;

    // When / Then hiding it is refused
    let refused = driver.hide_keyboard(APP_ID).await.unwrap_err();
    assert_eq!(refused.code, Code::Unsupported);

    // Given the code screen's number pad, whose toolbar has "Done"
    fill(driver, &id("signIn.password"), "correct horse").await?;
    tap(driver, &button("Continue")).await?;
    wait_for_code_screen(driver).await?;
    fill(driver, &id("otp.code"), "123").await?;

    // When it's hidden at once, while it may still be sliding in
    driver.hide_keyboard(APP_ID).await?;

    // Then it goes, and the text stays
    let is_hidden = wait_until(
        Duration::from_secs(3),
        Duration::from_millis(100),
        || async { Ok(!shows_keyboard(&snapshot(driver).await?)) },
    )
    .await?;
    assert!(is_hidden);
    assert_eq!(value(driver, "otp.code").await?.as_deref(), Some("123"));

    // And with no keyboard there's nothing to do
    driver.hide_keyboard(APP_ID).await
}

/// iOS may offer to save the password first.
async fn wait_for_code_screen(driver: &HttpUiDriver) -> Result<(), CrampetError> {
    let shown = wait_until(
        Duration::from_secs(10),
        Duration::from_millis(100),
        || async {
            if driver.alert(APP_ID, Duration::ZERO).await?.is_some() {
                driver
                    .handle_alert(&AlertAction::Dismiss, APP_ID, Duration::from_secs(2))
                    .await?;
            }
            Ok(node(&snapshot(driver).await?, "otp.code").is_some())
        },
    )
    .await?;
    assert!(shown, "the code screen");
    Ok(())
}

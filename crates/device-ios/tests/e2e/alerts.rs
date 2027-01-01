//! Prompts: the app's own and `SpringBoard`'s. Not iOS's "Save Password?" sheet, which doesn't show
//! every time (D28); `execution` has a recorded one.

use std::time::Duration;

use crampet_device::{AlertAction, DeviceAlert, DeviceSession, ElementAction, UiDriver};
use crampet_driver_client::HttpUiDriver;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Role};

use crate::support::{
    APP_ID, Fixture, act, act_within, button, find, id, snapshot, tap, wait_for, wait_for_label,
};

type Steps = Result<(), CrampetError>;

async fn shown(driver: &HttpUiDriver) -> Result<DeviceAlert, CrampetError> {
    let alert = driver.alert(APP_ID, Duration::from_secs(10)).await?;
    Ok(alert.expect("a prompt"))
}

async fn answer(driver: &HttpUiDriver, action: AlertAction) -> Result<DeviceAlert, CrampetError> {
    driver
        .handle_alert(&action, APP_ID, Duration::from_secs(2))
        .await
}

async fn assert_none_left(driver: &HttpUiDriver) -> Result<(), CrampetError> {
    // It takes a moment to slide away.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(driver.alert(APP_ID, Duration::ZERO).await?, None);
    Ok(())
}

/// "Delete card?", on a card just generated.
pub async fn answers_the_apps_alert(fixture: Fixture) -> Steps {
    // Given a new card, with a toast over its "Done" button
    let driver = &*fixture.driver;
    tap(driver, &button("Pay")).await?;
    let row = button("Single-use card");
    act(driver, ElementAction::ScrollIntoView, &row).await?;
    tap(driver, &row).await?;
    tap(driver, &button("Got it")).await?;
    tap(driver, &id("suc.generate")).await?;
    wait_for(driver, "toast.message").await?;

    // When / Then a tap on the covered button is refused, never given to the toast
    let covered = act_within(
        driver,
        ElementAction::Tap,
        &id("suc.done"),
        Duration::from_millis(300),
    )
    .await
    .unwrap_err();
    assert_eq!(covered.code, Code::TargetNotHittable);

    // When the card is deleted
    tap(driver, &id("suc.delete")).await?;

    // Then the alert is read, each button once (SwiftUI nests each in its twin)
    let alert = shown(driver).await?;
    assert_eq!(alert.title.as_deref(), Some("Delete card?"));
    assert_eq!(
        alert.message.as_deref(),
        Some("The card number stops working right away.")
    );
    let mut buttons = alert.buttons;
    buttons.sort();
    assert_eq!(buttons, ["Cancel", "Delete"]);

    // And it's in the app's tree, where an agent can tap its "Cancel" by ref
    let session = DeviceSession::new(APP_ID, fixture.driver.clone());
    let screen = session.observe().await?;
    assert_eq!(screen.system, [] as [crampet_device::ElementNode; 0]);
    let nodes = screen.root.pre_order();
    assert!(nodes.iter().any(|node| node.role == Role::Alert));
    let cancel = nodes
        .iter()
        .find(|node| node.identifier.as_deref() == Some("suc.deleteCancel"))
        .expect("its Cancel button");
    session.tap(&cancel.r#ref).await?;
    assert_none_left(driver).await?;
    assert!(find(driver, "suc.cardNumber").await?.is_some());

    // When it's asked again and confirmed by the button's name
    tap(driver, &id("suc.delete")).await?;
    shown(driver).await?;
    answer(driver, AlertAction::TapButton("Delete".into())).await?;

    // Then the card goes
    wait_for(driver, "suc.deleted").await?;
    assert!(find(driver, "suc.cardNumber").await?.is_none());
    Ok(())
}

/// Location: the notifications prompt stays pending on the iOS 27 simulator.
pub async fn answers_a_permission_prompt(fixture: Fixture) -> Steps {
    // Given the location prompt, which is the system's, not the app's
    let driver = &*fixture.driver;
    tap(driver, &button("Settings")).await?;
    wait_for_label(driver, "settings.locationStatus", "Location: not asked").await?;
    tap(driver, &id("settings.location")).await?;
    let prompt = shown(driver).await?;
    assert_ne!(
        snapshot(driver).await?.system,
        [] as [crampet_device::ElementNode; 0]
    );

    // When / Then a button it doesn't have is refused
    let missing = answer(driver, AlertAction::TapButton("Later".into())).await;
    assert_eq!(missing.unwrap_err().code, Code::TargetNotFound);

    // When it's dismissed
    assert_eq!(answer(driver, AlertAction::Dismiss).await?, prompt);

    // Then the app is told "Don't Allow", and there's nothing left to answer
    wait_for_label(driver, "settings.locationStatus", "Location: denied").await?;
    let none = driver
        .handle_alert(&AlertAction::Accept, APP_ID, Duration::from_millis(200))
        .await;
    assert_eq!(none.unwrap_err().code, Code::AlertNotFound);
    Ok(())
}

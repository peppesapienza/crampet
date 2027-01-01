//! Swipes, scrolls, and targets a scroll has to uncover.

use std::time::Duration;

use crampet_device::{
    DeviceSession, ElementAction, ElementNode, Method, ScrollDirection, Snapshot, UiDriver,
};
use crampet_driver_client::HttpUiDriver;
use crampet_primitives::{CrampetError, Point, Rect, Role};

use crate::support::{APP_ID, Fixture, act, button, find, snapshot, tap, wait_for, wait_until};

type Steps = Result<(), CrampetError>;

/// The row near the end of the Pay list.
const CARD_ROW: &str = "Single-use card";

/// Whether an element with this label is wholly on screen.
fn on_screen(snapshot: &Snapshot, label: &str) -> bool {
    let screen = Rect::new(0.0, 0.0, snapshot.screen.width, snapshot.screen.height);
    snapshot.root.pre_order().into_iter().any(|node| {
        (node.label.as_deref() == Some(label) || node.text.as_deref() == Some(label))
            && node.frame.intersection(&screen) == Some(node.frame)
    })
}

pub async fn a_swipe_dismisses_a_sheet(fixture: Fixture) -> Steps {
    // Given an open sheet
    let driver = &*fixture.driver;
    tap(driver, &button("Show details")).await?;
    let close = wait_for(driver, "details.close").await?;
    let screen = snapshot(driver).await?.screen;
    let x = screen.width / 2.0;

    // When it's swiped down
    driver
        .swipe(
            Point::new(x, close.frame.y),
            Point::new(x, screen.height - 20.0),
            Duration::from_millis(200),
        )
        .await?;

    // Then it goes
    let is_gone = wait_until(
        Duration::from_secs(5),
        Duration::from_millis(100),
        || async { Ok(find(driver, "details.close").await?.is_none()) },
    )
    .await?;
    assert!(is_gone);
    Ok(())
}

pub async fn scrolls_to_the_end_and_back(fixture: Fixture) -> Steps {
    // Given the Pay list, whose card row is off screen
    let session = DeviceSession::new(APP_ID, fixture.driver.clone());
    tap(&fixture.driver, &button("Pay")).await?;
    let pay = session
        .wait_until(Duration::from_secs(10), |screen| {
            Ok(on_screen(screen, "Transfer"))
        })
        .await?;
    assert!(pay.held);
    assert!(!on_screen(&pay.snapshot, CARD_ROW));

    // When it's scrolled down until a scroll moves nothing
    let (mut has_passed_the_card, mut is_at_the_end) = (false, false);
    for _ in 0..12 {
        let scrolled = session.scroll(ScrollDirection::Down, None).await?;
        has_passed_the_card |= on_screen(&scrolled.snapshot, CARD_ROW);
        is_at_the_end = !scrolled.changed;
        if is_at_the_end {
            break;
        }
    }

    // Then it went by the card, to the last row, and can go back up
    assert!(has_passed_the_card && is_at_the_end);
    assert!(on_screen(&session.observe().await?, "Limits"));
    assert!(session.scroll(ScrollDirection::Up, None).await?.changed);
    Ok(())
}

/// #126, D63: a tap on a row whose centre is under the tab bar would land on the "Pay" tab, which
/// scrolls the list back to the top.
pub async fn taps_clear_of_the_tab_bar(fixture: Fixture) -> Steps {
    // Given the card row, not in the tree until it's scrolled to, parked under the tab bar
    let driver = &*fixture.driver;
    tap(driver, &button("Pay")).await?;
    wait_for(driver, "tab.pay").await?;
    let row = button(CARD_ROW);
    act(driver, ElementAction::ScrollIntoView, &row).await?;
    park_under_the_tab_bar(driver).await?;

    // When it's tapped
    let outcome = tap(driver, &row).await?;

    // Then its own screen opens, behind a first-visit note
    assert_eq!(outcome.method, Method::Element);
    tap(driver, &button("Got it")).await?;
    wait_for(driver, "suc.generate").await?;
    Ok(())
}

/// With slow swipes, which barely coast.
async fn park_under_the_tab_bar(driver: &HttpUiDriver) -> Result<(), CrampetError> {
    for _ in 0..10 {
        let screen = snapshot(driver).await?;
        let nodes = screen.root.pre_order();
        let frame = |is_it: &dyn Fn(&ElementNode) -> bool| {
            nodes
                .iter()
                .find(|node| is_it(node))
                .expect("on the Pay screen")
                .frame
        };
        let bar = frame(&|node| node.role == Role::TabBar);
        let card =
            frame(&|node| node.native_type == "button" && node.label.as_deref() == Some(CARD_ROW));
        let shift = card.center().y - bar.center().y;
        if shift.abs() < bar.height / 4.0 {
            return Ok(());
        }
        let (x, from) = (screen.screen.width / 2.0, screen.screen.height / 2.0);
        driver
            .swipe(
                Point::new(x, from),
                Point::new(x, from - shift),
                Duration::from_secs_f64(shift.abs() / 100.0),
            )
            .await?;
    }
    panic!("Couldn't park the row under the tab bar");
}

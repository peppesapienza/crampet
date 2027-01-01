//! What `HttpUiDriver` does that `contract.rs`'s files don't show: the values no file holds, and
//! its own refusals and timeouts.

use crate::support;

use std::time::Duration;

use crampet_device::{
    ActionOutcome, AlertAction, ElementAction, ElementQuery, ElementTarget, Method, UiDriver,
};
use crampet_driver_api as api;
use crampet_driver_api::commands::{
    ActCommand, AlertCommand, HealthCommand, ScreenFrameCommand, VERSION,
};
use crampet_driver_api::{
    ActAction, ActMethod, ActPayload, ActResult, ActTarget, AlertPayload, AlertResult, ElementType,
    FramePayload, HealthInfo,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform, Rect};
use support::{Router, TOKEN, recorder, serve_router, taken};

const APP_ID: &str = "dev.crampet.fixtures.sampleapp";

#[tokio::test]
async fn every_action_reaches_the_driver_with_every_key_of_its_query() {
    // Given a driver that notes what it's asked to do
    let frame = Rect::new(24.0, 612.0, 342.0, 50.0);
    let received = recorder::<ActPayload>();
    let recording = received.clone();
    let mut router = Router::new();
    router.handle(ActCommand, move |payload: ActPayload| {
        recording.lock().unwrap().push(payload);
        async move {
            Ok(ActResult {
                method: ActMethod::Element,
                resolved_frame: Some(frame),
                matches: 3,
                duration_ms: 5,
            })
        }
    });
    let server = serve_router(Some(TOKEN), router).await;
    let driver = server.driver();
    let query = ElementQuery::new(
        Some("cell".into()),
        Some("row".into()),
        Some("Single-use card".into()),
        Some("Card".into()),
    )
    .unwrap()
    .index(2);
    let target = ElementTarget::Element {
        query,
        expected_frame: Some(frame),
    };
    let type_text = |replace| ElementAction::TypeText {
        text: "hello".into(),
        replace,
    };
    let wire_text = |replace| ActAction::TypeText {
        text: "hello".into(),
        replace,
    };

    for (action, wire) in [
        (ElementAction::Tap, ActAction::Tap {}),
        (ElementAction::DoubleTap, ActAction::DoubleTap {}),
        (
            ElementAction::LongPress(Duration::from_millis(1500)),
            ActAction::LongPress { duration_ms: 1500 },
        ),
        (type_text(true), wire_text(true)),
        (type_text(false), wire_text(false)),
        (ElementAction::Clear, ActAction::Clear {}),
        (ElementAction::ScrollIntoView, ActAction::ScrollIntoView {}),
    ] {
        // When the port acts
        let outcome = driver
            .act(&action, &target, APP_ID, Duration::from_millis(2500))
            .await
            .unwrap();

        // Then the driver got the action, the whole query and the timeout
        let payload = taken(&received).pop().unwrap();
        assert_eq!(payload.action, wire);
        assert_eq!(payload.app_id, APP_ID);
        assert_eq!(payload.timeout_ms, 2500);
        let query = api::ElementQuery::by_identifier("row")
            .with_label("Single-use card")
            .with_text("Card")
            .of_type(ElementType::new("cell"))
            .at_index(2);
        let expected = ActTarget::Element {
            query,
            expected_frame: Some(frame),
        };
        assert_eq!(payload.target, expected);
        assert_eq!(
            outcome,
            ActionOutcome {
                method: Method::Element,
                resolved_frame: Some(frame),
                matches: 3,
            }
        );
    }
}

#[tokio::test]
async fn reading_and_dismissing_an_alert_send_their_action_and_timeout() {
    // Given a driver with an alert up, which notes what it's asked
    let received = recorder::<AlertPayload>();
    let recording = received.clone();
    let mut router = Router::new();
    router.handle(AlertCommand, move |payload: AlertPayload| {
        recording.lock().unwrap().push(payload);
        let alert = api::Alert {
            title: None,
            message: None,
            buttons: vec!["OK".into()],
        };
        async move { Ok(AlertResult { alert: Some(alert) }) }
    });
    let server = serve_router(Some(TOKEN), router).await;
    let driver = server.driver();

    // When it's read without waiting, then dismissed
    driver.alert(APP_ID, Duration::ZERO).await.unwrap();
    driver
        .handle_alert(&AlertAction::Dismiss, APP_ID, Duration::from_secs(2))
        .await
        .unwrap();

    // Then each request names its action, the app and its timeout
    let payload = |action, timeout_ms| AlertPayload {
        action,
        app_id: Some(APP_ID.into()),
        timeout_ms,
    };
    assert_eq!(
        taken(&received),
        [
            payload(api::AlertAction::Get {}, 0),
            payload(api::AlertAction::Dismiss {}, 2000),
        ]
    );
}

#[tokio::test]
async fn a_driver_of_another_protocol_version_is_a_mismatch() {
    // Given a driver one version ahead
    let mut router = Router::new();
    router.handle(HealthCommand, |_| async {
        Ok(HealthInfo {
            protocol_version: VERSION + 1,
            driver_version: "0.1.0".into(),
            platform: Platform::Ios,
            os_version: "27.0".into(),
            device_name: "iPhone 17".into(),
            uptime_ms: 4200,
            supported_commands: Vec::new(),
        })
    });
    let server = serve_router(Some(TOKEN), router).await;

    // When the port asks for health
    let error = server.driver().health().await.unwrap_err();

    // Then it says to rebuild the driver
    assert_eq!(
        error,
        CrampetError::new(
            Code::DriverProtocolMismatch,
            "The driver speaks protocol v2; this host needs v1"
        )
        .with_hint("Rebuild the driver")
    );
}

/// `ScreenFrames` (the live mirror, D62) replaces a capture that never answers.
#[tokio::test(start_paused = true)]
async fn a_lost_screen_frame_is_given_up_after_five_seconds() {
    // Given a driver whose capture never answers
    let mut router = Router::new();
    router.handle_raw(ScreenFrameCommand, |_: FramePayload| async {
        std::future::pending::<()>().await;
        unreachable!()
    });
    let server = serve_router(Some(TOKEN), router).await;

    // When the port asks for a frame
    let started = tokio::time::Instant::now();
    let error = server.driver().screen_frame(0.5).await.unwrap_err();

    // Then it times out on tokio's clock
    assert_eq!(error.code, Code::Timeout);
    assert_eq!(
        error.message,
        "The driver didn't answer POST /v1/screen/frame in 5.0 seconds"
    );
    assert_eq!(started.elapsed(), Duration::from_secs(5));
}

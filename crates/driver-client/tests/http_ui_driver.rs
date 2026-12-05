//! `XCUITestUIDriverTests`: `HttpUIDriver` maps the `UIDriver` port onto the driver's wire types,
//! checked against a fake driver with handlers that record what arrives.

mod support;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crampet_device::{
    ActionOutcome, AlertAction, AppState, DeviceAlert, DeviceButton, DeviceFrame, ElementAction,
    ElementQuery, ElementTarget, Method, UIDriver, UIDriverHealth,
};
use crampet_driver_api as api;
use crampet_driver_api::commands::{
    ActCommand, ActivateCommand, AlertCommand, AppStateCommand, HealthCommand, HideKeyboardCommand,
    PressButtonCommand, ScreenFrameCommand, SwipeCommand, VERSION,
};
use crampet_driver_api::{
    ActAction, ActMethod, ActResult, ActTarget, AlertPayload, AlertResult, AppPayload, AppStatus,
    ButtonPayload, DriverCommand, DriverError, DriverErrorCode, ElementType, EmptyPayload,
    FramePayload, HealthInfo, ScreenFrame, SwipePayload,
};
use crampet_driver_client::HttpUIDriver;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Platform, Point, Rect, Size};
use support::{Router, TOKEN, recorder, serve_router, taken};

const APP_ID: &str = "dev.crampet.fixtures.sampleapp";

fn query() -> ElementQuery {
    ElementQuery::identifier("suc.done").native_type("button")
}

fn frame() -> Rect {
    Rect::new(24.0, 612.0, 342.0, 50.0)
}

/// Runs `body` against a driver whose routes `configure` sets up.
async fn with_driver<F, Fut>(configure: impl FnOnce(&mut Router), body: F)
where
    F: FnOnce(HttpUIDriver) -> Fut,
    Fut: Future<Output = ()>,
{
    let mut router = Router::new();
    configure(&mut router);
    let server = serve_router(Some(TOKEN), router).await;
    body(server.driver()).await;
}

/// Runs `body` against a driver that answers `command` with `result`; the payloads it received.
async fn payloads<C, F, Fut>(command: C, result: C::Result, body: F) -> Vec<C::Payload>
where
    C: DriverCommand,
    C::Payload: Clone + Send + 'static,
    C::Result: Clone + Send + Sync + 'static,
    F: FnOnce(HttpUIDriver) -> Fut,
    Fut: Future<Output = ()>,
{
    let received = recorder::<C::Payload>();
    let recording = received.clone();
    with_driver(
        move |router| {
            router.handle(command, move |payload: C::Payload| {
                recording.lock().unwrap().push(payload);
                let result = result.clone();
                async move { Ok(result) }
            });
        },
        body,
    )
    .await;
    taken(&received)
}

fn refusing<C: DriverCommand>(command: C, error: DriverError) -> impl FnOnce(&mut Router)
where
    C::Payload: Send + 'static,
    C::Result: Send + 'static,
{
    move |router| {
        router.handle(command, move |_| {
            let error = error.clone();
            async move { Err(error) }
        });
    }
}

// act

#[tokio::test]
async fn every_action_reaches_the_driver() {
    let actions = [
        (ElementAction::Tap, ActAction::Tap {}),
        (ElementAction::DoubleTap, ActAction::DoubleTap {}),
        (
            ElementAction::LongPress(Duration::from_millis(1500)),
            ActAction::LongPress { duration_ms: 1500 },
        ),
        (
            ElementAction::TypeText {
                text: "hello".into(),
                replace: true,
            },
            ActAction::TypeText {
                text: "hello".into(),
                replace: true,
            },
        ),
        (
            ElementAction::TypeText {
                text: "more".into(),
                replace: false,
            },
            ActAction::TypeText {
                text: "more".into(),
                replace: false,
            },
        ),
        (ElementAction::Clear, ActAction::Clear {}),
        (ElementAction::ScrollIntoView, ActAction::ScrollIntoView {}),
    ];
    for (action, wire) in actions {
        let answer = ActResult {
            method: ActMethod::Element,
            resolved_frame: Some(frame()),
            matches: 1,
            duration_ms: 5,
        };
        let received = payloads(ActCommand, answer, |driver| async move {
            let outcome = driver
                .act(
                    &action,
                    &ElementTarget::Element {
                        query: query(),
                        expected_frame: Some(frame()),
                    },
                    APP_ID,
                    Duration::from_millis(2500),
                )
                .await
                .unwrap();
            assert_eq!(
                outcome,
                ActionOutcome {
                    method: Method::Element,
                    resolved_frame: Some(frame()),
                    matches: 1,
                }
            );
        })
        .await;
        let payload = &received[0];
        assert_eq!(payload.app_id, APP_ID);
        assert_eq!(payload.action, wire);
        assert_eq!(payload.timeout_ms, 2500);
        assert_eq!(
            payload.target,
            ActTarget::Element {
                query: api::ElementQuery::by_identifier("suc.done").of_type(ElementType::BUTTON),
                expected_frame: Some(frame()),
            }
        );
    }
}

#[tokio::test]
async fn queries_keep_every_key() {
    let answer = ActResult {
        method: ActMethod::Element,
        resolved_frame: None,
        matches: 3,
        duration_ms: 5,
    };
    let received = payloads(ActCommand, answer, |driver| async move {
        let query = ElementQuery::new(
            Some("cell".into()),
            Some("row".into()),
            Some("Single-use card".into()),
            Some("Card".into()),
        )
        .unwrap()
        .index(2);
        driver
            .act(
                &ElementAction::Tap,
                &ElementTarget::Element {
                    query,
                    expected_frame: None,
                },
                APP_ID,
                Duration::from_secs(1),
            )
            .await
            .unwrap();
    })
    .await;
    let wire = api::ElementQuery::by_identifier("row")
        .with_label("Single-use card")
        .with_text("Card")
        .of_type(ElementType::new("cell"))
        .at_index(2);
    let targets: Vec<_> = received.into_iter().map(|p| p.target).collect();
    assert_eq!(
        targets,
        [ActTarget::Element {
            query: wire,
            expected_frame: None,
        }]
    );
}

#[tokio::test]
async fn point_targets_are_sent_as_points() {
    let answer = ActResult {
        method: ActMethod::Point,
        resolved_frame: None,
        matches: 0,
        duration_ms: 5,
    };
    let received = payloads(ActCommand, answer, |driver| async move {
        let outcome = driver
            .act(
                &ElementAction::LongPress(Duration::from_secs(1)),
                &ElementTarget::Point(Point::new(120.0, 340.5)),
                APP_ID,
                Duration::from_secs(1),
            )
            .await
            .unwrap();
        assert_eq!(
            outcome,
            ActionOutcome {
                method: Method::Point,
                resolved_frame: None,
                matches: 0,
            }
        );
    })
    .await;
    let targets: Vec<_> = received.iter().map(|p| p.target.clone()).collect();
    assert_eq!(targets, [ActTarget::Point { x: 120.0, y: 340.5 }]);
    let actions: Vec<_> = received.into_iter().map(|p| p.action).collect();
    assert_eq!(actions, [ActAction::LongPress { duration_ms: 1000 }]);
}

#[tokio::test]
async fn the_fallback_is_reported() {
    let answer = ActResult {
        method: ActMethod::CoordinateAtResolvedFrame,
        resolved_frame: Some(frame()),
        matches: 2,
        duration_ms: 5,
    };
    payloads(ActCommand, answer, |driver| async move {
        let outcome = driver
            .act(
                &ElementAction::Tap,
                &ElementTarget::Element {
                    query: query().index(1),
                    expected_frame: None,
                },
                APP_ID,
                Duration::from_secs(1),
            )
            .await
            .unwrap();
        assert_eq!(
            outcome,
            ActionOutcome {
                method: Method::CoordinateAtResolvedFrame,
                resolved_frame: Some(frame()),
                matches: 2,
            }
        );
    })
    .await;
}

#[tokio::test]
async fn refusals_keep_their_code() {
    let refusals = [
        (DriverErrorCode::TargetNotFound, Code::TargetNotFound),
        (DriverErrorCode::TargetAmbiguous, Code::TargetAmbiguous),
        (DriverErrorCode::TargetMoved, Code::TargetMoved),
        (DriverErrorCode::TargetNotHittable, Code::TargetNotHittable),
        (DriverErrorCode::NotFocused, Code::NotFocused),
        (DriverErrorCode::AppNotRunning, Code::AppNotRunning),
        (DriverErrorCode::XctestException, Code::XctestException),
        (DriverErrorCode::InvalidArguments, Code::InvalidArguments),
        (DriverErrorCode::Unsupported, Code::Unsupported),
    ];
    for (wire, code) in refusals {
        let refusal = DriverError::new(wire, "Refused").with_hint("Observe again");
        with_driver(refusing(ActCommand, refusal), |driver| async move {
            let error = driver
                .act(
                    &ElementAction::Tap,
                    &ElementTarget::Element {
                        query: query(),
                        expected_frame: None,
                    },
                    APP_ID,
                    Duration::from_secs(1),
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(error.code.as_str(), wire.as_str());
            assert_eq!(error.message, "Refused");
            assert_eq!(error.hint.as_deref(), Some("Observe again"));
        })
        .await;
    }
}

// Health and app state

fn health(protocol_version: i64) -> HealthInfo {
    HealthInfo {
        protocol_version,
        driver_version: "0.1.0".into(),
        platform: Platform::Ios,
        os_version: "27.0".into(),
        device_name: "iPhone 17".into(),
        uptime_ms: 4200,
        supported_commands: vec!["/v1/health".into()],
    }
}

#[tokio::test]
async fn health_is_mapped() {
    payloads(HealthCommand, health(VERSION), |driver| async move {
        let health = driver.health().await.unwrap();
        assert_eq!(
            health,
            UIDriverHealth {
                driver_version: "0.1.0".into(),
                os_version: "27.0".into(),
                device_name: "iPhone 17".into(),
                uptime: Duration::from_millis(4200),
            }
        );
    })
    .await;
}

#[tokio::test]
async fn another_protocol_is_a_mismatch() {
    payloads(HealthCommand, health(VERSION + 1), |driver| async move {
        let error = driver.health().await.unwrap_err();
        assert_eq!(error.code, Code::DriverProtocolMismatch);
        assert_eq!(
            error,
            CrampetError::new(
                Code::DriverProtocolMismatch,
                "The driver speaks protocol v2; this host needs v1"
            )
            .with_hint("Rebuild the driver")
        );
    })
    .await;
}

#[tokio::test]
async fn app_states_are_mapped() {
    let states = [
        (api::AppState::NotRunning, AppState::NotRunning),
        (api::AppState::Background, AppState::Background),
        (api::AppState::Foreground, AppState::Foreground),
        (api::AppState::Unknown, AppState::Unknown),
    ];
    for (wire, state) in states {
        let asked = recorder::<String>();
        let (state_asked, activate_asked) = (asked.clone(), asked.clone());
        with_driver(
            move |router| {
                router.handle(AppStateCommand, move |payload: AppPayload| {
                    state_asked
                        .lock()
                        .unwrap()
                        .push(format!("state {}", payload.app_id));
                    async move {
                        Ok(AppStatus {
                            app_id: payload.app_id,
                            state: wire,
                        })
                    }
                });
                router.handle(ActivateCommand, move |payload: AppPayload| {
                    activate_asked
                        .lock()
                        .unwrap()
                        .push(format!("activate {}", payload.app_id));
                    async move {
                        Ok(AppStatus {
                            app_id: payload.app_id,
                            state: wire,
                        })
                    }
                });
            },
            |driver| async move {
                let current = driver.app_state(APP_ID).await.unwrap();
                let activated = driver.activate(APP_ID).await.unwrap();
                assert_eq!([current, activated], [state, state]);
            },
        )
        .await;
        assert_eq!(
            taken(&asked),
            [format!("state {APP_ID}"), format!("activate {APP_ID}")]
        );
    }
}

// Gestures and buttons

#[tokio::test]
async fn swipes_are_raw_points() {
    let received = payloads(SwipeCommand, EmptyPayload {}, |driver| async move {
        driver
            .swipe(
                Point::new(200.0, 300.0),
                Point::new(200.0, 750.0),
                Duration::from_millis(250),
            )
            .await
            .unwrap();
    })
    .await;
    assert_eq!(
        received,
        [SwipePayload {
            from: Point::new(200.0, 300.0),
            to: Point::new(200.0, 750.0),
            duration_ms: 250,
        }]
    );
}

#[tokio::test]
async fn buttons_are_mapped() {
    for (button, wire) in [
        (DeviceButton::Home, api::Button::Home),
        (DeviceButton::Back, api::Button::Back),
    ] {
        let received = payloads(PressButtonCommand, EmptyPayload {}, |driver| async move {
            driver.press_button(button).await.unwrap();
        })
        .await;
        assert_eq!(received, [ButtonPayload { button: wire }]);
    }
}

#[tokio::test]
async fn a_button_the_platform_lacks_is_unsupported() {
    let refusal = DriverError::new(DriverErrorCode::Unsupported, "iOS has no back button");
    with_driver(refusing(PressButtonCommand, refusal), |driver| async move {
        let error = driver.press_button(DeviceButton::Back).await.unwrap_err();
        assert_eq!(
            error,
            CrampetError::new(Code::Unsupported, "iOS has no back button")
        );
    })
    .await;
}

#[tokio::test]
async fn hide_keyboard_names_the_app() {
    let received = payloads(HideKeyboardCommand, EmptyPayload {}, |driver| async move {
        driver.hide_keyboard(APP_ID).await.unwrap();
    })
    .await;
    assert_eq!(received, [AppPayload::new(APP_ID)]);
}

// Alerts

fn wire_alert() -> api::Alert {
    api::Alert {
        title: Some("“SampleApp” Would Like to Send You Notifications".into()),
        message: Some("Alerts, sounds…".into()),
        buttons: vec!["Don’t Allow".into(), "Allow".into()],
    }
}

fn alert() -> DeviceAlert {
    DeviceAlert {
        title: Some("“SampleApp” Would Like to Send You Notifications".into()),
        message: Some("Alerts, sounds…".into()),
        buttons: vec!["Don’t Allow".into(), "Allow".into()],
    }
}

fn alert_payload(action: api::AlertAction, timeout_ms: i64) -> AlertPayload {
    AlertPayload {
        action,
        app_id: Some(APP_ID.into()),
        timeout_ms,
    }
}

#[tokio::test]
async fn reading_an_alert() {
    let received = recorder::<AlertPayload>();
    let recording = received.clone();
    with_driver(
        move |router| {
            router.handle(AlertCommand, move |payload: AlertPayload| {
                let mut received = recording.lock().unwrap();
                received.push(payload);
                let alert = (received.len() == 1).then(wire_alert);
                async move { Ok(AlertResult { alert }) }
            });
        },
        |driver| async move {
            let showing = driver
                .alert(APP_ID, Duration::from_millis(1500))
                .await
                .unwrap();
            let gone = driver.alert(APP_ID, Duration::ZERO).await.unwrap();
            assert_eq!(showing, Some(alert()));
            assert_eq!(gone, None);
        },
    )
    .await;
    assert_eq!(
        taken(&received),
        [
            alert_payload(api::AlertAction::Get {}, 1500),
            alert_payload(api::AlertAction::Get {}, 0),
        ]
    );
}

#[tokio::test]
async fn answering_an_alert() {
    let actions = [
        (AlertAction::Accept, api::AlertAction::Accept {}),
        (AlertAction::Dismiss, api::AlertAction::Dismiss {}),
        (
            AlertAction::TapButton("Allow".into()),
            api::AlertAction::TapButton {
                label: "Allow".into(),
            },
        ),
    ];
    for (action, wire) in actions {
        let answer = AlertResult {
            alert: Some(wire_alert()),
        };
        let received = payloads(AlertCommand, answer, |driver| async move {
            let answered = driver
                .handle_alert(&action, APP_ID, Duration::from_secs(2))
                .await
                .unwrap();
            assert_eq!(answered, alert());
        })
        .await;
        assert_eq!(received, [alert_payload(wire, 2000)]);
    }
}

#[tokio::test]
async fn answering_no_alert_is_alert_not_found() {
    let refusal = DriverError::new(
        DriverErrorCode::AlertNotFound,
        "No alert or prompt is showing",
    );
    with_driver(refusing(AlertCommand, refusal), |driver| async move {
        let error = driver
            .handle_alert(&AlertAction::Accept, APP_ID, Duration::from_millis(100))
            .await
            .unwrap_err();
        assert_eq!(error.code, Code::AlertNotFound);
    })
    .await;
}

#[tokio::test]
async fn a_missing_alert_button_is_target_not_found() {
    let refusal = DriverError::new(
        DriverErrorCode::TargetNotFound,
        "The alert has no \"Later\" button",
    )
    .with_hint("Buttons: Don’t Allow, Allow");
    with_driver(refusing(AlertCommand, refusal), |driver| async move {
        let error = driver
            .handle_alert(
                &AlertAction::TapButton("Later".into()),
                APP_ID,
                Duration::from_secs(1),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, Code::TargetNotFound);
        assert_eq!(error.hint.as_deref(), Some("Buttons: Don’t Allow, Allow"));
    })
    .await;
}

// screenFrame

fn captured_at() -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(1_792_000_000_500)
}

#[tokio::test]
async fn a_frame_is_fetched_at_the_scale_asked() {
    let scales = recorder::<f64>();
    let recording = scales.clone();
    with_driver(
        move |router| {
            router.handle_raw(ScreenFrameCommand, move |payload: FramePayload| {
                recording.lock().unwrap().push(payload.scale);
                async move {
                    Ok(ScreenFrame {
                        jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9],
                        width: 196,
                        height: 426,
                        capture: payload.capture,
                        captured_at: captured_at(),
                        capture_ms: 104,
                    })
                }
            });
        },
        |driver| async move {
            let frame = driver.screen_frame(0.25).await.unwrap();
            assert_eq!(
                frame,
                DeviceFrame {
                    jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9],
                    size: Size::new(196.0, 426.0),
                    captured_at: captured_at(),
                }
            );
        },
    )
    .await;
    assert_eq!(taken(&scales), [0.25]);
}

#[tokio::test]
async fn a_frame_that_fails_keeps_its_code() {
    with_driver(
        |router| {
            router.handle_raw(ScreenFrameCommand, |_| async {
                Err(DriverError::new(
                    DriverErrorCode::Unsupported,
                    "No screenshot",
                ))
            });
        },
        |driver| async move {
            let error = driver.screen_frame(0.5).await.unwrap_err();
            assert_eq!(error.code, Code::Unsupported);
        },
    )
    .await;
}

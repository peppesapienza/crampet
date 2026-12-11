//! `DriverClientTests`: `DriverClient` against a fake driver with `DriverRouter`'s semantics on
//! 127.0.0.1.

mod support;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crampet_driver_api::commands::{
    ActCommand, AppStateCommand, HealthCommand, ScreenFrameCommand, ScreenshotCommand,
    ShutdownCommand,
};
use crampet_driver_api::{
    ActAction, ActPayload, ActTarget, AppPayload, AppState, AppStatus, DriverError,
    DriverErrorCode, ElementQuery, EmptyPayload, FrameCapture, FramePayload, HealthInfo,
    ScreenFrame,
};
use crampet_driver_client::DriverClient;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform};
use support::{Reply, Router, TOKEN, free_port, recorder, serve, serve_router, taken};

fn health() -> HealthInfo {
    HealthInfo {
        protocol_version: 1,
        driver_version: "test".into(),
        platform: Platform::Ios,
        os_version: "27.0".into(),
        device_name: "Test".into(),
        uptime_ms: 1,
        supported_commands: vec!["/v1/health".into()],
    }
}

fn tap() -> ActPayload {
    ActPayload::new(
        "app",
        ActTarget::Element {
            query: ElementQuery::by_identifier("id"),
            expected_frame: None,
        },
        ActAction::Tap {},
    )
}

fn captured_at() -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(1_792_000_000_500)
}

#[test]
fn printing_never_shows_the_token() {
    let client = DriverClient::on_port(1, Some(TOKEN.to_owned()));
    for printed in [
        client.to_string(),
        format!("{client:?}"),
        format!("{client:#?}"),
    ] {
        assert!(!printed.contains(TOKEN), "{printed}");
    }
    assert_eq!(
        client.to_string(),
        "DriverClient(baseURL: http://127.0.0.1:1, token: <redacted>)"
    );
}

#[tokio::test]
async fn health_succeeds() {
    let mut router = Router::new();
    router.handle(HealthCommand, |_| async { Ok(health()) });
    let server = serve_router(Some(TOKEN), router).await;
    let answered = server
        .client()
        .send(HealthCommand, EmptyPayload {}, None)
        .await
        .unwrap();
    assert_eq!(answered, health());
}

#[tokio::test]
async fn payloads_reach_the_handler() {
    let mut router = Router::new();
    router.handle(AppStateCommand, |payload: AppPayload| async move {
        Ok(AppStatus {
            app_id: payload.app_id,
            state: AppState::Foreground,
        })
    });
    let server = serve_router(Some(TOKEN), router).await;
    let status = server
        .client()
        .send(
            AppStateCommand,
            AppPayload::new("dev.crampet.fixtures.sampleapp"),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        status,
        AppStatus {
            app_id: "dev.crampet.fixtures.sampleapp".into(),
            state: AppState::Foreground,
        }
    );
}

#[tokio::test]
async fn driver_errors_map_to_crampet_errors() {
    let mut router = Router::new();
    router.handle(ActCommand, |_| async {
        Err(
            DriverError::new(DriverErrorCode::TargetNotFound, "No match")
                .with_hint("Observe again"),
        )
    });
    let server = serve_router(Some(TOKEN), router).await;
    let error = server
        .client()
        .send(ActCommand, tap(), None)
        .await
        .unwrap_err();
    assert_eq!(
        error,
        CrampetError::new(Code::TargetNotFound, "No match").with_hint("Observe again")
    );
}

#[tokio::test]
async fn wrong_token_is_driver_unavailable() {
    let mut router = Router::new();
    router.handle(HealthCommand, |_| async { Ok(health()) });
    let server = serve_router(Some(TOKEN), router).await;
    let error = DriverClient::on_port(server.port, Some("wrong".into()))
        .send(HealthCommand, EmptyPayload {}, None)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::DriverUnavailable);
    assert!(error.message.contains("rejected the token"), "{error}");
}

#[tokio::test]
async fn empty_payload_commands() {
    let shutdowns = recorder::<()>();
    let mut router = Router::new();
    let counted = shutdowns.clone();
    router.handle(ShutdownCommand, move |_| {
        counted.lock().unwrap().push(());
        async { Ok(EmptyPayload {}) }
    });
    let server = serve_router(Some(TOKEN), router).await;
    let client = server.client();
    let shutdown = client
        .send(ShutdownCommand, EmptyPayload {}, None)
        .await
        .unwrap();
    assert_eq!(shutdown, EmptyPayload {});
    assert_eq!(taken(&shutdowns).len(), 1);

    let error = client
        .send(ScreenshotCommand, EmptyPayload {}, None)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::DriverProtocolMismatch);
}

#[tokio::test]
async fn slow_driver_is_timeout() {
    let mut router = Router::new();
    router.handle(HealthCommand, |_| async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        Ok(health())
    });
    let server = serve_router(Some(TOKEN), router).await;
    let error = server
        .client()
        .send(
            HealthCommand,
            EmptyPayload {},
            Some(Duration::from_millis(300)),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Timeout);
    assert_eq!(
        error.message,
        "The driver didn't answer GET /v1/health in 0.3 seconds"
    );
}

#[tokio::test]
async fn unexpected_body_is_protocol_mismatch() {
    let server = serve(|_| {
        Box::pin(async {
            Reply {
                status: 200,
                headers: Vec::new(),
                body: b"<html>".to_vec(),
            }
        })
    })
    .await;
    let error = server
        .client()
        .send(HealthCommand, EmptyPayload {}, None)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::DriverProtocolMismatch);
    assert_eq!(
        error.message,
        "GET /v1/health answered HTTP 200 with an unexpected body: <html>"
    );
}

#[tokio::test]
async fn fetches_a_frame() {
    let mut router = Router::new();
    // Echoes the payload in the size, so the test sees what arrived.
    router.handle_raw(ScreenFrameCommand, |payload: FramePayload| async move {
        #[expect(clippy::cast_possible_truncation, reason = "whole percentages")]
        Ok(ScreenFrame {
            jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9],
            width: (payload.scale * 100.0) as i64,
            height: (payload.quality * 100.0) as i64,
            capture: payload.capture,
            captured_at: captured_at(),
            capture_ms: 104,
        })
    });
    let server = serve_router(Some(TOKEN), router).await;
    let fetched = server
        .client()
        .send_raw(
            ScreenFrameCommand,
            FramePayload {
                scale: 0.33,
                quality: 0.5,
                capture: FrameCapture::MainActor,
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        fetched,
        ScreenFrame {
            jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9],
            width: 33,
            height: 50,
            capture: FrameCapture::MainActor,
            captured_at: captured_at(),
            capture_ms: 104,
        }
    );
}

#[tokio::test]
async fn frame_failures_map_to_crampet_errors() {
    let mut router = Router::new();
    router.handle_raw(ScreenFrameCommand, |_| async {
        Err(DriverError::new(DriverErrorCode::Unsupported, "No screenshot").with_hint("mainActor"))
    });
    let server = serve_router(Some(TOKEN), router).await;
    let client = server.client();
    let error = client
        .send_raw(ScreenFrameCommand, FramePayload::default(), None)
        .await
        .unwrap_err();
    assert_eq!(
        error,
        CrampetError::new(Code::Unsupported, "No screenshot").with_hint("mainActor")
    );

    let invalid = client
        .send_raw(
            ScreenFrameCommand,
            FramePayload {
                scale: 3.0,
                ..FramePayload::default()
            },
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(invalid.code, Code::InvalidArguments);
}

#[tokio::test]
async fn frame_without_its_headers_is_protocol_mismatch() {
    let server = serve(|_| {
        Box::pin(async {
            Reply {
                status: 200,
                headers: vec![("Content-Type".into(), "image/jpeg".into())],
                body: vec![0xFF],
            }
        })
    })
    .await;
    let error = server
        .client()
        .send_raw(ScreenFrameCommand, FramePayload::default(), None)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::DriverProtocolMismatch);
}

#[tokio::test]
async fn no_driver_is_driver_unavailable() {
    let port = free_port().await;
    let error = DriverClient::on_port(port, Some(TOKEN.into()))
        .send(HealthCommand, EmptyPayload {}, None)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::DriverUnavailable);
    assert!(
        error
            .message
            .starts_with("Can't reach the driver for GET /v1/health: "),
        "{error}"
    );
}

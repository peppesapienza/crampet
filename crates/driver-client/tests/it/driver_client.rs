//! What `DriverClient` does when there is no good answer. Requests and answers are
//! `contract.rs`'s.

use crate::support;

use std::time::Duration;

use crampet_driver_api::commands::{HealthCommand, ScreenFrameCommand};
use crampet_driver_api::{EmptyPayload, FramePayload};
use crampet_driver_client::DriverClient;
use crampet_primitives::error::Code;
use support::{Reply, Router, TOKEN, free_port, serve, serve_router};

#[test]
fn printing_the_client_never_shows_the_token() {
    // Given a client holding a token
    let client = DriverClient::on_port(1, Some(TOKEN.to_owned()));

    // When it's printed every way
    let printed = [
        client.to_string(),
        format!("{client:?}"),
        format!("{client:#?}"),
    ];

    // Then the token is redacted
    for printed in printed {
        assert!(!printed.contains(TOKEN), "{printed}");
    }
    assert!(client.to_string().contains("<redacted>"), "{client}");
}

#[tokio::test(start_paused = true)]
async fn a_driver_that_doesnt_answer_in_time_is_a_timeout() {
    // Given a driver that never answers
    let mut router = Router::new();
    router.handle(HealthCommand, |_| async {
        std::future::pending::<()>().await;
        unreachable!()
    });
    let server = serve_router(Some(TOKEN), router).await;

    // When a command is sent with its own timeout
    let timeout = Some(Duration::from_millis(300));
    let error = server
        .client()
        .send(HealthCommand, EmptyPayload {}, timeout)
        .await
        .unwrap_err();

    // Then the error says what wasn't answered, and for how long
    assert_eq!(error.code, Code::Timeout);
    assert_eq!(
        error.message,
        "The driver didn't answer GET /v1/health in 0.3 seconds"
    );
}

#[tokio::test]
async fn an_answer_the_client_cant_read_is_a_protocol_mismatch() {
    // Given a driver that answers 200 with something that is neither envelope nor frame
    let server = serve(|_| {
        Box::pin(async {
            Reply {
                status: 200,
                headers: vec![("Content-Type".into(), "image/jpeg".into())],
                body: b"<html>".to_vec(),
            }
        })
    })
    .await;
    let client = server.client();

    // When a JSON command and a raw one are sent
    let json = client.send(HealthCommand, EmptyPayload {}, None).await;
    let frame = client
        .send_raw(ScreenFrameCommand, FramePayload::default(), None)
        .await;

    // Then both are mismatches, and the JSON one shows the body
    let json = json.unwrap_err();
    assert_eq!(json.code, Code::DriverProtocolMismatch);
    assert_eq!(
        json.message,
        "GET /v1/health answered HTTP 200 with an unexpected body: <html>"
    );
    assert_eq!(frame.unwrap_err().code, Code::DriverProtocolMismatch);
}

#[tokio::test]
async fn no_driver_on_the_port_is_driver_unavailable() {
    // Given a port nothing listens on
    let client = DriverClient::on_port(free_port().await, Some(TOKEN.into()));

    // When a command is sent
    let error = client
        .send(HealthCommand, EmptyPayload {}, None)
        .await
        .unwrap_err();

    // Then the driver is unreachable
    assert_eq!(error.code, Code::DriverUnavailable);
    assert!(
        error
            .message
            .starts_with("Can't reach the driver for GET /v1/health: "),
        "{error}"
    );
}

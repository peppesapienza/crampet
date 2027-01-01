//! What `contracts/driver/` (see `contract.rs`) doesn't show: defaults and refused values.

use std::time::SystemTime;

use crampet_driver_api::{
    ActAction, ActPayload, ActTarget, DriverError, DriverErrorCode, DriverRawBody, ElementQuery,
    ElementType, FrameCapture, FramePayload, ScreenFrame, header, wire,
};
use crampet_primitives::Rect;

#[test]
fn a_new_act_payload_carries_the_documented_defaults() {
    // Given a target and an action
    let target = ActTarget::Element {
        query: ElementQuery::by_identifier("suc.generate").of_type(ElementType::BUTTON),
        expected_frame: Some(Rect::new(24.0, 612.0, 342.0, 50.0)),
    };

    // When a payload is made of them
    let payload = ActPayload::new("dev.crampet.fixtures.sampleapp", target, ActAction::Tap {});

    // Then the fallback, drift and timeout are written out
    assert_eq!(
        String::from_utf8(wire::encode(&payload).unwrap()).unwrap(),
        concat!(
            r#"{"action":{"tap":{}},"allowCoordinateFallback":true,"#,
            r#""appId":"dev.crampet.fixtures.sampleapp","maxFrameDrift":24,"#,
            r#""target":{"element":{"expectedFrame":{"height":50,"width":342,"x":24,"y":612},"#,
            r#""query":{"elementType":"button","identifier":"suc.generate"}}},"timeoutMs":3000}"#
        )
    );
}

#[test]
fn a_frame_request_out_of_range_fails_decoding() {
    // Given requests with one value out of range, unknown or missing
    for text in [
        r#"{"capture":"offMain","quality":0.6,"scale":0}"#,
        r#"{"capture":"offMain","quality":0.6,"scale":1.5}"#,
        r#"{"capture":"offMain","quality":-0.1,"scale":0.5}"#,
        r#"{"capture":"elsewhere","quality":0.6,"scale":0.5}"#,
        r#"{"quality":0.6,"scale":0.5}"#,
    ] {
        // When / Then none decodes
        assert!(
            wire::decode::<FramePayload>(text.as_bytes()).is_err(),
            "{text}"
        );
    }
}

#[test]
fn a_frame_without_its_headers_or_body_is_a_protocol_mismatch() {
    // Given a good frame's headers, and copies of them with the width broken
    let frame = ScreenFrame {
        jpeg: vec![0xFF],
        width: 1,
        height: 1,
        capture: FrameCapture::MainActor,
        captured_at: SystemTime::now(),
        capture_ms: 1,
    };
    let good = frame.headers();
    let mut wide = good.clone();
    wide.insert(header::WIDTH.into(), "wide".into());
    let mut missing = good.clone();
    missing.remove(header::WIDTH);

    for (name, jpeg, headers) in [
        ("a width that isn't a number", frame.jpeg.clone(), &wide),
        ("no width", frame.jpeg, &missing),
        ("no body", Vec::new(), &good),
    ] {
        // When it's read back
        let result: Result<ScreenFrame, DriverError> =
            ScreenFrame::from_raw(jpeg, |header| headers.get(header).cloned());

        // Then it's refused
        let code = result.unwrap_err().code;
        assert_eq!(code, DriverErrorCode::ProtocolMismatch, "{name}");
    }
}

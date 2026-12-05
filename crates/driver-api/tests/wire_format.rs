//! Ported from `Tests/DriverTests/WireFormatTests.swift`, case by case.

use std::any::TypeId;
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crampet_driver_api::commands::{
    ALL, ActCommand, HealthCommand, HideKeyboardCommand, ScreenFrameCommand, ShutdownCommand,
    SnapshotCommand, SwipeCommand,
};
use crampet_driver_api::{
    ActAction, ActPayload, ActResult, ActTarget, AppPayload, AppState, AppStatus, DriverCommand,
    DriverEndpoint, DriverError, DriverErrorCode, DriverRawBody, DriverRequest, DriverResponse,
    ElementQuery, ElementType, EmptyPayload, FrameCapture, FramePayload, HttpMethod, Orientation,
    RawNode, RawSnapshot, ScreenFrame, SnapshotPayload, header, wire,
};
use crampet_primitives::{Rect, Size};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// `value` as the driver puts it on the wire.
fn wire_json(value: &impl Serialize) -> String {
    String::from_utf8(wire::encode(value).unwrap()).unwrap()
}

fn decode_wire<T: DeserializeOwned>(text: &str) -> Result<T, serde_json::Error> {
    wire::decode(text.as_bytes())
}

fn round_trip<T: Serialize + DeserializeOwned>(value: &T) -> T {
    wire::decode(&wire::encode(value).unwrap()).unwrap()
}

#[test]
fn act_payload_matches_documented_shape() {
    let payload = ActPayload::new(
        "dev.crampet.fixtures.sampleapp",
        ActTarget::Element {
            query: ElementQuery::by_identifier("suc.generate").of_type(ElementType::BUTTON),
            expected_frame: Some(Rect::new(24.0, 612.0, 342.0, 50.0)),
        },
        ActAction::Tap {},
    );
    assert_eq!(
        wire_json(&payload),
        concat!(
            r#"{"action":{"tap":{}},"allowCoordinateFallback":true,"#,
            r#""appId":"dev.crampet.fixtures.sampleapp","maxFrameDrift":24,"#,
            r#""target":{"element":{"expectedFrame":{"height":50,"width":342,"x":24,"y":612},"#,
            r#""query":{"elementType":"button","identifier":"suc.generate"}}},"timeoutMs":3000}"#
        )
    );
}

#[test]
fn point_target_and_actions_with_arguments() {
    assert_eq!(
        wire_json(&ActTarget::Point { x: 10.0, y: 20.0 }),
        r#"{"point":{"x":10,"y":20}}"#
    );
    assert_eq!(
        wire_json(&ActAction::TypeText {
            text: "a@b.c".into(),
            replace: true
        }),
        r#"{"typeText":{"replace":true,"text":"a@b.c"}}"#
    );
    assert_eq!(
        wire_json(&ActAction::LongPress { duration_ms: 800 }),
        r#"{"longPress":{"durationMs":800}}"#
    );
}

#[test]
fn actions_round_trip() {
    for action in [
        ActAction::Tap {},
        ActAction::DoubleTap {},
        ActAction::LongPress { duration_ms: 500 },
        ActAction::TypeText {
            text: "hi".into(),
            replace: false,
        },
        ActAction::Clear {},
        ActAction::ScrollIntoView {},
    ] {
        assert_eq!(round_trip(&action), action);
    }
}

#[test]
fn request_envelope_carries_the_payload() {
    let request = DriverRequest::new(AppPayload::new("dev.crampet.fixtures.sampleapp"));
    assert_eq!(
        wire_json(&request),
        r#"{"payload":{"appId":"dev.crampet.fixtures.sampleapp"}}"#
    );
    assert_eq!(round_trip(&request), request);
}

#[test]
fn response_envelope() {
    let success = DriverResponse::success(AppStatus {
        app_id: "x".into(),
        state: AppState::Foreground,
    });
    assert_eq!(
        wire_json(&success),
        r#"{"data":{"appId":"x","state":"foreground"},"ok":true}"#
    );
    assert_eq!(success.get().unwrap().state, AppState::Foreground);

    let failure = DriverResponse::<AppStatus>::failure(DriverError::new(
        DriverErrorCode::TargetNotFound,
        "No element matches",
    ));
    assert_eq!(
        wire_json(&failure),
        r#"{"error":{"code":"TARGET_NOT_FOUND","message":"No element matches"},"ok":false}"#
    );
    assert_eq!(
        failure.get().unwrap_err(),
        DriverError::new(DriverErrorCode::TargetNotFound, "No element matches")
    );
}

#[test]
fn snapshot_round_trips() {
    let mut app = RawNode::new(ElementType::APPLICATION, Rect::new(0.0, 0.0, 402.0, 874.0));
    app.label = Some("SampleApp".into());
    let mut password = RawNode::new(
        ElementType::SECURE_TEXT_FIELD,
        Rect::new(16.0, 300.0, 370.0, 44.0),
    );
    password.identifier = Some("signIn.password".into());
    password.placeholder = Some("Password".into());
    password.has_focus = true;
    app.children.push(password);
    let snapshot = RawSnapshot {
        app,
        system: vec![],
        screen: Size::new(402.0, 874.0),
        orientation: Orientation::Portrait,
        duration_ms: 120,
    };
    assert_eq!(round_trip(&snapshot), snapshot);
}

#[test]
fn element_type_is_an_open_plain_string() {
    assert_eq!(wire_json(&ElementType::BUTTON), r#""button""#);
    assert_eq!(
        wire_json(&ElementQuery::by_label("Wi-Fi").of_type(ElementType::SWITCH)),
        r#"{"elementType":"switch","label":"Wi-Fi"}"#
    );

    let text = concat!(
        r#"{"children":[],"elementType":"android.widget.Button","frame":"#,
        r#"{"height":48,"width":120,"x":0,"y":0},"hasFocus":false,"isEnabled":true,"#,
        r#""isSelected":false,"label":"Pay"}"#
    );
    let node: RawNode = decode_wire(text).unwrap();
    assert_eq!(
        node.element_type,
        ElementType::from("android.widget.Button")
    );
    assert_ne!(node.element_type, ElementType::BUTTON);
    assert_eq!(wire_json(&node), text);
    assert_eq!(round_trip(&node), node);
}

#[test]
fn command_paths_are_versioned_and_unique() {
    assert_eq!(ALL.len(), 12);
    assert!(ALL.iter().all(|e| e.path.starts_with("/v1/")));
    let unique: HashSet<_> = ALL.iter().map(|e| e.path).collect();
    assert_eq!(unique.len(), ALL.len());
    for endpoint in ALL {
        let expected = if endpoint.path == HealthCommand::PATH {
            HttpMethod::Get
        } else {
            HttpMethod::Post
        };
        assert_eq!(endpoint.method, expected, "{}", endpoint.path);
    }
}

#[test]
fn frame_payload_matches_documented_shape() {
    assert_eq!(
        wire_json(&FramePayload::default()),
        r#"{"capture":"offMain","quality":0.6,"scale":0.5}"#
    );
    let fallback = FramePayload {
        scale: 1.0,
        quality: 0.8,
        capture: FrameCapture::MainActor,
    };
    assert_eq!(round_trip(&fallback), fallback);
}

#[test]
fn frame_payload_out_of_range_fails_decoding() {
    for text in [
        r#"{"capture":"offMain","quality":0.6,"scale":0}"#,
        r#"{"capture":"offMain","quality":0.6,"scale":1.5}"#,
        r#"{"capture":"offMain","quality":-0.1,"scale":0.5}"#,
        r#"{"capture":"elsewhere","quality":0.6,"scale":0.5}"#,
        r#"{"quality":0.6,"scale":0.5}"#,
    ] {
        assert!(decode_wire::<FramePayload>(text).is_err(), "{text}");
    }
}

#[test]
fn screen_frame_travels_in_the_body_and_headers() {
    let frame = ScreenFrame {
        jpeg: vec![0xFF, 0xD8, 0xFF],
        width: 603,
        height: 1311,
        capture: FrameCapture::OffMain,
        captured_at: UNIX_EPOCH + Duration::from_millis(1_792_000_000_123),
        capture_ms: 104,
    };
    assert_eq!(frame.body(), frame.jpeg.as_slice());
    let expected: BTreeMap<String, String> = [
        ("x-crampet-frame-width", "603"),
        ("x-crampet-frame-height", "1311"),
        ("x-crampet-frame-capture", "offMain"),
        ("x-crampet-frame-captured-at", "1792000000123"),
        ("x-crampet-frame-capture-ms", "104"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    assert_eq!(frame.headers(), expected);
    let headers = frame.headers();
    let read = ScreenFrame::from_raw(frame.jpeg.clone(), |name| headers.get(name).cloned());
    assert_eq!(read.unwrap(), frame);
}

#[test]
fn screen_frame_without_its_headers_or_body_is_protocol_mismatch() {
    let frame = ScreenFrame {
        jpeg: vec![0xFF],
        width: 1,
        height: 1,
        capture: FrameCapture::MainActor,
        captured_at: SystemTime::now(),
        capture_ms: 1,
    };
    let mismatch = |result: Result<ScreenFrame, DriverError>| {
        assert_eq!(result.unwrap_err().code, DriverErrorCode::ProtocolMismatch);
    };
    let mut headers = frame.headers();
    headers.insert(header::WIDTH.into(), "wide".into());
    mismatch(ScreenFrame::from_raw(frame.jpeg.clone(), |n| {
        headers.get(n).cloned()
    }));
    headers.remove(header::WIDTH);
    mismatch(ScreenFrame::from_raw(frame.jpeg.clone(), |n| {
        headers.get(n).cloned()
    }));
    let all = frame.headers();
    mismatch(ScreenFrame::from_raw(Vec::new(), |n| all.get(n).cloned()));
}

fn describe<C: DriverEndpoint>(_: C) -> (HttpMethod, &'static str) {
    (C::METHOD, C::PATH)
}

fn result_type<C: DriverCommand>(_: C) -> TypeId
where
    C::Result: 'static,
{
    TypeId::of::<C::Result>()
}

fn payload_type<C: DriverEndpoint>(_: C) -> TypeId
where
    C::Payload: 'static,
{
    TypeId::of::<C::Payload>()
}

/// Swift infers the command type from `.act`; Rust names it, and the associated types follow.
#[test]
fn static_members_infer_command_types() {
    assert_eq!(describe(ActCommand), (HttpMethod::Post, "/v1/act"));
    assert_eq!(describe(HealthCommand), (HttpMethod::Get, "/v1/health"));
    assert_eq!(
        describe(ScreenFrameCommand),
        (HttpMethod::Post, "/v1/screen/frame")
    );
    assert_eq!(result_type(SnapshotCommand), TypeId::of::<RawSnapshot>());
    assert_eq!(
        payload_type(SnapshotCommand),
        TypeId::of::<SnapshotPayload>()
    );
    assert_eq!(
        payload_type(HideKeyboardCommand),
        TypeId::of::<AppPayload>()
    );
    assert_eq!(payload_type(ShutdownCommand), TypeId::of::<EmptyPayload>());
    assert_eq!(result_type(SwipeCommand), TypeId::of::<EmptyPayload>());
    assert_eq!(result_type(ActCommand), TypeId::of::<ActResult>());
}

//! Conformance with `contracts/driver/` (#169), the files the Swift and the future Android driver
//! answer to: every request the client sends is byte for byte the contract's request file, every
//! response file decodes into the Device value it stands for, and every error envelope maps to
//! its `CrampetError`. `every_contract_file_is_checked` keeps the tables in step with the files.

use crate::support;

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crampet_device::{
    ActionOutcome, AlertAction, AppState, DeviceAlert, DeviceButton, DeviceFrame, ElementAction,
    ElementQuery, ElementTarget, Method, Snapshot, Traits, UiDriver, UiDriverHealth,
};
use crampet_driver_api::commands::{
    ActCommand, ActivateCommand, AlertCommand, AppStateCommand, HealthCommand, HideKeyboardCommand,
    PressButtonCommand, ScreenFrameCommand, ScreenshotCommand, ShutdownCommand, SnapshotCommand,
    SwipeCommand,
};
use crampet_driver_api::{
    DriverCommand, DriverEndpoint, DriverErrorCode, DriverRawCommand, DriverRequest,
    DriverResponse, EmptyPayload, wire,
};
use crampet_driver_client::HttpUiDriver;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Point, Rect, Size};
use support::{Recorded, Reply, Router, TOKEN, serve_router};

const APP_ID: &str = "dev.crampet.fixtures.sampleapp";
const JPEG: [u8; 4] = [0xFF, 0xD8, 0xFF, 0xD9];

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/driver")
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(directory().join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The answer a contract response file stands for: the envelope, or a frame's headers.
fn reply(path: &str) -> Reply {
    if path.contains("/response.headers") {
        let headers: BTreeMap<String, String> = wire::decode(&read(path)).unwrap();
        return Reply {
            status: 200,
            headers: headers
                .into_iter()
                .chain([("Content-Type".to_owned(), "image/jpeg".to_owned())])
                .collect(),
            body: JPEG.to_vec(),
        };
    }
    Reply::json(200, read(path))
}

/// A driver that answers `E` with `answer`, and the requests it got.
async fn serving<E: DriverEndpoint>(answer: Reply) -> support::Server {
    let mut router = Router::new();
    router.answer::<E>(move |_| {
        let answer = answer.clone();
        Box::pin(async move { answer })
    });
    serve_router(Some(TOKEN), router).await
}

/// The one request `call` sent, checked for the token and, on a POST, the JSON content type.
fn only_request(server: &support::Server, post: bool) -> Recorded {
    let requests = server.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    let request = requests.into_iter().next().unwrap();
    let header = |name: &str| {
        request
            .headers
            .get(name)
            .map(|value| value.to_str().unwrap().to_owned())
    };
    assert_eq!(header("authorization"), Some(format!("Bearer {TOKEN}")));
    if post {
        assert_eq!(header("content-type").as_deref(), Some("application/json"));
    }
    request
}

/// Sends the request in `file` through `DriverClient` as `C`; what arrived.
async fn sent_by_the_client<C: DriverCommand>(command: C, file: &str, answer: &str) -> Recorded {
    let request: DriverRequest<C::Payload> = wire::decode(&read(file)).unwrap();
    let server = serving::<C>(reply(answer)).await;
    server
        .client()
        .send(command, request.payload, None)
        .await
        .unwrap_or_else(|error| panic!("{file}: {error}"));
    only_request(&server, C::METHOD == crampet_driver_api::HttpMethod::Post)
}

async fn sent_by_the_client_raw<C: DriverRawCommand>(
    command: C,
    file: &str,
    answer: &str,
) -> Recorded {
    let request: DriverRequest<C::Payload> = wire::decode(&read(file)).unwrap();
    let server = serving::<C>(reply(answer)).await;
    server
        .client()
        .send_raw(command, request.payload, None)
        .await
        .unwrap_or_else(|error| panic!("{file}: {error}"));
    only_request(&server, true)
}

/// Runs `call` against a driver that answers `E` with `answer`; what it sent and returned.
async fn through_the_port<E, T, F, Fut>(answer: &str, call: F) -> (Recorded, T)
where
    E: DriverEndpoint,
    F: FnOnce(HttpUiDriver) -> Fut,
    Fut: Future<Output = Result<T, CrampetError>>,
{
    let server = serving::<E>(reply(answer)).await;
    let returned = call(server.driver())
        .await
        .unwrap_or_else(|error| panic!("{answer}: {error}"));
    let post = E::METHOD == crampet_driver_api::HttpMethod::Post;
    (only_request(&server, post), returned)
}

const REQUESTS: &[(&str, &str)] = &[
    ("act", "request.json"),
    ("act", "request.clear.json"),
    ("act", "request.double-tap.json"),
    ("act", "request.long-press-point.json"),
    ("act", "request.scroll-into-view.json"),
    ("act", "request.type-text.json"),
    ("activate", "request.json"),
    ("alert", "request.json"),
    ("alert", "request.accept.json"),
    ("alert", "request.dismiss.json"),
    ("alert", "request.tap-button.json"),
    ("appState", "request.json"),
    ("health", "request.json"),
    ("hideKeyboard", "request.json"),
    ("pressButton", "request.json"),
    ("pressButton", "request.back.json"),
    ("pressButton", "request.volume-down.json"),
    ("pressButton", "request.volume-up.json"),
    ("screenFrame", "request.json"),
    ("screenFrame", "request.main-actor.json"),
    ("screenshot", "request.json"),
    ("shutdown", "request.json"),
    ("snapshot", "request.json"),
    ("snapshot", "request.max-depth.json"),
    ("swipe", "request.json"),
];

#[tokio::test]
async fn every_request_the_client_sends_is_the_contracts() {
    // Given the payload of every request file
    for (name, request) in REQUESTS {
        let file = format!("commands/{name}/{request}");
        let answer = format!("commands/{name}/response.json");

        // When the client sends it
        let sent = match *name {
            "act" => sent_by_the_client(ActCommand, &file, &answer).await,
            "activate" => sent_by_the_client(ActivateCommand, &file, &answer).await,
            "alert" => sent_by_the_client(AlertCommand, &file, &answer).await,
            "appState" => sent_by_the_client(AppStateCommand, &file, &answer).await,
            "health" => sent_by_the_client(HealthCommand, &file, &answer).await,
            "hideKeyboard" => sent_by_the_client(HideKeyboardCommand, &file, &answer).await,
            "pressButton" => sent_by_the_client(PressButtonCommand, &file, &answer).await,
            "screenFrame" => {
                let answer = "commands/screenFrame/response.headers.json";
                sent_by_the_client_raw(ScreenFrameCommand, &file, answer).await
            }
            "screenshot" => sent_by_the_client(ScreenshotCommand, &file, &answer).await,
            "shutdown" => sent_by_the_client(ShutdownCommand, &file, &answer).await,
            "snapshot" => sent_by_the_client(SnapshotCommand, &file, &answer).await,
            "swipe" => sent_by_the_client(SwipeCommand, &file, &answer).await,
            other => panic!("no command {other}"),
        };

        // Then the bytes on the wire are the file's
        if *name == "health" {
            // A GET carries no body; the file is the empty payload the driver reads it as.
            assert_eq!(
                (sent.method.as_str(), sent.body.as_slice()),
                ("GET", &[][..])
            );
            assert_eq!(read(&file), br#"{"payload":{}}"#);
        } else {
            assert_eq!(sent.method, "POST", "{file}");
            assert_eq!(
                String::from_utf8(sent.body).unwrap(),
                String::from_utf8(read(&file)).unwrap(),
                "{file}"
            );
        }
    }
}

fn element(query: ElementQuery, expected_frame: Option<Rect>) -> ElementTarget {
    ElementTarget::Element {
        query,
        expected_frame,
    }
}

/// The requests the `UiDriver` port sends, from Device values. The rest set what the port never
/// does (another drift or fallback, no app, a volume button, a depth, the main actor, a
/// screenshot, shutting down): the client alone sends those.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one table of calls and the files they send"
)]
async fn the_port_sends_the_contracts_requests() {
    // Given the Device values each request file stands for
    let timeout = Duration::from_secs(3);
    let acts = [
        (
            "request.json",
            ElementAction::Tap,
            element(
                ElementQuery::identifier("suc.generate").native_type("button"),
                Some(Rect::new(24.0, 612.0, 342.0, 50.0)),
            ),
        ),
        (
            "request.clear.json",
            ElementAction::Clear,
            element(ElementQuery::text("Total").index(2), None),
        ),
        (
            "request.long-press-point.json",
            ElementAction::LongPress(Duration::from_millis(800)),
            ElementTarget::Point(Point::new(201.0, 437.5)),
        ),
        (
            "request.scroll-into-view.json",
            ElementAction::ScrollIntoView,
            element(
                ElementQuery::new(
                    None,
                    Some("row".into()),
                    Some("Single-use card".into()),
                    None,
                )
                .unwrap()
                .index(1),
                None,
            ),
        ),
        (
            "request.type-text.json",
            ElementAction::TypeText {
                text: "a@b.c / “ü” \\ \"q\"\t".into(),
                replace: true,
            },
            element(
                ElementQuery::identifier("signIn.email").native_type("textField"),
                Some(Rect::new(16.0, 244.333_333_333_333_34, 370.0, 44.0)),
            ),
        ),
    ];
    let mut checked = Vec::new();

    // When each is sent through the port
    for (file, action, target) in acts {
        let (sent, _) = through_the_port::<ActCommand, _, _, _>(
            "commands/act/response.json",
            |driver| async move { driver.act(&action, &target, APP_ID, timeout).await },
        )
        .await;
        checked.push((format!("commands/act/{file}"), sent));
    }

    let (sent, _) = through_the_port::<ActivateCommand, _, _, _>(
        "commands/activate/response.json",
        |d| async move { d.activate(APP_ID).await },
    )
    .await;
    checked.push(("commands/activate/request.json".into(), sent));
    let (sent, _) = through_the_port::<AppStateCommand, _, _, _>(
        "commands/appState/response.json",
        |d| async move { d.app_state(APP_ID).await },
    )
    .await;
    checked.push(("commands/appState/request.json".into(), sent));
    let (sent, ()) = through_the_port::<HideKeyboardCommand, _, _, _>(
        "commands/hideKeyboard/response.json",
        |d| async move { d.hide_keyboard(APP_ID).await },
    )
    .await;
    checked.push(("commands/hideKeyboard/request.json".into(), sent));

    for (file, action) in [
        ("request.accept.json", AlertAction::Accept),
        (
            "request.tap-button.json",
            AlertAction::TapButton("Allow While Using App".into()),
        ),
    ] {
        let (sent, _) = through_the_port::<AlertCommand, _, _, _>(
            "commands/alert/response.json",
            |d| async move {
                d.handle_alert(&action, APP_ID, Duration::from_secs(2))
                    .await
            },
        )
        .await;
        checked.push((format!("commands/alert/{file}"), sent));
    }

    for (file, button) in [
        ("request.json", DeviceButton::Home),
        ("request.back.json", DeviceButton::Back),
    ] {
        let (sent, ()) = through_the_port::<PressButtonCommand, _, _, _>(
            "commands/pressButton/response.json",
            |d| async move { d.press_button(button).await },
        )
        .await;
        checked.push((format!("commands/pressButton/{file}"), sent));
    }

    let (sent, _) = through_the_port::<ScreenFrameCommand, _, _, _>(
        "commands/screenFrame/response.headers.json",
        |d| async move { d.screen_frame(0.5).await },
    )
    .await;
    checked.push(("commands/screenFrame/request.json".into(), sent));
    let (sent, _) = through_the_port::<SnapshotCommand, _, _, _>(
        "commands/snapshot/response.json",
        |d| async move { d.snapshot(APP_ID, 1, true).await },
    )
    .await;
    checked.push(("commands/snapshot/request.json".into(), sent));
    let (sent, ()) =
        through_the_port::<SwipeCommand, _, _, _>("commands/swipe/response.json", |d| async move {
            d.swipe(
                Point::new(201.0, 700.0),
                Point::new(201.0, 200.5),
                Duration::from_millis(500),
            )
            .await
        })
        .await;
    checked.push(("commands/swipe/request.json".into(), sent));
    let (sent, _) = through_the_port::<HealthCommand, _, _, _>(
        "commands/health/response.json",
        |d| async move { d.health().await },
    )
    .await;
    assert_eq!((sent.method.as_str(), sent.body.len()), ("GET", 0));

    // Then the bytes on the wire are the file's
    for (file, sent) in checked {
        assert_eq!(
            String::from_utf8(sent.body).unwrap(),
            String::from_utf8(read(&file)).unwrap(),
            "{file}"
        );
    }
}

async fn act_outcome(file: &str) -> ActionOutcome {
    let target = element(ElementQuery::identifier("suc.generate"), None);
    through_the_port::<ActCommand, _, _, _>(file, |d| async move {
        d.act(&ElementAction::Tap, &target, APP_ID, Duration::from_secs(3))
            .await
    })
    .await
    .1
}

async fn alert_shown(file: &str) -> Option<DeviceAlert> {
    through_the_port::<AlertCommand, _, _, _>(file, |d| async move {
        d.alert(APP_ID, Duration::from_secs(2)).await
    })
    .await
    .1
}

async fn app_state(file: &str) -> AppState {
    let state =
        through_the_port::<AppStateCommand, _, _, _>(
            file,
            |d| async move { d.app_state(APP_ID).await },
        )
        .await
        .1;
    let activated =
        through_the_port::<ActivateCommand, _, _, _>(
            file,
            |d| async move { d.activate(APP_ID).await },
        )
        .await
        .1;
    assert_eq!(state, activated, "{file}");
    state
}

async fn snapshot(file: &str) -> Snapshot {
    through_the_port::<SnapshotCommand, _, _, _>(file, |d| async move {
        d.snapshot(APP_ID, 7, true).await
    })
    .await
    .1
}

async fn frame(file: &str) -> DeviceFrame {
    through_the_port::<ScreenFrameCommand, _, _, _>(
        file,
        |d| async move { d.screen_frame(0.5).await },
    )
    .await
    .1
}

/// The refs and traits of a snapshot's nodes, in pre-order. Their roles and texts are the
/// platform's rules: `crates/device-ios/tests/it/snapshot_contract.rs` checks iOS's.
fn nodes(snapshot: &Snapshot) -> Vec<(String, Traits)> {
    std::iter::once(&snapshot.root)
        .chain(&snapshot.system)
        .flat_map(|surface| surface.pre_order())
        .map(|node| (node.r#ref.to_string(), node.traits))
        .collect()
}

#[tokio::test]
async fn act_responses_decode_into_their_outcome() {
    // Given the act responses
    let resolved = Rect::new(24.0, 612.0, 342.0, 50.0);
    let fallback = Rect::new(24.5, 611.666_666_666_666_6, 342.0, 50.0);
    for (file, method, resolved_frame, matches) in [
        ("response.json", Method::Element, Some(resolved), 1),
        (
            "response.coordinate-fallback.json",
            Method::CoordinateAtResolvedFrame,
            Some(fallback),
            1,
        ),
        ("response.point.json", Method::Point, None, 0),
    ] {
        // When the port acts
        let outcome = act_outcome(&format!("commands/act/{file}")).await;

        // Then the outcome says how, where and how many matched
        let expected = ActionOutcome {
            method,
            resolved_frame,
            matches,
        };
        assert_eq!(outcome, expected, "{file}");
    }
}

#[tokio::test]
async fn alert_responses_decode_into_the_alert_showing() {
    // Given the alert responses
    let location = DeviceAlert {
        title: Some("Allow “SampleApp” to use your location?".into()),
        message: Some("Shows nearby stores.\nYou can change this in Settings.".into()),
        buttons: vec![
            "Allow Once".into(),
            "Allow While Using App".into(),
            "Don’t Allow".into(),
        ],
    };
    let untitled = DeviceAlert {
        title: None,
        message: None,
        buttons: vec!["OK".into()],
    };
    for (file, expected) in [
        ("response.json", Some(location)),
        ("response.none.json", None),
        ("response.untitled.json", Some(untitled)),
    ] {
        // When / Then the port reads the alert, or none
        let shown = alert_shown(&format!("commands/alert/{file}")).await;
        assert_eq!(shown, expected, "{file}");
    }
}

#[tokio::test]
async fn answering_an_alert_the_driver_says_isnt_there_is_a_protocol_mismatch() {
    // Given a driver that accepts an alert but reports none
    let server = serving::<AlertCommand>(reply("commands/alert/response.none.json")).await;

    // When the port answers it
    let error = server
        .driver()
        .handle_alert(&AlertAction::Accept, APP_ID, Duration::from_secs(2))
        .await
        .unwrap_err();

    // Then the driver is at fault
    assert_eq!(error.code, Code::DriverProtocolMismatch);
}

#[tokio::test]
async fn app_state_responses_decode_into_the_state() {
    // Given the app state responses
    for (file, state) in [
        ("activate/response.json", AppState::Foreground),
        ("appState/response.json", AppState::Background),
        ("appState/response.not-running.json", AppState::NotRunning),
        ("appState/response.unknown.json", AppState::Unknown),
    ] {
        // When / Then the port reads it
        assert_eq!(
            app_state(&format!("commands/{file}")).await,
            state,
            "{file}"
        );
    }
}

#[tokio::test]
async fn the_health_response_decodes_into_the_drivers_health() {
    // Given the health response
    let file = "commands/health/response.json";

    // When the port asks for health
    let (_, health) =
        through_the_port::<HealthCommand, _, _, _>(file, |d| async move { d.health().await }).await;

    // Then it says which driver runs where, and for how long
    let expected = UiDriverHealth {
        driver_version: "0.0.1".into(),
        os_version: "27.0".into(),
        device_name: "iPhone 17".into(),
        uptime: Duration::from_millis(12034),
    };
    assert_eq!(health, expected);
}

#[tokio::test]
async fn the_snapshot_response_decodes_with_refs_and_traits() {
    // Given the signed-in screen's response
    let file = "commands/snapshot/response.json";

    // When the port takes it
    let signed_in = snapshot(file).await;

    // Then the nodes are numbered in pre-order, with their traits
    assert_eq!(
        (signed_in.generation, signed_in.app_id.as_str()),
        (7, APP_ID)
    );
    assert_eq!(signed_in.screen, Size::new(402.0, 874.0));
    let enabled = Traits::ENABLED;
    assert_eq!(
        nodes(&signed_in),
        [
            ("e1".into(), enabled),
            ("e2".into(), enabled),
            ("e3".into(), enabled),
            ("e4".into(), enabled),
            ("e5".into(), enabled | Traits::FOCUSED),
            ("e6".into(), enabled | Traits::SELECTED),
            ("e7".into(), Traits::NONE),
            ("e8".into(), enabled),
            ("e9".into(), enabled),
            ("e10".into(), enabled),
        ]
    );
}

#[tokio::test]
async fn turned_and_foreign_snapshot_responses_decode() {
    // Given rotated screens
    for file in ["response.landscape-right.json", "response.upside-down.json"] {
        // When / Then the screen's size is the driver's
        let turned = snapshot(&format!("commands/snapshot/{file}")).await;
        assert_eq!(turned.screen, Size::new(402.0, 874.0), "{file}");
        assert_eq!(nodes(&turned), [("e1".into(), Traits::ENABLED)], "{file}");
    }

    // When a screen with element types of no known platform is taken
    let foreign = snapshot("commands/snapshot/response.unknown-element-type.json").await;

    // Then the native types are kept
    assert_eq!(foreign.screen, Size::new(874.0, 402.0));
    let types: BTreeSet<&str> = foreign
        .root
        .pre_order()
        .into_iter()
        .map(|node| node.native_type.as_str())
        .collect();
    assert_eq!(
        types,
        BTreeSet::from([
            "aFutureXcodeType",
            "android.widget.Button",
            "android.widget.FrameLayout"
        ])
    );
}

#[tokio::test]
async fn screen_frame_responses_decode_into_device_frames() {
    // Given the frame responses' headers
    for (file, size, at_ms) in [
        (
            "response.headers.json",
            Size::new(603.0, 1311.0),
            1_792_000_000_123,
        ),
        (
            "response.headers.main-actor.json",
            Size::new(1206.0, 2622.0),
            1_792_000_001_000,
        ),
    ] {
        // When the port takes a frame
        let taken = frame(&format!("commands/screenFrame/{file}")).await;

        // Then it holds the body, the size and the time of capture
        let expected = DeviceFrame {
            jpeg: JPEG.to_vec(),
            size,
            captured_at: UNIX_EPOCH + Duration::from_millis(at_ms),
        };
        assert_eq!(taken, expected, "{file}");
    }
}

/// These two commands have no Device value: the client's answer is checked.
#[tokio::test]
async fn screenshot_and_shutdown_responses_decode_in_the_client() {
    // Given a driver that answers with each response file
    let screenshots =
        serving::<ScreenshotCommand>(reply("commands/screenshot/response.json")).await;
    let shutdowns = serving::<ShutdownCommand>(reply("commands/shutdown/response.json")).await;

    // When the client sends them
    let screenshot = screenshots
        .client()
        .send(ScreenshotCommand, EmptyPayload {}, None)
        .await
        .unwrap();
    let shutdown = shutdowns
        .client()
        .send(ShutdownCommand, EmptyPayload {}, None)
        .await
        .unwrap();

    // Then the PNG is decoded, and the shutdown is empty
    assert_eq!(
        screenshot.png,
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00]
    );
    assert_eq!(shutdown, EmptyPayload {});
}

/// What each driver code becomes, and the HTTP status the driver answers it with.
fn mapping(code: DriverErrorCode) -> (Code, u16) {
    match code {
        DriverErrorCode::AppNotRunning => (Code::AppNotRunning, 200),
        DriverErrorCode::TargetNotFound => (Code::TargetNotFound, 200),
        DriverErrorCode::TargetAmbiguous => (Code::TargetAmbiguous, 200),
        DriverErrorCode::TargetMoved => (Code::TargetMoved, 200),
        DriverErrorCode::TargetNotHittable => (Code::TargetNotHittable, 200),
        DriverErrorCode::NotFocused => (Code::NotFocused, 200),
        DriverErrorCode::KeyboardNotReady => (Code::KeyboardNotReady, 200),
        DriverErrorCode::AlertNotFound => (Code::AlertNotFound, 200),
        DriverErrorCode::XctestException => (Code::XctestException, 200),
        DriverErrorCode::Timeout => (Code::Timeout, 200),
        DriverErrorCode::InvalidArguments => (Code::InvalidArguments, 400),
        DriverErrorCode::Unsupported => (Code::Unsupported, 200),
        DriverErrorCode::Unauthorized => (Code::DriverUnavailable, 401),
        DriverErrorCode::UnknownCommand => (Code::DriverProtocolMismatch, 404),
        DriverErrorCode::ProtocolMismatch => (Code::DriverProtocolMismatch, 200),
        DriverErrorCode::Internal => (Code::Internal, 200),
    }
}

#[tokio::test]
async fn every_error_maps_to_its_crampet_error() {
    // Given the envelope of every driver error, the TARGET_* refusals included
    for code in DriverErrorCode::ALL {
        let file = format!("errors/{}.json", code.as_str());
        let bytes = read(&file);
        let envelope: DriverResponse<EmptyPayload> = wire::decode(&bytes).unwrap();
        let driver_error = envelope.error.unwrap();
        assert_eq!(driver_error.code, code, "{file}");
        let (crampet_code, status) = mapping(code);
        let message = if code == DriverErrorCode::Unauthorized {
            format!("The driver rejected the token: {}", driver_error.message)
        } else {
            driver_error.message.clone()
        };
        let mut expected = CrampetError::new(crampet_code, message);
        expected.hint = driver_error.hint.clone();

        // When a JSON command and the raw one read it
        let server = serving::<ActCommand>(Reply::json(status, bytes.clone())).await;
        let target = element(ElementQuery::identifier("suc.generate"), None);
        let error = server
            .driver()
            .act(&ElementAction::Tap, &target, APP_ID, Duration::from_secs(3))
            .await
            .unwrap_err();
        // Then both give the same error, with the driver's message and hint
        assert_eq!(error, expected, "{file}");
        let server = serving::<ScreenFrameCommand>(Reply::json(status, bytes)).await;
        let error = server.driver().screen_frame(0.5).await.unwrap_err();
        assert_eq!(error, expected, "{file} as a frame");
    }
}

/// Every file under `commands/` and `errors/` is one the tests above read; `invalid/` holds
/// requests only a driver receives.
#[test]
fn every_contract_file_is_checked() {
    // Given the files the tests above read
    let mut checked: BTreeSet<String> = REQUESTS
        .iter()
        .map(|(name, file)| format!("commands/{name}/{file}"))
        .collect();
    checked.extend(
        [
            "act/response.json",
            "act/response.coordinate-fallback.json",
            "act/response.point.json",
            "activate/response.json",
            "alert/response.json",
            "alert/response.none.json",
            "alert/response.untitled.json",
            "appState/response.json",
            "appState/response.not-running.json",
            "appState/response.unknown.json",
            "health/response.json",
            "hideKeyboard/response.json",
            "pressButton/response.json",
            "screenFrame/response.headers.json",
            "screenFrame/response.headers.main-actor.json",
            "screenshot/response.json",
            "shutdown/response.json",
            "snapshot/response.json",
            "snapshot/response.landscape-right.json",
            "snapshot/response.unknown-element-type.json",
            "snapshot/response.upside-down.json",
            "swipe/response.json",
        ]
        .map(|file| format!("commands/{file}")),
    );
    checked.extend(
        DriverErrorCode::ALL
            .iter()
            .map(|code| format!("errors/{}.json", code.as_str())),
    );

    // When the contract's folders are listed
    let mut found = BTreeSet::new();
    for folder in ["commands", "errors"] {
        let mut stack = vec![directory().join(folder)];
        while let Some(at) = stack.pop() {
            for entry in std::fs::read_dir(&at).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "json") {
                    let relative = path.strip_prefix(directory()).unwrap();
                    let parts: Vec<_> = relative.iter().map(|p| p.to_string_lossy()).collect();
                    found.insert(parts.join("/"));
                }
            }
        }
    }

    // Then no file is left unchecked
    assert_eq!(found, checked);
}

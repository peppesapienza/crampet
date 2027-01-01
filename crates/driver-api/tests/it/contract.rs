//! `contracts/driver/`, the `/v1` contract the Swift driver's tests also read: every file decodes
//! and re-encodes to the same bytes, and every invalid request fails to decode.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crampet_driver_api::commands::{
    ActCommand, ActivateCommand, AlertCommand, AppStateCommand, HealthCommand, HideKeyboardCommand,
    PressButtonCommand, ScreenFrameCommand, ScreenshotCommand, ShutdownCommand, SnapshotCommand,
    SwipeCommand,
};
use crampet_driver_api::{
    ActPayload, AppPayload, ButtonPayload, DriverCommand, DriverEndpoint, DriverErrorCode,
    DriverRawBody, DriverRequest, DriverResponse, EmptyPayload, FramePayload, ScreenFrame, wire,
};

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/driver")
}

/// Every `.json` file under the contract, as `/`-separated paths relative to it.
fn files() -> Vec<String> {
    fn walk(root: &Path, at: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, found);
            } else if path.extension().is_some_and(|e| e == "json") {
                let relative = path.strip_prefix(root).unwrap();
                let parts: Vec<_> = relative.iter().map(|p| p.to_string_lossy()).collect();
                found.push(parts.join("/"));
            }
        }
    }
    let mut found = Vec::new();
    walk(&directory(), &directory(), &mut found);
    found.sort();
    found
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(directory().join(path)).unwrap()
}

type RoundTrip = fn(&[u8]) -> Result<Vec<u8>, String>;

fn round_trip<T: serde::Serialize + serde::de::DeserializeOwned>(
    bytes: &[u8],
) -> Result<Vec<u8>, String> {
    let value: T = wire::decode(bytes).map_err(|e| e.to_string())?;
    wire::encode(&value).map_err(|e| e.to_string())
}

fn request<C: DriverEndpoint>(bytes: &[u8]) -> Result<Vec<u8>, String> {
    round_trip::<DriverRequest<C::Payload>>(bytes)
}

fn response<C: DriverCommand>(bytes: &[u8]) -> Result<Vec<u8>, String> {
    round_trip::<DriverResponse<C::Result>>(bytes)
}

/// A raw answer's headers: read into a frame (with any body) and written back.
fn frame_headers(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let headers: BTreeMap<String, String> = wire::decode(bytes).map_err(|e| e.to_string())?;
    let frame = ScreenFrame::from_raw(vec![0xFF, 0xD8, 0xFF], |name| headers.get(name).cloned())
        .map_err(|e| e.to_string())?;
    wire::encode(&frame.headers()).map_err(|e| e.to_string())
}

/// How each command's files are read: its request, its JSON response (or the raw headers).
fn command(name: &str) -> Option<(RoundTrip, RoundTrip)> {
    Some(match name {
        "health" => (request::<HealthCommand>, response::<HealthCommand>),
        "activate" => (request::<ActivateCommand>, response::<ActivateCommand>),
        "appState" => (request::<AppStateCommand>, response::<AppStateCommand>),
        "snapshot" => (request::<SnapshotCommand>, response::<SnapshotCommand>),
        "act" => (request::<ActCommand>, response::<ActCommand>),
        "swipe" => (request::<SwipeCommand>, response::<SwipeCommand>),
        "alert" => (request::<AlertCommand>, response::<AlertCommand>),
        "pressButton" => (
            request::<PressButtonCommand>,
            response::<PressButtonCommand>,
        ),
        "screenshot" => (request::<ScreenshotCommand>, response::<ScreenshotCommand>),
        "screenFrame" => (request::<ScreenFrameCommand>, frame_headers),
        "hideKeyboard" => (
            request::<HideKeyboardCommand>,
            response::<HideKeyboardCommand>,
        ),
        "shutdown" => (request::<ShutdownCommand>, response::<ShutdownCommand>),
        _ => return None,
    })
}

/// Bodies the driver answers `INVALID_ARGS` for, with the payload each is sent as.
fn invalid(name: &str) -> Option<fn(&[u8]) -> bool> {
    fn fails<P: serde::de::DeserializeOwned>(bytes: &[u8]) -> bool {
        wire::decode::<DriverRequest<P>>(bytes).is_err()
    }
    Some(match name {
        "act-query-without-identity-key" | "act-missing-timeout" | "act-unknown-action" => {
            fails::<ActPayload>
        }
        "frame-scale-out-of-range" | "frame-quality-out-of-range" | "frame-unknown-capture" => {
            fails::<FramePayload>
        }
        "unknown-button" => fails::<ButtonPayload>,
        "missing-payload" => fails::<AppPayload>,
        _ => return None,
    })
}

#[test]
fn every_file_decodes_and_reencodes_to_the_same_bytes() {
    // Given every file of the contract
    let mut checked = 0;
    for path in files() {
        let parts: Vec<&str> = path.split('/').collect();
        let round_trip: RoundTrip = match parts.as_slice() {
            ["commands", name, file] => {
                let (request, response) =
                    command(name).unwrap_or_else(|| panic!("{path}: no such command"));
                if file.starts_with("request") {
                    request
                } else if file.starts_with("response") {
                    response
                } else {
                    panic!("{path}: neither a request nor a response")
                }
            }
            ["errors", _] => round_trip::<DriverResponse<EmptyPayload>>,
            ["invalid", _] => continue,
            _ => panic!("{path}: not part of the contract's layout"),
        };

        // When it's decoded and written back
        let bytes = read(&path);
        let written = round_trip(&bytes).unwrap_or_else(|e| panic!("{path}: {e}"));

        // Then the bytes are the same
        assert_eq!(
            String::from_utf8_lossy(&written),
            String::from_utf8_lossy(&bytes),
            "{path}"
        );
        checked += 1;
    }

    // Then the contract was really there
    assert!(
        checked >= 60,
        "only {checked} files: is contracts/driver there?"
    );
}

#[test]
fn every_invalid_request_fails_decoding() {
    // Given the requests under invalid/
    let invalid_files: Vec<String> = files()
        .into_iter()
        .filter(|p| p.starts_with("invalid/"))
        .collect();
    assert_ne!(invalid_files.len(), 0);

    for path in invalid_files {
        let name = path
            .trim_start_matches("invalid/")
            .trim_end_matches(".json");
        let fails = invalid(name).unwrap_or_else(|| panic!("{path}: no payload type for it"));

        // When / Then each fails to decode as its payload
        assert!(fails(&read(&path)), "{path} decoded");
    }
}

#[test]
fn every_command_and_error_has_its_files() {
    // Given the contract's files
    let files = files();

    // When / Then each command has a request and a response
    for endpoint in crampet_driver_api::commands::ALL {
        let name = match endpoint.path {
            "/v1/health" => "health",
            "/v1/app/activate" => "activate",
            "/v1/app/state" => "appState",
            "/v1/snapshot" => "snapshot",
            "/v1/act" => "act",
            "/v1/swipe" => "swipe",
            "/v1/alert" => "alert",
            "/v1/button" => "pressButton",
            "/v1/screenshot" => "screenshot",
            "/v1/screen/frame" => "screenFrame",
            "/v1/keyboard/hide" => "hideKeyboard",
            "/v1/shutdown" => "shutdown",
            other => panic!("{other} has no contract directory"),
        };
        for kind in ["request", "response"] {
            let prefix = format!("commands/{name}/{kind}");
            assert!(
                files.iter().any(|f| f.starts_with(&prefix)),
                "no {prefix}*.json"
            );
        }
    }

    // Then each error code has an envelope that carries it
    for code in DriverErrorCode::ALL {
        let path = format!("errors/{}.json", code.as_str());
        assert!(files.contains(&path), "no {path}");
        let response: DriverResponse<EmptyPayload> = wire::decode(&read(&path)).unwrap();
        assert_eq!(response.get().unwrap_err().code, code, "{path}");
    }
}

/// Values this build has no constant for decode and re-encode unchanged (13 §5).
#[test]
fn an_unknown_element_type_decodes() {
    // Given a snapshot with another platform's types and a future one
    let path = "commands/snapshot/response.unknown-element-type.json";

    // When it's decoded
    let response: DriverResponse<crampet_driver_api::RawSnapshot> =
        wire::decode(&read(path)).unwrap();
    let snapshot = response.get().unwrap();

    // Then they are kept as they are, and match no known type
    assert_eq!(
        snapshot.app.element_type.as_str(),
        "android.widget.FrameLayout"
    );
    assert_eq!(
        snapshot.app.children[1].element_type.as_str(),
        "aFutureXcodeType"
    );
    assert_ne!(
        snapshot.app.children[0].element_type,
        crampet_driver_api::ElementType::BUTTON
    );
}

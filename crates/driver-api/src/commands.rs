//! The `/v1` commands (`DriverCommands.swift`). Each is a unit type naming its method, path,
//! payload and result, so sending the wrong payload or reading the wrong result is a compile
//! error, as with Swift's `driver.send(.act, payload)`.

use std::collections::BTreeMap;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{
    ActPayload, ActResult, AlertPayload, AlertResult, AppPayload, AppStatus, ButtonPayload,
    DriverError, EmptyPayload, FramePayload, HealthInfo, HttpMethod, RawSnapshot, ScreenFrame,
    ScreenshotResult, SnapshotPayload, SwipePayload,
};

/// Version of the `/v1` command set; `health` reports it as `protocolVersion`.
pub const VERSION: i64 = 1;

/// One method + path of the driver API, whatever its answer's shape.
pub trait DriverEndpoint {
    const METHOD: HttpMethod;
    const PATH: &'static str;
    type Payload: Serialize + DeserializeOwned;
}

/// A command whose answer is the JSON envelope, `DriverResponse<Result>`.
pub trait DriverCommand: DriverEndpoint {
    type Result: Serialize + DeserializeOwned;
}

/// A command whose answer is raw bytes (a frame's JPEG) with its metadata in headers. A failure
/// still answers the JSON envelope, with no `data`.
pub trait DriverRawCommand: DriverEndpoint {
    type Result: DriverRawBody;
}

/// The answer of a `DriverRawCommand`.
pub trait DriverRawBody: Sized {
    const CONTENT_TYPE: &'static str;
    fn body(&self) -> &[u8];
    /// Metadata headers; `Content-Type` is `CONTENT_TYPE`.
    fn headers(&self) -> BTreeMap<String, String>;
    /// Reads an answer back. `header` looks a header up by name, ignoring case; a missing or
    /// malformed one is `PROTOCOL_MISMATCH`.
    fn from_raw(
        body: Vec<u8>,
        header: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, DriverError>;
}

/// A method and a path, for tables of every command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Endpoint {
    pub method: HttpMethod,
    pub path: &'static str,
}

impl Endpoint {
    pub const fn of<E: DriverEndpoint>() -> Self {
        Self {
            method: E::METHOD,
            path: E::PATH,
        }
    }
}

macro_rules! commands {
    ($(
        $(#[$doc:meta])*
        $name:ident: $kind:ident, $method:ident $path:literal, $payload:ty => $result:ty;
    )*) => {
        $(
            $(#[$doc])*
            #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
            pub struct $name;

            impl DriverEndpoint for $name {
                const METHOD: HttpMethod = HttpMethod::$method;
                const PATH: &'static str = $path;
                type Payload = $payload;
            }

            impl $kind for $name {
                type Result = $result;
            }
        )*

        /// Every command, in Swift's `DriverCommands.all` order.
        pub const ALL: &[Endpoint] = &[$(Endpoint::of::<$name>()),*];
    };
}

commands! {
    HealthCommand: DriverCommand, Get "/v1/health", EmptyPayload => HealthInfo;
    ActivateCommand: DriverCommand, Post "/v1/app/activate", AppPayload => AppStatus;
    AppStateCommand: DriverCommand, Post "/v1/app/state", AppPayload => AppStatus;
    SnapshotCommand: DriverCommand, Post "/v1/snapshot", SnapshotPayload => RawSnapshot;
    ActCommand: DriverCommand, Post "/v1/act", ActPayload => ActResult;
    SwipeCommand: DriverCommand, Post "/v1/swipe", SwipePayload => EmptyPayload;
    AlertCommand: DriverCommand, Post "/v1/alert", AlertPayload => AlertResult;
    PressButtonCommand: DriverCommand, Post "/v1/button", ButtonPayload => EmptyPayload;
    ScreenshotCommand: DriverCommand, Post "/v1/screenshot", EmptyPayload => ScreenshotResult;
    /// One frame for the app's live mirror (D62), answered as the JPEG itself.
    ScreenFrameCommand: DriverRawCommand, Post "/v1/screen/frame", FramePayload => ScreenFrame;
    HideKeyboardCommand: DriverCommand, Post "/v1/keyboard/hide", AppPayload => EmptyPayload;
    ShutdownCommand: DriverCommand, Post "/v1/shutdown", EmptyPayload => EmptyPayload;
}

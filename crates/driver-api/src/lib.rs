//! The `/v1` driver API's wire types (published language), ported from
//! `packages/core/Sources/Driver/API` (#280). The host's client uses them; the iOS driver keeps its
//! Swift copy, and `contracts/driver/` holds both in step: every file there decodes and
//! re-encodes to the same bytes here and in Swift's `DriverContractTests` (13 §8). The protocol
//! is in docs/08-interfaces.md §1.
//!
//! Encode with [`wire::encode`], not `serde_json::to_vec`: Foundation's JSON differs from
//! `serde_json`'s in key order, escaping and numbers.

mod act;
mod base64;
pub mod commands;
mod element_query;
mod element_type;
mod envelope;
mod screen_frame;
mod snapshot;
mod system_surfaces;
pub mod wire;

pub use act::{ActAction, ActMethod, ActPayload, ActResult, ActTarget, SwipePayload};
pub use commands::{DriverCommand, DriverEndpoint, DriverRawBody, DriverRawCommand, Endpoint};
pub use element_query::ElementQuery;
pub use element_type::ElementType;
pub use envelope::{
    DriverError, DriverErrorCode, DriverRequest, DriverResponse, EmptyPayload, HttpMethod,
    environment,
};
pub use screen_frame::{FrameCapture, FramePayload, ScreenFrame, header};
pub use snapshot::{Orientation, RawNode, RawSnapshot};
pub use system_surfaces::{
    Alert, AlertAction, AlertPayload, AlertResult, AppPayload, AppState, AppStatus, Button,
    ButtonPayload, HealthInfo, ScreenshotResult, SnapshotPayload,
};
